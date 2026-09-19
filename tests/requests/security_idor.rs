use loco_rs::testing::prelude::*;
use loco_rs::{app::AppContext, TestServer};
use safracafe::{app::App, models::users, views::auth::LoginResponse};
use axum::http::{HeaderName, HeaderValue};
use serde_json::json;
use sea_orm::{ActiveModelTrait, Set, IntoActiveModel};

pub fn auth_header(token: &str) -> (HeaderName, HeaderValue) {
    let auth_header_value = HeaderValue::from_str(&format!("Bearer {}", &token)).unwrap();
    (HeaderName::from_static("authorization"), auth_header_value)
}

async fn create_and_login_user(request: &TestServer, ctx: &AppContext, email: &str) -> (users::Model, String) {
    let register_payload = json!({
        "name": "Test User",
        "email": email,
        "password": "Password123"
    });

    request.post("/api/auth/register").json(&register_payload).await;
    
    let user = users::Model::find_by_email(&ctx.db, email).await.unwrap();
    
    let mut active_user = user.into_active_model();
    active_user.email_verified_at = Set(Some(chrono::Utc::now().into()));
    let user = active_user.update(&ctx.db).await.unwrap();

    let response = request
        .post("/api/auth/login")
        .json(&json!({ "email": email, "password": "Password123" }))
        .await;

    let login_response: LoginResponse = serde_json::from_str(&response.text()).unwrap();
    (user, login_response.token)
}

#[tokio::test]
#[serial_test::serial]
async fn test_idor_protection_on_costs_and_plots() {
    request::<App, _, _>(|req, ctx| async move {
        let (user_a, token_a) = create_and_login_user(&req, &ctx, "user_a@test.com").await;
        let (user_b, token_b) = create_and_login_user(&req, &ctx, "user_b@test.com").await;

        let res_farm_a = req.post("/farms/api/farms")
            .add_header(auth_header(&token_a).0, auth_header(&token_a).1)
            .json(&json!({
                "name": "Fazenda do A",
                "municipality": "Cachoeiro",
                "total_area": 10.5
            }))
            .await;
            
        assert_eq!(res_farm_a.status_code(), 200, "User A should create farm");
        
        let farm_json: serde_json::Value = serde_json::from_str(&res_farm_a.text()).unwrap();
        let farm_id_a = farm_json["id"].as_i64().unwrap();

        let res_cost_b = req.post("/costs/api/costs")
            .add_header(auth_header(&token_b).0, auth_header(&token_b).1)
            .json(&json!({
                "category": "Insumo",
                "amount": 500.0,
                "date": "2024-01-01",
                "farm_id": farm_id_a,
                "plot_id": 0
            }))
            .await;

        assert_eq!(res_cost_b.status_code(), 401, "Security Fail: User B bypassed IDOR on User A's farm!");

        let res_plot_b = req.post("/plots/api/plots")
            .add_header(auth_header(&token_b).0, auth_header(&token_b).1)
            .json(&json!({
                "name": "Talhão do Mal",
                "area": 5.0,
                "variety": "Conilon",
                "farm_id": farm_id_a
            }))
            .await;

        assert_eq!(res_plot_b.status_code(), 401, "Security Fail: User B created a plot on User A's farm!");
    })
    .await;
}
