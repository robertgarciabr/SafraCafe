//! Exclusão de conta pelo próprio titular: exige senha atual e a frase EXCLUIR, é tudo-ou-nada,
//! bloqueia a conta mestre, conta tentativas erradas, e a tela "Minha conta" traz os avisos.

use super::prepare_data;
use loco_rs::testing::prelude::*;
use safracafe::{
    app::App,
    models::{_entities::farms, users},
};
use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel, Set};
use serde_json::json;

const SENHA: &str = "1234"; // senha do usuário criado por prepare_data::init_user_login

async fn cria_fazenda(req: &loco_rs::TestServer, token: &str, nome: &str) -> i64 {
    let (k, v) = prepare_data::auth_header(token);
    let res = req
        .post("/farms/api/farms")
        .add_header(k, v)
        .json(&json!({"name": nome, "municipality": "Cachoeiro", "total_area": 3.0}))
        .await;
    assert_eq!(res.status_code(), 200);
    serde_json::from_str::<serde_json::Value>(&res.text()).unwrap()["id"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
#[serial_test::serial]
async fn delete_without_body_is_rejected_and_keeps_the_account() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await;
        let (k, v) = prepare_data::auth_header(&u.token);
        let res = req.delete("/api/auth/account").add_header(k, v).await;
        assert_ne!(res.status_code(), 200);
        assert!(users::Model::find_by_email(&ctx.db, &u.user.email)
            .await
            .is_ok());
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn delete_with_wrong_confirmation_word_is_rejected() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await;
        let (k, v) = prepare_data::auth_header(&u.token);
        let res = req
            .delete("/api/auth/account")
            .add_header(k, v)
            .json(&json!({"password": SENHA, "confirmation": "apagar"}))
            .await;
        assert_eq!(res.status_code(), 400);
        assert!(users::Model::find_by_email(&ctx.db, &u.user.email)
            .await
            .is_ok());
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn delete_with_wrong_password_is_rejected_and_counts_the_failure() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await;
        let (k, v) = prepare_data::auth_header(&u.token);
        let res = req
            .delete("/api/auth/account")
            .add_header(k, v)
            .json(&json!({"password": "senha-errada", "confirmation": "EXCLUIR"}))
            .await;
        assert_eq!(res.status_code(), 401);
        let depois = users::Model::find_by_email(&ctx.db, &u.user.email)
            .await
            .unwrap();
        assert!(
            depois.failed_login_attempts >= 1,
            "a tentativa errada deve ser contada"
        );
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn delete_with_password_and_confirmation_removes_account_and_data() {
    request::<App, _, _>(|req, ctx| async move {
        // arquivo de contas apagadas só deste teste
        let tombstones =
            std::env::temp_dir().join(format!("zz-teste-deleted-{}.log", uuid::Uuid::new_v4()));
        std::env::set_var("DELETED_PIDS_FILE", &tombstones);

        let u = prepare_data::init_user_login(&req, &ctx).await;
        let farm_id = cria_fazenda(&req, &u.token, "Fazenda Para Apagar").await;
        let (k, v) = prepare_data::auth_header(&u.token);
        let res = req
            .delete("/api/auth/account")
            .add_header(k, v)
            .json(&json!({"password": SENHA, "confirmation": "EXCLUIR"}))
            .await;
        assert_eq!(res.status_code(), 200);

        // a exclusão anota SÓ o identificador anônimo (sem nome nem e-mail)
        let noted = std::fs::read_to_string(&tombstones).unwrap();
        assert!(noted.contains(&u.user.pid.to_string()));
        assert!(!noted.contains(&u.user.email));
        assert!(!noted.contains(&u.user.name));
        let _ = std::fs::remove_file(&tombstones);
        std::env::remove_var("DELETED_PIDS_FILE");
        assert!(users::Model::find_by_email(&ctx.db, &u.user.email)
            .await
            .is_err());
        assert!(farms::Entity::find_by_id(farm_id)
            .one(&ctx.db)
            .await
            .unwrap()
            .is_none());
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn failed_tombstone_write_keeps_the_account_and_data() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await;
        let farm_id = cria_fazenda(&req, &u.token, "Fazenda Preservada").await;
        std::env::set_var("DELETED_PIDS_FILE", std::env::temp_dir());
        let (k, v) = prepare_data::auth_header(&u.token);
        let res = req.delete("/api/auth/account")
            .add_header(k, v)
            .json(&json!({"password": SENHA, "confirmation": "EXCLUIR"}))
            .await;
        assert_ne!(res.status_code(), 200);
        assert!(users::Model::find_by_email(&ctx.db, &u.user.email).await.is_ok());
        assert!(farms::Entity::find_by_id(farm_id).one(&ctx.db).await.unwrap().is_some());
        std::env::remove_var("DELETED_PIDS_FILE");
    }).await;
}

#[tokio::test]
#[serial_test::serial]
async fn master_account_cannot_be_deleted() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await;
        let mut a = u.user.clone().into_active_model();
        a.role = Set(users::ROLE_MASTER.to_string());
        a.update(&ctx.db).await.unwrap();
        let (k, v) = prepare_data::auth_header(&u.token);
        let res = req
            .delete("/api/auth/account")
            .add_header(k, v)
            .json(&json!({"password": SENHA, "confirmation": "EXCLUIR"}))
            .await;
        assert_eq!(res.status_code(), 403);
        assert!(users::Model::find_by_email(&ctx.db, &u.user.email)
            .await
            .is_ok());
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn account_summary_counts_what_will_be_deleted_and_needs_login() {
    request::<App, _, _>(|req, ctx| async move {
        let sem_login = req.get("/api/auth/account-summary").await;
        assert_eq!(sem_login.status_code(), 401);

        let u = prepare_data::init_user_login(&req, &ctx).await;
        cria_fazenda(&req, &u.token, "Fazenda Contada").await;
        let (k, v) = prepare_data::auth_header(&u.token);
        let res = req.get("/api/auth/account-summary").add_header(k, v).await;
        assert_eq!(res.status_code(), 200);
        let j: serde_json::Value = serde_json::from_str(&res.text()).unwrap();
        assert_eq!(j["fazendas"], 1);
        assert_eq!(j["vendas"], 0);
        assert_eq!(j["lotes_publicos"], 0);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn account_page_shows_the_irreversible_warnings() {
    request::<App, _, _>(|req, _ctx| async move {
        let res = req.get("/conta").await;
        assert_eq!(res.status_code(), 200);
        let html = res.text();
        for trecho in [
            "Excluir minha conta",
            "Baixar meus dados",
            "EXCLUIR",
            "não pode ser desfeita",
            "14 dias",
            "LGPD",
        ] {
            assert!(html.contains(trecho), "a tela deve conter: {trecho}");
        }
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn legal_pages_point_to_the_button_and_state_the_backup_window() {
    request::<App, _, _>(|req, _ctx| async move {
        let priv_html = req.get("/privacidade").await.text();
        assert!(priv_html.contains("Excluir minha conta"));
        assert!(priv_html.contains("14 dias"));
        assert!(!priv_html.contains("de forma imediata"));
        let termos = req.get("/termos").await.text();
        assert!(termos.contains("Excluir minha conta"));
    })
    .await;
}
