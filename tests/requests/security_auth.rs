use super::prepare_data;
use loco_rs::testing::prelude::*;
use loco_rs::{app::AppContext, TestServer};
use safracafe::{
    app::App,
    controllers::auth::RefreshParams,
    models::users,
    views::auth::{LoginResponse, RefreshResponse},
};
use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};
use serde_json::json;

async fn create_test_user(
    request: &TestServer,
    ctx: &AppContext,
    email: &str,
    password: &str,
) -> users::Model {
    let register_payload = json!({
        "name": "Security Tester",
        "email": email,
        "password": password
    });

    request
        .post("/api/auth/register")
        .json(&register_payload)
        .await;

    let user = users::Model::find_by_email(&ctx.db, email).await.unwrap();
    let mut active = user.into_active_model();
    active.email_verified_at = Set(Some(chrono::Utc::now().into()));
    active.approval_status = Set(safracafe::models::users::STATUS_APPROVED.to_string());
    active.terms_accepted_at = Set(Some(chrono::Utc::now().into()));
    active.terms_version = Set(Some(safracafe::models::users::LEGAL_VERSION.to_string()));
    active.update(&ctx.db).await.unwrap()
}

#[tokio::test]
#[serial_test::serial]
async fn test_brute_force_account_lockout() {
    request::<App, _, _>(|req, ctx| async move {
        let email = "bruteforce@test.com";
        let password = "CorrectPassword123";
        create_test_user(&req, &ctx, email, password).await;

        // Tentar 5 senhas erradas consecutivas
        for attempt in 1..=5 {
            let res = req
                .post("/api/auth/login")
                .json(&json!({ "email": email, "password": "WrongPassword!" }))
                .await;
            assert_eq!(
                res.status_code(),
                401,
                "Tentativa {} com senha errada deve retornar 401",
                attempt
            );
        }

        // A 6ª tentativa, MESMO COM A SENHA CORRETA, deve ser bloqueada (Account Lockout)
        let res_locked = req
            .post("/api/auth/login")
            .json(&json!({ "email": email, "password": password }))
            .await;

        println!(
            "Texto retornado ao tentar logar com conta bloqueada: {}",
            res_locked.text()
        );
        assert_eq!(
            res_locked.status_code(),
            400,
            "Conta deve ser rejeitada com 400 após 5 falhas consecutivas!"
        );
        assert!(
            res_locked.text().contains("bloqueada temporariamente"),
            "Resposta deve indicar bloqueio temporário por força bruta. Recebido: {}",
            res_locked.text()
        );
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_refresh_token_rotation_and_revocation() {
    request::<App, _, _>(|req, ctx| async move {
        let email = "rotation@test.com";
        let password = "ValidPassword123";
        create_test_user(&req, &ctx, email, password).await;

        // Login com sucesso
        let login_res = req
            .post("/api/auth/login")
            .json(&json!({ "email": email, "password": password }))
            .await;

        assert_eq!(login_res.status_code(), 200);
        let login_data: LoginResponse = serde_json::from_str(&login_res.text()).unwrap();
        let refresh_token = login_data
            .refresh_token
            .expect("Deve retornar refresh_token");

        // Rotação: usar refresh_token para obter novo par
        let refresh_res = req
            .post("/api/auth/refresh")
            .json(&RefreshParams {
                refresh_token: refresh_token.clone(),
            })
            .await;

        assert_eq!(refresh_res.status_code(), 200);
        let refresh_data: RefreshResponse = serde_json::from_str(&refresh_res.text()).unwrap();
        let new_refresh_token = refresh_data.refresh_token;
        assert_ne!(
            refresh_token, new_refresh_token,
            "O refresh token DEVE rotacionar"
        );

        // Reuso do token antigo deve FALHAR e revogar tudo (Detecção de reuso)
        let reuse_res = req
            .post("/api/auth/refresh")
            .json(&RefreshParams {
                refresh_token: refresh_token.clone(),
            })
            .await;

        assert_eq!(
            reuse_res.status_code(),
            401,
            "Reuso de refresh token antigo deve retornar 401"
        );
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_server_side_logout_invalidation() {
    request::<App, _, _>(|req, ctx| async move {
        let email = "logout_server@test.com";
        let password = "ValidPassword123";
        create_test_user(&req, &ctx, email, password).await;

        // Login
        let login_res = req
            .post("/api/auth/login")
            .json(&json!({ "email": email, "password": password }))
            .await;

        let login_data: LoginResponse = serde_json::from_str(&login_res.text()).unwrap();
        let token = login_data.token;

        // Validar que o token funciona em /api/auth/current
        let current_res = req
            .get("/api/auth/current")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .await;
        assert_eq!(current_res.status_code(), 200);

        // Executa LOGOUT NO SERVIDOR
        let logout_res = req
            .post("/api/auth/logout")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .await;
        assert_eq!(logout_res.status_code(), 200);

        // Tentar usar o MESMO token antigo agora DEVE FALHAR (Invalidação Server-Side)
        let after_logout_res = req
            .get("/api/auth/current")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .await;

        assert_eq!(
            after_logout_res.status_code(),
            401,
            "Token antigo DEVE ser rejeitado com 401 após logout no servidor!"
        );
        for path in ["/api/buyers", "/api/price-quotes"] {
            let (name, value) = prepare_data::auth_header(&token);
            let res = req.get(path).add_header(name, value).await;
            assert_eq!(res.status_code(), 401, "JWT revogado ainda aceito em {path}");
        }
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn suspended_or_unconsented_user_cannot_use_an_existing_token() {
    request::<App, _, _>(|req, ctx| async move {
        let email = "conta-suspensa-token@test.com";
        let password = "ValidPassword123";
        create_test_user(&req, &ctx, email, password).await;
        let login_res = req
            .post("/api/auth/login")
            .json(&json!({"email": email, "password": password}))
            .await;
        assert_eq!(login_res.status_code(), 200);
        let token: LoginResponse = serde_json::from_str(&login_res.text()).unwrap();

        for suspenso in [true, false] {
            let user = users::Model::find_by_email(&ctx.db, email).await.unwrap();
            let mut active = user.into_active_model();
            if suspenso {
                active.approval_status = Set(users::STATUS_REJECTED.to_string());
            } else {
                active.approval_status = Set(users::STATUS_APPROVED.to_string());
                active.terms_version = Set(None);
            }
            active.update(&ctx.db).await.unwrap();

            let (name, value) = prepare_data::auth_header(&token.token);
            let buyers = req.get("/api/buyers").add_header(name, value).await;
            assert_eq!(buyers.status_code(), 401);
            let (name, value) = prepare_data::auth_header(&token.token);
            let farm = req
                .post("/farms/api/farms")
                .add_header(name, value)
                .json(&json!({"name": "Fazenda indevida", "municipality": "Teste", "total_area": 1.0}))
                .await;
            assert_eq!(farm.status_code(), 401);
        }
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_registration_creates_pending_user_and_blocks_unapproved_login() {
    request::<App, _, _>(|req, ctx| async move {
        let email = "pendente@test.com";
        let password = "Password123!";

        // 1. Cadastra usuário via API normal
        let reg_res = req
            .post("/api/auth/register")
            .json(&json!({
                "name": "Produtor Pendente",
                "email": email,
                "password": password
            }))
            .await;
        assert_eq!(reg_res.status_code(), 200);

        // 2. Confirma que no banco ele foi criado com status PENDING e role PRODUCER
        let user = users::Model::find_by_email(&ctx.db, email).await.unwrap();
        assert_eq!(
            user.approval_status,
            safracafe::models::users::STATUS_PENDING
        );
        assert_eq!(user.role, safracafe::models::users::ROLE_PRODUCER);

        // 3. Tenta fazer login com a senha correta -> DEVE ser barrado com 400 avisando que está em análise
        let login_res = req
            .post("/api/auth/login")
            .json(&json!({
                "email": email,
                "password": password
            }))
            .await;
        assert_eq!(login_res.status_code(), 400);
        assert!(login_res.text().contains("análise"));

        // 4. Admin aprova o usuário
        let active = user.into_active_model();
        super::prepare_data::approve_accepting_terms(active, &ctx.db).await;

        // 5. Agora o login DEVE ter sucesso (200 OK)
        let login_after_approve = req
            .post("/api/auth/login")
            .json(&json!({
                "email": email,
                "password": password
            }))
            .await;
        assert_eq!(login_after_approve.status_code(), 200);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_admin_honeypot_redirects_to_rick_astley() {
    request::<App, _, _>(|req, _ctx| async move {
        let res = req.get("/admin").await;
        assert_eq!(res.status_code(), 307);
        let location = res.headers().get("location").unwrap().to_str().unwrap();
        assert!(location.contains("youtube.com/watch?v=dQw4w9WgXcQ"));
    })
    .await;
}
