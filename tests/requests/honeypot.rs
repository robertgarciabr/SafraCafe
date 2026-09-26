//! Honeypot `/admin`: cada acesso é gravado em `admin_access_attempts` (com IP, agente,
//! país etc.), a armadilha continua redirecionando, e o painel `/coffee/dashboard` mostra
//! os dados com escape (um agente malicioso não pode injetar HTML no painel do admin).

use axum::http::{header, HeaderName, HeaderValue};
use loco_rs::testing::prelude::*;
use safracafe::{
    app::App,
    models::{admin_access_attempts, users},
};
use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};
use serde_json::json;

fn hdr(name: &'static str, value: &str) -> (HeaderName, HeaderValue) {
    (
        HeaderName::from_static(name),
        HeaderValue::from_bytes(value.as_bytes()).unwrap(),
    )
}

#[tokio::test]
#[serial_test::serial]
async fn honeypot_records_full_attempt_and_still_redirects() {
    request::<App, _, _>(|req, ctx| async move {
        let before = admin_access_attempts::Model::all_newest_first(&ctx.db)
            .await
            .unwrap()
            .len();

        let mut r = req.get("/admin/wp-login.php?user=root");
        for (n, v) in [
            hdr("cf-connecting-ip", "9.9.9.9"), // ignorado: só vale o X-Forwarded-For do Caddy
            hdr("x-forwarded-for", "198.51.100.1, 203.0.113.7"),
            hdr("user-agent", "sqlmap/1.7"),
            hdr("cf-ipcountry", "RU"),
            hdr("cf-ray", "abc123-GRU"),
            hdr("referer", "https://exemplo.test/"),
            hdr("accept-language", "ru-RU"),
        ] {
            r = r.add_header(n, v);
        }
        let res = r.await;

        assert_eq!(res.status_code().as_u16(), 307);
        assert!(res
            .header("location")
            .to_str()
            .unwrap()
            .contains("youtube.com"));

        let rows = admin_access_attempts::Model::all_newest_first(&ctx.db)
            .await
            .unwrap();
        assert_eq!(rows.len(), before + 1);
        let a = &rows[0];
        assert_eq!(a.ip, "203.0.113.7");
        assert_eq!(a.ip_source, "x-forwarded-for");
        assert_eq!(a.method, "GET");
        assert_eq!(a.path, "/admin/wp-login.php");
        assert_eq!(a.query.as_deref(), Some("user=root"));
        assert_eq!(a.user_agent.as_deref(), Some("sqlmap/1.7"));
        assert_eq!(a.country.as_deref(), Some("RU"));
        assert_eq!(a.cf_ray.as_deref(), Some("abc123-GRU"));
        assert_eq!(a.referer.as_deref(), Some("https://exemplo.test/"));
        assert_eq!(a.accept_language.as_deref(), Some("ru-RU"));
        assert_eq!(
            a.forwarded_for.as_deref(),
            Some("198.51.100.1, 203.0.113.7")
        );
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn honeypot_logs_any_method_and_uses_last_forwarded_ip() {
    request::<App, _, _>(|req, ctx| async move {
        let (n, v) = hdr("x-forwarded-for", "198.51.100.1, 192.0.2.9");
        let res = req.post("/admin").add_header(n, v).await;
        assert_eq!(res.status_code().as_u16(), 307);

        let rows = admin_access_attempts::Model::all_newest_first(&ctx.db)
            .await
            .unwrap();
        let a = &rows[0];
        assert_eq!(a.method, "POST");
        assert_eq!(a.path, "/admin");
        // Vale o ÚLTIMO valor do X-Forwarded-For (o primeiro é forjável).
        assert_eq!(a.ip, "192.0.2.9");
        assert_eq!(a.ip_source, "x-forwarded-for");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn honeypot_clips_huge_headers_without_breaking_utf8() {
    request::<App, _, _>(|req, ctx| async move {
        let (n, v) = hdr("user-agent", &"é".repeat(3000));
        let res = req.get("/admin").add_header(n, v).await;
        assert_eq!(res.status_code().as_u16(), 307);

        let rows = admin_access_attempts::Model::all_newest_first(&ctx.db)
            .await
            .unwrap();
        assert_eq!(rows[0].user_agent.as_ref().unwrap().chars().count(), 400);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn coffee_security_page_lists_honeypot_attempts_with_escaping() {
    request::<App, _, _>(|req, ctx| async move {
        // Admin mestre aprovado com sessão válida.
        let email = "painel-honeypot@test.com";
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

        // Um "invasor" com User-Agent malicioso aciona a armadilha.
        let (n1, v1) = hdr("x-forwarded-for", "203.0.113.77");
        let (n2, v2) = hdr("user-agent", "<script>alert(1)</script>");
        req.get("/admin/x")
            .add_header(n1, v1)
            .add_header(n2, v2)
            .await;

        let res = req
            .get("/coffee/security")
            .add_header(
                header::COOKIE,
                HeaderValue::from_str(&format!("coffee_auth_session={token}")).unwrap(),
            )
            .await;
        assert_eq!(res.status_code().as_u16(), 200);
        let body = res.text();
        assert!(body.contains("Tentativas de acesso a /admin"));
        assert!(body.contains("203.0.113.77"));
        assert!(body.contains("/admin/x"));
        assert!(
            body.contains("&lt;script&gt;alert(1)&lt;&#x2F;script&gt;")
                || body.contains("&lt;script&gt;alert(1)&lt;/script&gt;")
        );
        assert!(!body.contains("<script>alert(1)</script>"));
    })
    .await;
}
