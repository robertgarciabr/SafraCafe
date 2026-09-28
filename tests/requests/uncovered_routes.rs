//! Rotas que nenhum teste HTTP chamava: métricas do painel, CSV de vendas e de colheitas, e no
//! painel administrativo (`/coffee`) o 2FA, suspender, desbloquear e trocar plano.

use axum::http::{header, HeaderValue};
use loco_rs::testing::prelude::*;
use safracafe::{app::App, models::users};
use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};
use serde_json::json;

use super::prepare_data;

fn jwt_for(ctx: &loco_rs::app::AppContext, pid: &str, secs: u64, step: &str) -> String {
    let jwt_config = ctx.config.get_jwt_config().unwrap();
    let mut claims = serde_json::Map::new();
    claims.insert("step".into(), step.into());
    loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
        .generate_token(secs, pid.to_string(), claims)
        .unwrap()
}

async fn master(req: &loco_rs::TestServer, ctx: &loco_rs::app::AppContext) -> users::Model {
    let email = "master-rotas@test.com";
    req.post("/api/auth/register")
        .json(&json!({"name": "Admin Teste", "email": email, "password": "CorrectPassword123"}))
        .await;
    let user = users::Model::find_by_email(&ctx.db, email).await.unwrap();
    let mut active = user.into_active_model();
    active.role = Set(users::ROLE_MASTER.to_string());
    active.approval_status = Set(users::STATUS_APPROVED.to_string());
    active.update(&ctx.db).await.unwrap()
}

fn cookie(name: &str, token: &str) -> HeaderValue {
    HeaderValue::from_str(&format!("{name}={token}")).unwrap()
}

async fn producer(
    req: &loco_rs::TestServer,
    ctx: &loco_rs::app::AppContext,
    email: &str,
) -> users::Model {
    req.post("/api/auth/register")
        .json(&json!({"name": "Produtor Teste", "email": email, "password": "CorrectPassword123"}))
        .await;
    users::Model::find_by_email(&ctx.db, email).await.unwrap()
}

