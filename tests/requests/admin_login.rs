//! O login do painel administrativo vive em `/coffee` (e não em `/coffee/login`).

use axum::http::{header, HeaderValue};
use loco_rs::testing::prelude::*;
use safracafe::{
    app::App,
    models::{_entities::admin_totp_secrets, users},
};
use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};
use serde_json::json;

#[tokio::test]
#[serial_test::serial]
async fn coffee_root_shows_login_form() {
    request::<App, _, _>(|req, _ctx| async move {
        let res = req.get("/coffee").await;
        assert_eq!(res.status_code().as_u16(), 200);
        assert!(res.text().contains(r#"action="/coffee""#));
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn coffee_login_old_path_redirects_to_root() {
    request::<App, _, _>(|req, _ctx| async move {
        let res = req.get("/coffee/login").await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert_eq!(res.header("location").to_str().unwrap(), "/coffee");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn coffee_dashboard_without_session_goes_to_root() {
    request::<App, _, _>(|req, _ctx| async move {
        let res = req.get("/coffee/dashboard").await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert_eq!(res.header("location").to_str().unwrap(), "/coffee");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn an_api_token_cannot_bypass_admin_totp_or_reveal_an_active_secret() {
    request::<App, _, _>(|req, ctx| async move {
        let email = "admin-token-api@test.com";
        req.post("/api/auth/register")
            .json(&json!({"name": "Admin Token", "email": email, "password": "CorrectPassword123"}))
            .await;
        let user = users::Model::find_by_email(&ctx.db, email).await.unwrap();
        let mut active = user.into_active_model();
        active.role = Set(users::ROLE_MASTER.to_string());
        active.approval_status = Set(users::STATUS_APPROVED.to_string());
        let admin = active.update(&ctx.db).await.unwrap();

        let secret = "JBSWY3DPEHPK3PXP";
        admin_totp_secrets::ActiveModel {
            user_id: Set(admin.id),
            secret_base32: Set(secret.to_string()),
            is_verified: Set(true),
            ..Default::default()
        }
        .insert(&ctx.db)
        .await
        .unwrap();

        let jwt = ctx.config.get_jwt_config().unwrap();
        let api_token = admin.generate_jwt(&jwt.secret, jwt.expiration).unwrap();
        for (cookie_name, path) in [
            ("coffee_auth_session", "/coffee/users"),
            ("coffee_2fa_pending", "/coffee/setup-2fa"),
        ] {
            let cookie = HeaderValue::from_str(&format!("{cookie_name}={api_token}")).unwrap();
            let res = req.get(path).add_header(header::COOKIE, cookie).await;
            assert_eq!(res.status_code().as_u16(), 303, "{path}");
            assert_eq!(res.header("location").to_str().unwrap(), "/coffee");
            assert!(!res.text().contains(secret));
        }

        let mut claims = serde_json::Map::new();
        claims.insert("step".into(), "totp_setup".into());
        let setup_token = loco_rs::auth::jwt::JWT::new(&jwt.secret)
            .generate_token(300, admin.pid.to_string(), claims)
            .unwrap();
        let cookie = HeaderValue::from_str(&format!("coffee_2fa_pending={setup_token}")).unwrap();
        let res = req.get("/coffee/setup-2fa").add_header(header::COOKIE, cookie).await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert!(!res.text().contains(secret));
    })
    .await;
}
