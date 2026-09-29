//! Achado real: o dashboard filtrava cotação por igualdade exata (`CoffeeType.eq("Conilon")`),
//! mas o worker grava o tipo completo ("Conilon Tipo 7/8 (Espírito Santo)", "Arábica Tipo 6
//! (Caparaó / Regional)"), nunca batia e o valor sempre aparecia R$ 0.0 no painel.

use axum::http::HeaderValue;
use loco_rs::testing::prelude::*;
use safracafe::{
    app::App,
    models::{_entities::{farms, harvests, plots, price_quotes, sales}, users},
    workers::fetch_quotes::Worker,
};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, IntoActiveModel};
use serde_json::json;

async fn master(
    req: &loco_rs::TestServer,
    ctx: &loco_rs::app::AppContext,
) -> (users::Model, HeaderValue) {
    req.post("/api/auth/register")
        .json(&json!({"name": "Admin Cotacoes", "email": "admin-cotacoes@test.com", "password": "CorrectPassword123"}))
        .await;
    let user = users::Model::find_by_email(&ctx.db, "admin-cotacoes@test.com").await.unwrap();
    let mut active = user.into_active_model();
    active.role = Set(users::ROLE_MASTER.to_string());
    active.approval_status = Set(users::STATUS_APPROVED.to_string());
    let admin = active.update(&ctx.db).await.unwrap();
    let token = super::admin_session_token(ctx, &admin).await;
    (admin, HeaderValue::from_str(&format!("coffee_auth_session={token}")).unwrap())
}

#[tokio::test]
#[serial_test::serial]
async fn dashboard_shows_the_real_quote_value_not_zero() {
    request::<App, _, _>(|req, ctx| async move {
        let (_admin, cookie) = master(&req, &ctx).await;

        let buyer_id = Worker::get_or_create_market_buyer(&ctx).await.unwrap();
        let item = price_quotes::ActiveModel {
            coffee_type: Set("Conilon Tipo 7/8 (Espírito Santo)".to_string()),
            price_per_bag: Set(908.0),
            date: Set(chrono::Local::now().date_naive()),
            source: Set("teste".to_string()),
            buyer_id: Set(buyer_id),
            ..Default::default()
        };
        item.insert(&ctx.db).await.unwrap();

        let html = req
            .get("/coffee/dashboard")
            .add_header(axum::http::header::COOKIE, cookie)
            .await
            .text();
        assert!(html.contains("908"), "cotação real deveria aparecer no dashboard, não 0: {html}");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn dashboard_macro_totals_match_farms_harvests_and_sales() {
    request::<App, _, _>(|req, ctx| async move {
        let (admin, cookie) = master(&req, &ctx).await;
        let now = chrono::Utc::now().into();
        let farm = farms::ActiveModel {
            name: Set("Fazenda do Painel".into()),
            municipality: Set("Castelo".into()),
            total_area: Set(12.5),
            user_id: Set(admin.id),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }.insert(&ctx.db).await.unwrap();
        let plot = plots::ActiveModel {
            name: Set("Talhão do Painel".into()),
            area: Set(12.5),
            variety: Set("Conilon".into()),
            farm_id: Set(farm.id),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }.insert(&ctx.db).await.unwrap();
        let harvest = harvests::ActiveModel {
            year: Set("2026".into()),
            bags_harvested: Set(Some(20)),
            plot_id: Set(plot.id),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        }.insert(&ctx.db).await.unwrap();
        let buyer_id = Worker::get_or_create_market_buyer(&ctx).await.unwrap();
        for (bags, price) in [(4, 100.0), (6, 150.0)] {
            sales::ActiveModel {
                bags_sold: Set(bags),
                price: Set(price),
                date: Set(chrono::Utc::now().date_naive()),
                harvest_id: Set(harvest.id),
                buyer_id: Set(buyer_id),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            }.insert(&ctx.db).await.unwrap();
        }
        let html = req.get("/coffee/dashboard")
            .add_header(axum::http::header::COOKIE, cookie)
            .await.text();
        assert!(html.contains("12.5 ha"), "{html}");
        assert!(html.contains("20 sacas"), "{html}");
        assert!(html.contains("10 sacas"), "{html}");
        assert!(html.contains("Preço Médio: R$ 130"), "{html}");
        assert!(html.contains("R$ 1300"), "{html}");
    }).await;
}
