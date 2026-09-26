//! Painel `/coffee` completo: páginas, busca e filtro de usuários, redefinição de senha, suspensão que corta o
//! acesso na hora, plano validado e a trilha de auditoria.

use axum::http::{header, HeaderValue};
use loco_rs::testing::prelude::*;
use safracafe::{
    app::App,
    models::{_entities::admin_audit_log, users},
};
use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel, PaginatorTrait, Set};
use serde_json::{json, Value};

use super::prepare_data;

const SENHA_TESTE: &str = "1234"; // senha do usuário criado por prepare_data::init_user_login

async fn master(
    req: &loco_rs::TestServer,
    ctx: &loco_rs::app::AppContext,
) -> (users::Model, HeaderValue) {
    req.post("/api/auth/register")
        .json(&json!({"name": "Admin Painel", "email": "admin-painel@test.com", "password": "CorrectPassword123"}))
        .await;
    let user = users::Model::find_by_email(&ctx.db, "admin-painel@test.com").await.unwrap();
    let mut active = user.into_active_model();
    active.role = Set(users::ROLE_MASTER.to_string());
    active.approval_status = Set(users::STATUS_APPROVED.to_string());
    let admin = active.update(&ctx.db).await.unwrap();
    let jwt = ctx.config.get_jwt_config().unwrap();
    let token = loco_rs::auth::jwt::JWT::new(&jwt.secret)
        .generate_token(3600, admin.pid.to_string(), serde_json::Map::new())
        .unwrap();
    (admin, HeaderValue::from_str(&format!("coffee_auth_session={token}")).unwrap())
}

async fn login(req: &loco_rs::TestServer, email: &str, senha: &str) -> (u16, Value) {
    let res = req
        .post("/api/auth/login")
        .json(&json!({"email": email, "password": senha}))
        .await;
    (res.status_code().as_u16(), serde_json::from_str(&res.text()).unwrap_or(Value::Null))
}

async fn audit_count(ctx: &loco_rs::app::AppContext) -> u64 {
    admin_audit_log::Entity::find().count(&ctx.db).await.unwrap()
}

/// Tira do HTML a senha mostrada uma vez (dentro do `<code class="select-all ...">`).
fn senha_mostrada(html: &str) -> String {
    let marca = "ring-1 ring-slate-300\">";
    let i = html.find(marca).expect("senha não apareceu na resposta") + marca.len();
    html[i..].split("</code>").next().unwrap().trim().to_string()
}

