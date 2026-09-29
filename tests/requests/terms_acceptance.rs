//! Aceite da Política de Privacidade e dos Termos de Uso no primeiro login do produtor: sem aceite não há JWT
//! (só um token de aceite, que não vale como token de acesso); aceitar registra data e versão e abre a sessão;
//! recusar e confirmar apaga o pré-cadastro e os dados; o admin mestre é isento; o refresh também exige o aceite.

use loco_rs::testing::prelude::*;
use safracafe::{
    app::App,
    models::{_entities::farms, users},
};
use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel, Set};
use serde_json::{json, Value};

use super::prepare_data;

const SENHA: &str = "CorrectPassword123";

/// Cadastra e aprova o produtor SEM registrar o aceite (como um cadastro recém-liberado).
async fn aprovado_sem_aceite(
    req: &loco_rs::TestServer,
    ctx: &loco_rs::app::AppContext,
    email: &str,
) -> users::Model {
    req.post("/api/auth/register")
        .json(&json!({"name": "Produtor Aceite", "email": email, "password": SENHA}))
        .await;
    let user = users::Model::find_by_email(&ctx.db, email).await.unwrap();
    user.into_active_model().approve(&ctx.db, 1).await.unwrap()
}

async fn login(req: &loco_rs::TestServer, email: &str) -> (u16, Value) {
    let res = req
        .post("/api/auth/login")
        .json(&json!({"email": email, "password": SENHA}))
        .await;
    (
        res.status_code().as_u16(),
        serde_json::from_str(&res.text()).unwrap_or(Value::Null),
    )
}