#[tokio::test]
#[serial_test::serial]
async fn dashboard_metrics_needs_login_and_returns_json() {
    request::<App, _, _>(|req, ctx| async move {
        let res = req.get("/api/dashboard/metrics").await;
        assert_eq!(res.status_code().as_u16(), 401);

        let login = prepare_data::init_user_login(&req, &ctx).await;
        let (n, v) = prepare_data::auth_header(&login.token);
        let res = req.get("/api/dashboard/metrics").add_header(n, v).await;
        assert_eq!(res.status_code().as_u16(), 200);
        let body: serde_json::Value = serde_json::from_str(&res.text()).unwrap();
        assert!(body.get("avg_cost_per_bag").is_some());
        assert!(body.get("chart_years").is_some());
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn sales_and_harvests_csv_need_login_and_return_csv() {
    request::<App, _, _>(|req, ctx| async move {
        for path in ["/api/reports/sales.csv", "/api/reports/harvests.csv"] {
            assert_eq!(req.get(path).await.status_code().as_u16(), 401, "{path}");
        }

        let login = prepare_data::init_user_login(&req, &ctx).await;
        for (path, header_line) in [
            ("/api/reports/sales.csv", "id,data,colheita_id"),
            ("/api/reports/harvests.csv", "id,"),
        ] {
            let (n, v) = prepare_data::auth_header(&login.token);
            let res = req.get(path).add_header(n, v).await;
            assert_eq!(res.status_code().as_u16(), 200, "{path}");
            assert!(res
                .header("content-type")
                .to_str()
                .unwrap()
                .starts_with("text/csv"));
            assert!(res.text().starts_with(header_line), "{path}");
        }
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn admin_suspend_unlock_and_plan_work_for_master_and_are_refused_without_session() {
    request::<App, _, _>(|req, ctx| async move {
        let admin = master(&req, &ctx).await;
        let session = cookie("coffee_auth_session", &super::admin_session_token(&ctx, &admin).await);
        let target = producer(&req, &ctx, "alvo-admin@test.com").await;

        for path in ["suspend", "unlock", "plan"] {
            let res = req
                .post(&format!("/coffee/users/{}/{path}", target.id))
                .form(&json!({"plan": "safra_pro"}))
                .await;
            assert_eq!(res.status_code().as_u16(), 303, "{path}");
            assert_eq!(res.header("location").to_str().unwrap(), "/coffee", "{path}");
        }
        let unchanged = users::Model::find_by_email(&ctx.db, "alvo-admin@test.com")
            .await
            .unwrap();
        assert_eq!(unchanged.approval_status, users::STATUS_PENDING);
        assert_eq!(unchanged.subscription_plan, "free_tier");

        let res = req
            .post(&format!("/coffee/users/{}/suspend", target.id))
            .add_header(header::COOKIE, session.clone())
            .await;
        assert_eq!(res.status_code().as_u16(), 303);
        let after = users::Model::find_by_email(&ctx.db, "alvo-admin@test.com")
            .await
            .unwrap();
        assert_eq!(after.approval_status, users::STATUS_REJECTED);

        let mut active = after.into_active_model();
        active.failed_login_attempts = Set(5);
        active.locked_until = Set(Some(
            (chrono::Utc::now() + chrono::Duration::hours(1)).into(),
        ));
        active.update(&ctx.db).await.unwrap();
        let res = req
            .post(&format!("/coffee/users/{}/unlock", target.id))
            .add_header(header::COOKIE, session.clone())
            .await;
        assert_eq!(res.status_code().as_u16(), 303);
        let after = users::Model::find_by_email(&ctx.db, "alvo-admin@test.com")
            .await
            .unwrap();
        assert_eq!(after.failed_login_attempts, 0);
        assert!(after.locked_until.is_none());

        let res = req
            .post(&format!("/coffee/users/{}/plan", target.id))
            .add_header(header::COOKIE, session)
            .form(&json!({"plan": "safra_pro"}))
            .await;
        assert_eq!(res.status_code().as_u16(), 303);
        let after = users::Model::find_by_email(&ctx.db, "alvo-admin@test.com")
            .await
            .unwrap();
        assert_eq!(after.subscription_plan, "safra_pro");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn admin_2fa_pages_need_the_pending_cookie_and_refuse_a_wrong_code() {
    request::<App, _, _>(|req, ctx| async move {
        for path in ["/coffee/setup-2fa", "/coffee/verify-2fa"] {
            let res = req.get(path).await;
            assert_eq!(res.status_code().as_u16(), 303, "GET {path}");
            assert_eq!(res.header("location").to_str().unwrap(), "/coffee");
            let res = req.post(path).form(&json!({"code": "000000"})).await;
            assert_eq!(res.status_code().as_u16(), 303, "POST {path}");
            assert_eq!(res.header("location").to_str().unwrap(), "/coffee");
        }

        let admin = master(&req, &ctx).await;
        let pending_setup = cookie(
            "coffee_2fa_pending",
            &jwt_for(&ctx, &admin.pid.to_string(), 120, "totp_setup"),
        );

        let res = req
            .get("/coffee/setup-2fa")
            .add_header(header::COOKIE, pending_setup.clone())
            .await;
        assert_eq!(res.status_code().as_u16(), 200);
        let res = req
            .get("/coffee/verify-2fa")
            .add_header(header::COOKIE, pending_setup.clone())
            .await;
        assert_eq!(res.status_code().as_u16(), 303);

        let pending_challenge = cookie(
            "coffee_2fa_pending",
            &jwt_for(&ctx, &admin.pid.to_string(), 120, "totp_challenge"),
        );
        let res = req
            .get("/coffee/setup-2fa")
            .add_header(header::COOKIE, pending_challenge.clone())
            .await;
        assert_eq!(res.status_code().as_u16(), 303);
        let res = req
            .get("/coffee/verify-2fa")
            .add_header(header::COOKIE, pending_challenge.clone())
            .await;
        assert_eq!(res.status_code().as_u16(), 200);

        for (path, pending) in [("/coffee/setup-2fa", pending_setup), ("/coffee/verify-2fa", pending_challenge)] {
            let res = req
                .post(path)
                .add_header(header::COOKIE, pending)
                .form(&json!({"code": "000000"}))
                .await;
            assert_eq!(res.status_code().as_u16(), 303, "POST {path}");
            assert!(
                res.headers()
                    .get_all(header::SET_COOKIE)
                    .iter()
                    .all(|c| !c.to_str().unwrap().starts_with("coffee_auth_session=")),
                "código errado não pode emitir sessão ({path})"
            );
        }
    })
    .await;
}