#[tokio::test]
#[serial_test::serial]
async fn every_panel_page_opens_for_the_admin_and_redirects_without_session() {
    request::<App, _, _>(|req, ctx| async move {
        let (_a, cookie) = master(&req, &ctx).await;
        for path in ["/coffee/dashboard", "/coffee/users", "/coffee/security", "/coffee/audit", "/coffee/backups"] {
            let sem = req.get(path).await;
            assert_eq!(sem.status_code().as_u16(), 303, "{path} sem sessão");
            assert_eq!(sem.header("location").to_str().unwrap(), "/coffee");
            let com = req.get(path).add_header(header::COOKIE, cookie.clone()).await;
            assert_eq!(com.status_code().as_u16(), 200, "{path} com sessão");
            assert!(com.text().contains("Painel administrativo"), "{path} sem o layout");
        }
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn the_users_page_filters_by_status_and_searches_by_name_or_email() {
    request::<App, _, _>(|req, ctx| async move {
        prepare_data::init_user_login(&req, &ctx).await; // test@loco.com, ativo
        req.post("/api/auth/register")
            .json(&json!({"name": "Fulana Pendente", "email": "pendente-x@test.com", "password": "CorrectPassword123"}))
            .await;
        let (_a, cookie) = master(&req, &ctx).await;
        let get = |q: &str| {
            let req = &req;
            let cookie = cookie.clone();
            let url = format!("/coffee/users{q}");
            async move { req.get(&url).add_header(header::COOKIE, cookie).await.text() }
        };

        let todos = get("").await;
        assert!(todos.contains("test@loco.com") && todos.contains("pendente-x@test.com"));
        let pend = get("?status=pending").await;
        assert!(pend.contains("pendente-x@test.com") && !pend.contains("test@loco.com"));
        let ativos = get("?status=approved").await;
        assert!(ativos.contains("test@loco.com") && !ativos.contains("pendente-x@test.com"));
        let busca = get("?q=fulana").await;
        assert!(busca.contains("pendente-x@test.com") && !busca.contains("test@loco.com"));
        let vazio = get("?q=nao-existe-zzz").await;
        assert!(vazio.contains("Nenhum usuário encontrado"));
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn password_reset_generates_a_one_time_password_and_ends_the_old_sessions() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await;
        let (_s, entrou) = login(&req, "test@loco.com", SENHA_TESTE).await;
        assert_eq!(_s, 200);
        let refresh = entrou["refresh_token"].as_str().unwrap().to_string();
        let (_a, cookie) = master(&req, &ctx).await;
        let path = format!("/coffee/users/{}/password", u.user.id);

        // sem sessão nada acontece
        let res = req.post(&path).form(&json!({"new_password": ""})).await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert_eq!(login(&req, "test@loco.com", SENHA_TESTE).await.0, 200);

        // com sessão e campo vazio: gera uma senha provisória e mostra uma vez
        let res = req.post(&path).add_header(header::COOKIE, cookie).form(&json!({"new_password": ""})).await;
        assert_eq!(res.status_code().as_u16(), 200);
        let nova = senha_mostrada(&res.text());
        assert!(nova.len() >= 16, "senha provisória curta: {nova}");

        assert_eq!(login(&req, "test@loco.com", SENHA_TESTE).await.0, 401, "a senha antiga não vale mais");
        assert_eq!(login(&req, "test@loco.com", &nova).await.0, 200, "a nova entra");
        let r = req.post("/api/auth/refresh").json(&json!({"refresh_token": refresh})).await;
        assert_eq!(r.status_code().as_u16(), 401, "a sessão antiga foi encerrada");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn password_reset_validates_the_chosen_password_and_protects_the_admin() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await;
        let (admin, cookie) = master(&req, &ctx).await;
        let path = format!("/coffee/users/{}/password", u.user.id);

        // senha curta: recusada, e a antiga continua valendo
        let res = req.post(&path).add_header(header::COOKIE, cookie.clone()).form(&json!({"new_password": "abc"})).await;
        assert!(res.text().contains("Senha inválida"));
        assert_eq!(login(&req, "test@loco.com", SENHA_TESTE).await.0, 200);

        // senha escolhida pelo admin
        let res = req.post(&path).add_header(header::COOKIE, cookie.clone()).form(&json!({"new_password": "NovaSenha123"})).await;
        assert_eq!(res.status_code().as_u16(), 200);
        assert_eq!(login(&req, "test@loco.com", "NovaSenha123").await.0, 200);

        // a conta do admin não é redefinida por aqui
        let res = req
            .post(&format!("/coffee/users/{}/password", admin.id))
            .add_header(header::COOKIE, cookie)
            .form(&json!({"new_password": "OutraSenha123"}))
            .await;
        assert!(res.text().contains("Conta administradora"));
        assert_eq!(login(&req, "admin-painel@test.com", "CorrectPassword123").await.0, 200);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn suspending_a_user_cuts_the_access_immediately() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await;
        let (_s, entrou) = login(&req, "test@loco.com", SENHA_TESTE).await;
        let refresh = entrou["refresh_token"].as_str().unwrap().to_string();
        let (_a, cookie) = master(&req, &ctx).await;

        req.post(&format!("/coffee/users/{}/suspend", u.user.id)).add_header(header::COOKIE, cookie.clone()).await;

        let r = req.post("/api/auth/refresh").json(&json!({"refresh_token": refresh})).await;
        assert_eq!(r.status_code().as_u16(), 401, "suspenso não renova a sessão");
        assert_ne!(login(&req, "test@loco.com", SENHA_TESTE).await.0, 200, "suspenso não entra");

        // reativar devolve o acesso
        req.post(&format!("/coffee/users/{}/approve", u.user.id)).add_header(header::COOKIE, cookie).await;
        assert_eq!(login(&req, "test@loco.com", SENHA_TESTE).await.0, 200);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn only_the_known_plans_are_accepted() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await.user;
        let (_a, cookie) = master(&req, &ctx).await;
        let path = format!("/coffee/users/{}/plan", u.id);

        req.post(&path).add_header(header::COOKIE, cookie.clone()).form(&json!({"plan": "plano-inventado"})).await;
        let depois = users::Model::find_by_email(&ctx.db, "test@loco.com").await.unwrap();
        assert_eq!(depois.subscription_plan, u.subscription_plan, "plano desconhecido não pode ser gravado");

        req.post(&path).add_header(header::COOKIE, cookie).form(&json!({"plan": "safra_enterprise"})).await;
        let depois = users::Model::find_by_email(&ctx.db, "test@loco.com").await.unwrap();
        assert_eq!(depois.subscription_plan, "safra_enterprise");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn admin_actions_are_recorded_in_the_audit_trail() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await.user;
        let (_a, cookie) = master(&req, &ctx).await;
        assert_eq!(audit_count(&ctx).await, 0);

        req.post(&format!("/coffee/users/{}/suspend", u.id)).add_header(header::COOKIE, cookie.clone()).await;
        req.post(&format!("/coffee/users/{}/password", u.id))
            .add_header(header::COOKIE, cookie.clone())
            .form(&json!({"new_password": ""}))
            .await;
        req.post(&format!("/coffee/users/{}/delete", u.id))
            .add_header(header::COOKIE, cookie.clone())
            .form(&json!({"confirmation": "EXCLUIR"}))
            .await;
        assert_eq!(audit_count(&ctx).await, 3);

        let html = req.get("/coffee/audit").add_header(header::COOKIE, cookie).await.text();
        assert!(html.contains("Suspendeu o acesso"));
        assert!(html.contains("Redefiniu a senha"));
        assert!(html.contains("Excluiu o usuário"));
        assert!(!html.contains("SenhaProvisoria"), "a trilha não guarda senha");
    })
    .await;
}
