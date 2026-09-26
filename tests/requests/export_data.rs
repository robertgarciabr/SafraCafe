//! Baixar meus dados (LGPD, portabilidade): exige a senha atual, como a exclusão de conta. Quem
//! pegar uma sessão aberta não leva os dados sem saber a senha; senha errada conta como tentativa
//! falha; a rota antiga (GET, sem senha) não existe mais.

use super::prepare_data;
use loco_rs::testing::prelude::*;
use safracafe::{app::App, models::users};
use serde_json::json;

const SENHA: &str = "1234"; // senha do usuário criado por prepare_data::init_user_login

#[tokio::test]
#[serial_test::serial]
async fn export_with_correct_password_returns_the_data() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await;
        let (k, v) = prepare_data::auth_header(&u.token);
        let farm = req
            .post("/farms/api/farms")
            .add_header(k.clone(), v.clone())
            .json(&json!({"name": "Fazenda Exportada", "municipality": "Cachoeiro", "total_area": 2.0}))
            .await;
        assert_eq!(farm.status_code(), 200);

        let res = req
            .post("/api/auth/export-data")
            .add_header(k, v)
            .json(&json!({"password": SENHA}))
            .await;
        assert_eq!(res.status_code(), 200);
        let body: serde_json::Value = serde_json::from_str(&res.text()).unwrap();
        assert_eq!(body["usuario"]["email"].as_str().unwrap(), u.user.email);
        assert_eq!(body["fazendas"][0]["name"], "Fazenda Exportada");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn export_with_wrong_password_is_refused_and_counts_the_failure() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await;
        let (k, v) = prepare_data::auth_header(&u.token);
        let res = req
            .post("/api/auth/export-data")
            .add_header(k, v)
            .json(&json!({"password": "senha-errada"}))
            .await;
        assert_eq!(res.status_code(), 401);
        assert!(
            !res.text().contains(&u.user.email),
            "nenhum dado pode sair com a senha errada"
        );
        let depois = users::Model::find_by_email(&ctx.db, &u.user.email)
            .await
            .unwrap();
        assert!(depois.failed_login_attempts >= 1);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn export_without_password_or_without_login_or_by_get_is_refused() {
    request::<App, _, _>(|req, ctx| async move {
        let u = prepare_data::init_user_login(&req, &ctx).await;
        let (k, v) = prepare_data::auth_header(&u.token);

        // sem a senha no corpo
        let sem_senha = req
            .post("/api/auth/export-data")
            .add_header(k.clone(), v.clone())
            .json(&json!({}))
            .await;
        assert_ne!(sem_senha.status_code(), 200);
        assert!(!sem_senha.text().contains(&u.user.email));

        // sem sessão
        let sem_login = req
            .post("/api/auth/export-data")
            .json(&json!({"password": SENHA}))
            .await;
        assert_eq!(sem_login.status_code(), 401);

        // a rota antiga (GET, só com a sessão) não entrega mais nada
        let antiga = req.get("/api/auth/export-data").add_header(k, v).await;
        assert_ne!(antiga.status_code(), 200);
        assert!(!antiga.text().contains(&u.user.email));
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn account_page_asks_for_the_password_before_downloading() {
    request::<App, _, _>(|req, _ctx| async move {
        let res = req.get("/conta").await;
        assert_eq!(res.status_code(), 200);
        let html = res.text();
        assert!(html.contains(r#"id="senha-download""#));
        assert!(html.contains("Baixar meus dados"));
    })
    .await;
}
