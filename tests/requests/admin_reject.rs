//! Botão "Rejeitar" do painel (`POST /coffee/users/{id}/reject`): cadastro pendente recusado é
//! APAGADO (LGPD); quem já foi aprovado não é apagado (vira "recusado"/suspenso); sem sessão de
//! admin nada acontece.

use axum::http::{header, HeaderValue};
use loco_rs::testing::prelude::*;
use safracafe::{app::App, models::users};
use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};
use serde_json::json;

async fn master_cookie(req: &loco_rs::TestServer, ctx: &loco_rs::app::AppContext) -> HeaderValue {
    let email = "admin-recusa@test.com";
    req.post("/api/auth/register")
        .json(&json!({"name": "Admin Teste", "email": email, "password": "CorrectPassword123"}))
        .await;
    let user = users::Model::find_by_email(&ctx.db, email).await.unwrap();
    let mut active = user.into_active_model();
    active.role = Set(users::ROLE_MASTER.to_string());
    active.approval_status = Set(users::STATUS_APPROVED.to_string());
    active.email_verified_at = Set(Some(chrono::Utc::now().into()));
    let admin = active.update(&ctx.db).await.unwrap();

    let jwt_config = ctx.config.get_jwt_config().unwrap();
    let token = loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
        .generate_token(3600, admin.pid.to_string(), serde_json::Map::new())
        .unwrap();
    HeaderValue::from_str(&format!("coffee_auth_session={token}")).unwrap()
}

async fn register(req: &loco_rs::TestServer, ctx: &loco_rs::app::AppContext, email: &str) -> i64 {
    let res = req
        .post("/api/auth/register")
        .json(&json!({"name": "Produtor Teste", "email": email, "password": "CorrectPassword123"}))
        .await;
    assert_eq!(res.status_code().as_u16(), 200);
    users::Model::find_by_email(&ctx.db, email)
        .await
        .unwrap()
        .id
}

#[tokio::test]
#[serial_test::serial]
async fn admin_reject_button_deletes_a_pending_registration() {
    request::<App, _, _>(|req, ctx| async move {
        let cookie = master_cookie(&req, &ctx).await;
        let id = register(&req, &ctx, "pendente-recusado@test.com").await;

        let res = req
            .post(&format!("/coffee/users/{id}/reject"))
            .add_header(header::COOKIE, cookie)
            .await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert_eq!(
            res.header("location").to_str().unwrap(),
            "/coffee/dashboard"
        );
        assert!(
            users::Model::find_by_email(&ctx.db, "pendente-recusado@test.com")
                .await
                .is_err()
        );

        // o e-mail ficou livre: quem foi recusado pode pedir de novo
        register(&req, &ctx, "pendente-recusado@test.com").await;
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn admin_reject_on_an_approved_user_does_not_delete_data() {
    request::<App, _, _>(|req, ctx| async move {
        let cookie = master_cookie(&req, &ctx).await;
        let id = register(&req, &ctx, "aprovado-suspenso@test.com").await;
        let user = users::Model::find_by_email(&ctx.db, "aprovado-suspenso@test.com")
            .await
            .unwrap();
        let mut active = user.into_active_model();
        active.approval_status = Set(users::STATUS_APPROVED.to_string());
        active.update(&ctx.db).await.unwrap();

        let res = req
            .post(&format!("/coffee/users/{id}/reject"))
            .add_header(header::COOKIE, cookie)
            .await;
        assert_eq!(res.status_code().as_u16(), 303);

        let after = users::Model::find_by_email(&ctx.db, "aprovado-suspenso@test.com")
            .await
            .unwrap();
        assert_eq!(after.approval_status, users::STATUS_REJECTED);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn reject_without_admin_session_changes_nothing() {
    request::<App, _, _>(|req, ctx| async move {
        let id = register(&req, &ctx, "sem-sessao@test.com").await;

        let res = req.post(&format!("/coffee/users/{id}/reject")).await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert_eq!(res.header("location").to_str().unwrap(), "/coffee");

        let after = users::Model::find_by_email(&ctx.db, "sem-sessao@test.com")
            .await
            .unwrap();
        assert_eq!(after.approval_status, users::STATUS_PENDING);
    })
    .await;
}