#[tokio::test]
#[serial_test::serial]
async fn login_without_acceptance_gets_428_and_no_access_token() {
    request::<App, _, _>(|req, ctx| async move {
        aprovado_sem_aceite(&req, &ctx, "aceite-1@test.com").await;

        let (status, body) = login(&req, "aceite-1@test.com").await;
        assert_eq!(status, 428);
        assert_eq!(body["terms_required"], json!(true));
        assert_eq!(body["legal_version"], json!(users::LEGAL_VERSION));
        assert!(body["consent_token"].as_str().is_some_and(|t| !t.is_empty()));
        assert!(body.get("token").is_none(), "sem aceite não pode haver token de acesso");
        assert!(body.get("refresh_token").is_none());
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn consent_token_is_not_an_access_token() {
    request::<App, _, _>(|req, ctx| async move {
        aprovado_sem_aceite(&req, &ctx, "aceite-2@test.com").await;
        let (_, body) = login(&req, "aceite-2@test.com").await;
        let consent = body["consent_token"].as_str().unwrap().to_string();

        let (k, v) = prepare_data::auth_header(&consent);
        let res = req.get("/api/auth/current").add_header(k, v).await;
        assert_eq!(res.status_code().as_u16(), 401);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn accepting_records_version_and_time_and_opens_the_session() {
    request::<App, _, _>(|req, ctx| async move {
        aprovado_sem_aceite(&req, &ctx, "aceite-3@test.com").await;
        let (_, body) = login(&req, "aceite-3@test.com").await;
        let consent = body["consent_token"].as_str().unwrap();

        let res = req
            .post("/api/auth/accept-terms")
            .json(&json!({"consent_token": consent}))
            .await;
        assert_eq!(res.status_code().as_u16(), 200);
        let ok: Value = serde_json::from_str(&res.text()).unwrap();
        assert!(ok["token"].as_str().is_some_and(|t| !t.is_empty()));
        assert!(ok["refresh_token"].as_str().is_some());

        let u = users::Model::find_by_email(&ctx.db, "aceite-3@test.com").await.unwrap();
        assert_eq!(u.terms_version.as_deref(), Some(users::LEGAL_VERSION));
        assert!(u.terms_accepted_at.is_some());

        // agora o login entra direto
        let (status, again) = login(&req, "aceite-3@test.com").await;
        assert_eq!(status, 200);
        assert!(again["token"].as_str().is_some());
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn invalid_consent_token_is_refused_for_accept_and_decline() {
    request::<App, _, _>(|req, _ctx| async move {
        for (path, corpo) in [
            ("/api/auth/accept-terms", json!({"consent_token": "lixo"})),
            ("/api/auth/decline-terms", json!({"consent_token": "lixo", "confirmation": "EXCLUIR"})),
        ] {
            let res = req.post(path).json(&corpo).await;
            assert_eq!(res.status_code().as_u16(), 401, "{path}");
        }
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn declining_needs_confirmation_and_then_deletes_the_account_and_its_data() {
    let tombstones = prepare_data::set_tombstone_path();
    request::<App, _, _>(|req, ctx| async move {
        // produtor que já usava o sistema: aceita, cria uma fazenda; depois os textos mudam (versão nova)
        aprovado_sem_aceite(&req, &ctx, "aceite-4@test.com").await;
        let (_, b) = login(&req, "aceite-4@test.com").await;
        let acc = req
            .post("/api/auth/accept-terms")
            .json(&json!({"consent_token": b["consent_token"]}))
            .await;
        let token = serde_json::from_str::<Value>(&acc.text()).unwrap()["token"]
            .as_str()
            .unwrap()
            .to_string();
        let (k, v) = prepare_data::auth_header(&token);
        let fazenda = req
            .post("/farms/api/farms")
            .add_header(k, v)
            .json(&json!({"name": "Fazenda do Aceite", "municipality": "Cachoeiro", "total_area": 3.0}))
            .await;
        let farm_id = serde_json::from_str::<Value>(&fazenda.text()).unwrap()["id"].as_i64().unwrap();

        let u = users::Model::find_by_email(&ctx.db, "aceite-4@test.com").await.unwrap();
        let mut a = u.into_active_model();
        a.terms_version = Set(Some("versao-antiga".to_string()));
        a.update(&ctx.db).await.unwrap();

        let (status, b) = login(&req, "aceite-4@test.com").await;
        assert_eq!(status, 428);
        let consent = b["consent_token"].as_str().unwrap().to_string();

        // sem a confirmação nada é apagado
        let res = req
            .post("/api/auth/decline-terms")
            .json(&json!({"consent_token": consent}))
            .await;
        assert_eq!(res.status_code().as_u16(), 400);
        assert!(users::Model::find_by_email(&ctx.db, "aceite-4@test.com").await.is_ok());

        // com a confirmação: conta e dados somem
        let res = req
            .post("/api/auth/decline-terms")
            .json(&json!({"consent_token": consent, "confirmation": "EXCLUIR"}))
            .await;
        assert_eq!(res.status_code().as_u16(), 200);
        assert!(users::Model::find_by_email(&ctx.db, "aceite-4@test.com").await.is_err());
        assert!(farms::Entity::find_by_id(farm_id).one(&ctx.db).await.unwrap().is_none());

        // e o e-mail fica livre para um novo cadastro
        let res = req
            .post("/api/auth/register")
            .json(&json!({"name": "Novo", "email": "aceite-4@test.com", "password": SENHA}))
            .await;
        assert_eq!(res.status_code().as_u16(), 200);
    })
    .await;
    prepare_data::clear_tombstone_path(&tombstones);
}

#[tokio::test]
#[serial_test::serial]
async fn master_admin_is_exempt_from_the_acceptance() {
    request::<App, _, _>(|req, ctx| async move {
        let u = aprovado_sem_aceite(&req, &ctx, "aceite-mestre@test.com").await;
        let mut a = u.into_active_model();
        a.role = Set(users::ROLE_MASTER.to_string());
        a.update(&ctx.db).await.unwrap();

        let (status, body) = login(&req, "aceite-mestre@test.com").await;
        assert_eq!(status, 200);
        assert!(body["token"].as_str().is_some());
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn refresh_also_requires_the_current_acceptance() {
    request::<App, _, _>(|req, ctx| async move {
        let ativo = {
            req.post("/api/auth/register")
                .json(&json!({"name": "Produtor", "email": "aceite-5@test.com", "password": SENHA}))
                .await;
            let u = users::Model::find_by_email(&ctx.db, "aceite-5@test.com").await.unwrap();
            prepare_data::approve_accepting_terms(u.into_active_model(), &ctx.db).await
        };
        let (status, body) = login(&req, "aceite-5@test.com").await;
        assert_eq!(status, 200);
        let refresh = body["refresh_token"].as_str().unwrap().to_string();

        // os textos mudam: a sessão antiga não renova mais sem novo aceite
        let mut a = ativo.into_active_model();
        a.terms_version = Set(Some("versao-antiga".to_string()));
        a.update(&ctx.db).await.unwrap();

        let res = req
            .post("/api/auth/refresh")
            .json(&json!({"refresh_token": refresh}))
            .await;
        assert_eq!(res.status_code().as_u16(), 401);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn pending_users_still_get_the_review_message_not_a_consent_token() {
    request::<App, _, _>(|req, _ctx| async move {
        req.post("/api/auth/register")
            .json(&json!({"name": "Pendente", "email": "aceite-6@test.com", "password": SENHA}))
            .await;
        let (status, body) = login(&req, "aceite-6@test.com").await;
        assert_eq!(status, 400);
        assert!(body.get("consent_token").is_none());
    })
    .await;
}
