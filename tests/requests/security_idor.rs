use super::prepare_data;
use loco_rs::testing::prelude::*;
use loco_rs::{app::AppContext, TestServer};
use safracafe::{app::App, models::{_entities::{costs, price_quotes, sales, sync_receipts}, users}, views::auth::LoginResponse, workers::fetch_quotes::{FetchedQuote, Worker}};
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter, Set};
use serde_json::json;

async fn create_and_login_user(
    request: &TestServer,
    ctx: &AppContext,
    email: &str,
) -> (users::Model, String) {
    let register_payload = json!({
        "name": "Test User",
        "email": email,
        "password": "Password123"
    });

    request
        .post("/api/auth/register")
        .json(&register_payload)
        .await;

    let user = users::Model::find_by_email(&ctx.db, email).await.unwrap();

    let mut active_user = user.into_active_model();
    active_user.email_verified_at = Set(Some(chrono::Utc::now().into()));
    let user = prepare_data::approve_accepting_terms(active_user, &ctx.db).await;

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
        let (_user_a, token_a) = create_and_login_user(&req, &ctx, "user_a@test.com").await;
        let (_user_b, token_b) = create_and_login_user(&req, &ctx, "user_b@test.com").await;

        let res_farm_a = req
            .post("/farms/api/farms")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Fazenda do A",
                "municipality": "Cachoeiro",
                "total_area": 10.5
            }))
            .await;

        assert_eq!(
            res_farm_a.status_code(),
            200,
            "User A should create farm, but got: {}",
            res_farm_a.text()
        );

        let farm_json: serde_json::Value = serde_json::from_str(&res_farm_a.text()).unwrap();
        let farm_id_a = farm_json["id"].as_i64().unwrap();

        let res_cost_b = req
            .post("/costs/api/costs")
            .add_header(
                prepare_data::auth_header(&token_b).0,
                prepare_data::auth_header(&token_b).1,
            )
            .json(&json!({
                "category": "Insumo",
                "amount": 500.0,
                "date": "2024-01-01",
                "farm_id": farm_id_a,
                "plot_id": 0
            }))
            .await;

        assert_eq!(
            res_cost_b.status_code(),
            401,
            "Security Fail: User B bypassed IDOR on User A's farm!"
        );

        let res_plot_b = req
            .post("/plots/api/plots")
            .add_header(
                prepare_data::auth_header(&token_b).0,
                prepare_data::auth_header(&token_b).1,
            )
            .json(&json!({
                "name": "Talhão do Mal",
                "area": 5.0,
                "variety": "Conilon",
                "farm_id": farm_id_a
            }))
            .await;

        assert_eq!(
            res_plot_b.status_code(),
            401,
            "Security Fail: User B created a plot on User A's farm!"
        );
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_idor_protection_on_sales() {
    request::<App, _, _>(|req, ctx| async move {
        let (_user_a, token_a) = create_and_login_user(&req, &ctx, "user_sale_a@test.com").await;
        let (_user_b, token_b) = create_and_login_user(&req, &ctx, "user_sale_b@test.com").await;

        // 1. User A cria fazenda, talhão e colheita
        let res_farm_a = req
            .post("/farms/api/farms")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Fazenda das Vendas",
                "municipality": "Cachoeiro",
                "total_area": 50.0
            }))
            .await;
        assert_eq!(res_farm_a.status_code(), 200);
        let farm_json: serde_json::Value = serde_json::from_str(&res_farm_a.text()).unwrap();
        let farm_id_a = farm_json["id"].as_i64().unwrap();

        let res_plot_a = req
            .post("/plots/api/plots")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Talhão Conilon A",
                "area": 20.0,
                "variety": "Conilon Vitória",
                "farm_id": farm_id_a
            }))
            .await;
        assert_eq!(res_plot_a.status_code(), 200);
        let plot_json: serde_json::Value = serde_json::from_str(&res_plot_a.text()).unwrap();
        let plot_id_a = plot_json["id"].as_i64().unwrap();

        let res_harvest_a = req
            .post("/harvests/api/harvests")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "plot_id": plot_id_a,
                "year": "2024",
                "bags_harvested": 100
            }))
            .await;
        assert_eq!(res_harvest_a.status_code(), 200);
        let harvest_json: serde_json::Value = serde_json::from_str(&res_harvest_a.text()).unwrap();
        let harvest_id_a = harvest_json["id"].as_i64().unwrap();

        // Cria comprador
        let res_buyer = req
            .post("/api/buyers")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Cooabriel",
                "buyer_type": "Cooperativa",
                "contact": "Gerente Comercial",
                "municipality": "São Gabriel da Palha"
            }))
            .await;
        assert_eq!(res_buyer.status_code(), 201);
        let buyer_json: serde_json::Value = serde_json::from_str(&res_buyer.text()).unwrap();
        let buyer_id = buyer_json["id"].as_i64().unwrap();

        // 2. User B tenta criar uma venda associada à colheita do User A -> DEVE RETORNAR 401
        let res_sale_b = req
            .post("/api/sales")
            .add_header(
                prepare_data::auth_header(&token_b).0,
                prepare_data::auth_header(&token_b).1,
            )
            .json(&json!({
                "bags_sold": 50,
                "price": 1200.0,
                "date": "2024-06-01",
                "harvest_id": harvest_id_a,
                "buyer_id": buyer_id
            }))
            .await;
        assert_eq!(
            res_sale_b.status_code(),
            401,
            "Security Fail: User B registered sale on User A's harvest!"
        );

        // 3. User A cria a venda com sucesso
        let res_sale_a = req
            .post("/api/sales")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "bags_sold": 30,
                "price": 1150.0,
                "date": "2024-06-01",
                "harvest_id": harvest_id_a,
                "buyer_id": buyer_id
            }))
            .await;
        assert_eq!(res_sale_a.status_code(), 201);
        let sale_json: serde_json::Value = serde_json::from_str(&res_sale_a.text()).unwrap();
        let sale_id_a = sale_json["id"].as_i64().unwrap();

        // 4. User B tenta obter a venda do User A -> DEVE RETORNAR 404
        let res_get_b = req
            .get(&format!("/api/sales/{sale_id_a}"))
            .add_header(
                prepare_data::auth_header(&token_b).0,
                prepare_data::auth_header(&token_b).1,
            )
            .await;
        assert_eq!(
            res_get_b.status_code(),
            404,
            "Security Fail: User B can see User A's sale by ID!"
        );

        // 5. User B lista vendas -> DEVE RETORNAR LISTA VAZIA (0 itens)
        let res_list_b = req
            .get("/api/sales")
            .add_header(
                prepare_data::auth_header(&token_b).0,
                prepare_data::auth_header(&token_b).1,
            )
            .await;
        assert_eq!(res_list_b.status_code(), 200);
        let list_json: serde_json::Value = serde_json::from_str(&res_list_b.text()).unwrap();
        assert_eq!(
            list_json["total_items"].as_i64().unwrap(),
            0,
            "Security Fail: User B can list User A's sales!"
        );

        // 6. User B tenta deletar a venda do User A -> DEVE RETORNAR 401
        let res_del_b = req
            .delete(&format!("/api/sales/{sale_id_a}"))
            .add_header(
                prepare_data::auth_header(&token_b).0,
                prepare_data::auth_header(&token_b).1,
            )
            .await;
        assert_eq!(
            res_del_b.status_code(),
            401,
            "Security Fail: User B deleted User A's sale!"
        );

        // 7. User A visualiza o resumo de vendas isolado
        let res_summary_a = req
            .get("/api/sales/summary")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .await;
        assert_eq!(res_summary_a.status_code(), 200);
        let summary_json: serde_json::Value = serde_json::from_str(&res_summary_a.text()).unwrap();
        assert_eq!(summary_json["available_bags"].as_i64().unwrap(), 70); // 100 colhidas - 30 vendidas
        assert_eq!(summary_json["total_revenue"].as_f64().unwrap(), 34500.0); // 30 * 1150
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn concurrent_sales_cannot_oversell() {
    request::<App, _, _>(|req, ctx| async move {
        let (_user, token) = create_and_login_user(&req, &ctx, "concurrent_sales@test.com").await;
        let auth = prepare_data::auth_header(&token);

        let farm = req.post("/farms/api/farms")
            .add_header(auth.0.clone(), auth.1.clone())
            .json(&json!({"name": "Fazenda Concorrente", "municipality": "Cachoeiro", "total_area": 10.0}))
            .await;
        assert_eq!(farm.status_code(), 200, "{}", farm.text());
        let farm_id = serde_json::from_str::<serde_json::Value>(&farm.text()).unwrap()["id"].as_i64().unwrap();

        let plot = req.post("/plots/api/plots")
            .add_header(auth.0.clone(), auth.1.clone())
            .json(&json!({"name": "Talhão Concorrente", "area": 5.0, "variety": "Conilon", "farm_id": farm_id}))
            .await;
        assert_eq!(plot.status_code(), 200, "{}", plot.text());
        let plot_id = serde_json::from_str::<serde_json::Value>(&plot.text()).unwrap()["id"].as_i64().unwrap();

        let harvest = req.post("/harvests/api/harvests")
            .add_header(auth.0.clone(), auth.1.clone())
            .json(&json!({"plot_id": plot_id, "year": "2024", "bags_harvested": 10}))
            .await;
        assert_eq!(harvest.status_code(), 200, "{}", harvest.text());
        let harvest_id = serde_json::from_str::<serde_json::Value>(&harvest.text()).unwrap()["id"].as_i64().unwrap();

        let buyer = req.post("/api/buyers")
            .add_header(auth.0.clone(), auth.1.clone())
            .json(&json!({"name": "Comprador Concorrente", "buyer_type": "Cooperativa", "contact": "Gerente", "municipality": "Cachoeiro"}))
            .await;
        assert_eq!(buyer.status_code(), 201, "{}", buyer.text());
        let buyer_id = serde_json::from_str::<serde_json::Value>(&buyer.text()).unwrap()["id"].as_i64().unwrap();

        let sale = json!({"bags_sold": 8, "price": 1000.0, "date": "2024-06-01", "harvest_id": harvest_id, "buyer_id": buyer_id});
        let first = req.post("/api/sales").add_header(auth.0.clone(), auth.1.clone()).json(&sale);
        let second = req.post("/api/sales").add_header(auth.0, auth.1).json(&sale);
        let (first, second) = tokio::join!(first, second);
        let mut statuses = [first.status_code(), second.status_code()];
        statuses.sort();
        assert_eq!(statuses, [201, 400], "first: {}; second: {}", first.text(), second.text());

        let recorded = sales::Entity::find()
            .filter(sales::Column::HarvestId.eq(harvest_id))
            .all(&ctx.db).await.unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].bags_sold, 8);
    }).await;
}

#[tokio::test]
#[serial_test::serial]
async fn harvest_picker_lists_only_owned_harvests() {
    request::<App, _, _>(|req, ctx| async move {
        let (_owner, owner_token) = create_and_login_user(&req, &ctx, "harvest_picker_owner@test.com").await;
        let (_other, other_token) = create_and_login_user(&req, &ctx, "harvest_picker_other@test.com").await;

        let farm = req.post("/farms/api/farms")
            .add_header(prepare_data::auth_header(&owner_token).0, prepare_data::auth_header(&owner_token).1)
            .json(&json!({"name": "Fazenda da seleção", "municipality": "Cachoeiro", "total_area": 10.0}))
            .await;
        assert_eq!(farm.status_code(), 200, "{}", farm.text());
        let farm_id = serde_json::from_str::<serde_json::Value>(&farm.text()).unwrap()["id"].as_i64().unwrap();
        let plot = req.post("/plots/api/plots")
            .add_header(prepare_data::auth_header(&owner_token).0, prepare_data::auth_header(&owner_token).1)
            .json(&json!({"name": "Talhão da seleção", "area": 5.0, "variety": "Conilon", "farm_id": farm_id}))
            .await;
        assert_eq!(plot.status_code(), 200, "{}", plot.text());
        let plot_id = serde_json::from_str::<serde_json::Value>(&plot.text()).unwrap()["id"].as_i64().unwrap();
        let harvest = req.post("/harvests/api/harvests")
            .add_header(prepare_data::auth_header(&owner_token).0, prepare_data::auth_header(&owner_token).1)
            .json(&json!({"plot_id": plot_id, "year": "2024", "bags_harvested": 10}))
            .await;
        assert_eq!(harvest.status_code(), 200, "{}", harvest.text());
        let harvest_id = serde_json::from_str::<serde_json::Value>(&harvest.text()).unwrap()["id"].as_i64().unwrap();

        assert_eq!(req.get("/api/harvests").await.status_code(), 401);
        let own = req.get("/api/harvests?page=1&page_size=100")
            .add_header(prepare_data::auth_header(&owner_token).0, prepare_data::auth_header(&owner_token).1)
            .await;
        assert_eq!(own.status_code(), 200, "{}", own.text());
        let own_body: serde_json::Value = serde_json::from_str(&own.text()).unwrap();
        assert_eq!(own_body["items"][0]["id"].as_i64(), Some(harvest_id));
        assert_eq!(own_body["total_items"].as_u64(), Some(1));

        let bounded = req.get("/api/harvests?page=0&page_size=999999")
            .add_header(prepare_data::auth_header(&owner_token).0, prepare_data::auth_header(&owner_token).1)
            .await;
        assert_eq!(bounded.status_code(), 200, "{}", bounded.text());
        let bounded_body: serde_json::Value = serde_json::from_str(&bounded.text()).unwrap();
        assert_eq!(bounded_body["page"].as_u64(), Some(1));
        assert_eq!(bounded_body["page_size"].as_u64(), Some(100));

        let other = req.get("/api/harvests?page=1&page_size=100")
            .add_header(prepare_data::auth_header(&other_token).0, prepare_data::auth_header(&other_token).1)
            .await;
        assert_eq!(other.status_code(), 200, "{}", other.text());
        let other_body: serde_json::Value = serde_json::from_str(&other.text()).unwrap();
        assert_eq!(other_body["total_items"].as_u64(), Some(0));
        assert_eq!(other_body["items"].as_array().unwrap().len(), 0);
    }).await;
}

#[tokio::test]
#[serial_test::serial]
async fn qa_endpoints_keep_mutations_inside_test_scope() {
    let prior_token = std::env::var("QA_TOKEN").ok();
    std::env::set_var("QA_TOKEN", "qa-scope-test-token");
    request::<App, _, _>(|req, ctx| async move {
        let test_email = "test+zz-teste-qa-scope@ronaldohomeserver.com";
        let other_email = "other-qa-scope@ronaldohomeserver.com";
        for email in [test_email, other_email] {
            let response = req.post("/api/auth/register")
                .json(&json!({"name": "QA Scope", "email": email, "password": "Password123"}))
                .await;
            assert_eq!(response.status_code(), 200, "{}", response.text());
        }

        let other = users::Model::find_by_email(&ctx.db, other_email).await.unwrap();
        let mut active = other.into_active_model();
        active.created_at = Set((chrono::Utc::now() - chrono::Duration::days(40)).into());
        active.update(&ctx.db).await.unwrap();

        let reject_age = req.post("/qa/users/age")
            .add_header("x-qa-token", "qa-scope-test-token")
            .json(&json!({"email": other_email, "days": 40})).await;
        assert_eq!(reject_age.status_code(), 400);
        let reject_approve = req.post("/qa/users/approve")
            .add_header("x-qa-token", "qa-scope-test-token")
            .json(&json!({"email": other_email})).await;
        assert_eq!(reject_approve.status_code(), 400);
        let reject_count = req.get(&format!("/qa/users/count?email={other_email}"))
            .add_header("x-qa-token", "qa-scope-test-token").await;
        assert_eq!(reject_count.status_code(), 400);
        let reject_clear = req.post("/qa/admin-log/clear")
            .add_header("x-qa-token", "qa-scope-test-token")
            .json(&json!({"prefix": ""})).await;
        assert_eq!(reject_clear.status_code(), 400);
        let reject_global_purge = req.post("/qa/tasks/purge-pending")
            .add_header("x-qa-token", "qa-scope-test-token")
            .json(&json!({"days": 30})).await;
        assert_ne!(reject_global_purge.status_code(), 200);

        let age = req.post("/qa/users/age")
            .add_header("x-qa-token", "qa-scope-test-token")
            .json(&json!({"email": test_email, "days": 40})).await;
        assert_eq!(age.status_code(), 200, "{}", age.text());
        let purge = req.post("/qa/tasks/purge-pending")
            .add_header("x-qa-token", "qa-scope-test-token")
            .json(&json!({"email": test_email, "days": 30})).await;
        assert_eq!(purge.status_code(), 200, "{}", purge.text());
        let body: serde_json::Value = serde_json::from_str(&purge.text()).unwrap();
        assert_eq!(body["apagados"].as_u64(), Some(1));
        assert!(users::Model::find_by_email(&ctx.db, test_email).await.is_err());
        assert!(users::Model::find_by_email(&ctx.db, other_email).await.is_ok());
    }).await;
    if let Some(token) = prior_token { std::env::set_var("QA_TOKEN", token); }
    else { std::env::remove_var("QA_TOKEN"); }
}

#[tokio::test]
#[serial_test::serial]
async fn qa_restore_requires_a_separate_infra_token() {
    let prior_qa = std::env::var("QA_TOKEN").ok();
    let prior_infra = std::env::var("QA_INFRA_TOKEN").ok();
    std::env::set_var("QA_TOKEN", "qa-narrow-test-token");
    std::env::set_var("QA_INFRA_TOKEN", "qa-infra-test-token");
    request::<App, _, _>(|req, _ctx| async move {
        let invalid_name = json!({"name": "../invalid"});
        let common = req.post("/qa/backups/restore")
            .add_header("x-qa-token", "qa-narrow-test-token")
            .json(&invalid_name).await;
        assert_eq!(common.status_code(), 401);
        let common_create = req.post("/qa/backups/create")
            .add_header("x-qa-token", "qa-narrow-test-token").await;
        assert_eq!(common_create.status_code(), 401);
        let common_reapply = req.post("/qa/tasks/reapply-deletions")
            .add_header("x-qa-token", "qa-narrow-test-token").await;
        assert_eq!(common_reapply.status_code(), 401);
        let infra = req.post("/qa/backups/restore")
            .add_header("x-qa-infra-token", "qa-infra-test-token")
            .json(&invalid_name).await;
        assert_eq!(infra.status_code(), 200);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&infra.text()).unwrap()["ok"], false);
        std::env::set_var("QA_INFRA_TOKEN", "qa-narrow-test-token");
        let duplicate = req.post("/qa/backups/restore")
            .add_header("x-qa-infra-token", "qa-narrow-test-token")
            .json(&invalid_name).await;
        assert_eq!(duplicate.status_code(), 401);
    }).await;
    if let Some(token) = prior_qa { std::env::set_var("QA_TOKEN", token); }
    else { std::env::remove_var("QA_TOKEN"); }
    if let Some(token) = prior_infra { std::env::set_var("QA_INFRA_TOKEN", token); }
    else { std::env::remove_var("QA_INFRA_TOKEN"); }
}

#[tokio::test]
#[serial_test::serial]
async fn test_backend_input_validation() {
    request::<App, _, _>(|req, ctx| async move {
        let (_user, token) = create_and_login_user(&req, &ctx, "val_user@test.com").await;

        // 1. Tentar criar fazenda com total_area <= 0 -> DEVE RETORNAR 400
        let res_farm_invalid_area = req
            .post("/farms/api/farms")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "name": "Fazenda Inválida",
                "municipality": "Cachoeiro",
                "total_area": 0.0
            }))
            .await;
        assert_eq!(
            res_farm_invalid_area.status_code(),
            400,
            "Security Fail: Farm allowed total_area <= 0!"
        );

        // 2. Tentar criar fazenda com nome vazio -> DEVE RETORNAR 400
        let res_farm_empty_name = req
            .post("/farms/api/farms")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "name": "   ",
                "municipality": "Cachoeiro",
                "total_area": 10.0
            }))
            .await;
        assert_eq!(
            res_farm_empty_name.status_code(),
            400,
            "Security Fail: Farm allowed blank name!"
        );

        // Criar fazenda e talhão válidos para teste de vendas
        let res_farm = req
            .post("/farms/api/farms")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "name": "Fazenda Validação",
                "municipality": "Cachoeiro",
                "total_area": 15.0
            }))
            .await;
        let farm_json: serde_json::Value = serde_json::from_str(&res_farm.text()).unwrap();
        let farm_id = farm_json["id"].as_i64().unwrap();

        let res_plot = req
            .post("/plots/api/plots")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "name": "Talhão Validação",
                "area": 5.0,
                "variety": "Conilon",
                "farm_id": farm_id
            }))
            .await;
        let plot_json: serde_json::Value = serde_json::from_str(&res_plot.text()).unwrap();
        let plot_id = plot_json["id"].as_i64().unwrap();

        let res_harvest = req
            .post("/harvests/api/harvests")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "plot_id": plot_id,
                "year": "2024",
                "bags_harvested": 50
            }))
            .await;
        let harvest_json: serde_json::Value = serde_json::from_str(&res_harvest.text()).unwrap();
        let harvest_id = harvest_json["id"].as_i64().unwrap();

        // Criar comprador para os testes de venda
        let res_buyer = req
            .post("/api/buyers")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "name": "Comprador Teste",
                "buyer_type": "Cooperativa"
            }))
            .await;
        let buyer_json: serde_json::Value = serde_json::from_str(&res_buyer.text()).unwrap();
        let buyer_id = buyer_json["id"].as_i64().unwrap();

        // 3. Tentar criar venda com bags_sold <= 0 -> DEVE RETORNAR 400
        let res_sale_zero_bags = req
            .post("/api/sales")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "bags_sold": 0,
                "price": 1000.0,
                "date": "2024-06-01",
                "harvest_id": harvest_id,
                "buyer_id": buyer_id
            }))
            .await;
        assert_eq!(
            res_sale_zero_bags.status_code(),
            400,
            "Security Fail: Sale allowed bags_sold <= 0!"
        );

        // 4. Tentar criar venda com price <= 0 -> DEVE RETORNAR 400
        let res_sale_zero_price = req
            .post("/api/sales")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "bags_sold": 10,
                "price": -100.0,
                "date": "2024-06-01",
                "harvest_id": harvest_id,
                "buyer_id": buyer_id
            }))
            .await;
        assert_eq!(
            res_sale_zero_price.status_code(),
            400,
            "Security Fail: Sale allowed price <= 0!"
        );

        // 5. Tentar enviar string "abc" no campo numérico bags_sold -> DEVE RETORNAR 422 (Serde/Axum deserialization error)
        let res_sale_string_numeric = req
            .post("/api/sales")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "bags_sold": "abc",
                "price": 1000.0,
                "date": "2024-06-01",
                "harvest_id": harvest_id,
                "buyer_id": buyer_id
            }))
            .await;
        assert_eq!(
            res_sale_string_numeric.status_code(),
            422,
            "Security Fail: String 'abc' accepted into numeric bags_sold!"
        );

        // 6. Tentar criar comprador com nome vazio -> DEVE RETORNAR 400
        let res_buyer_blank = req
            .post("/api/buyers")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "name": "",
                "buyer_type": "Cooperativa"
            }))
            .await;
        assert_eq!(
            res_buyer_blank.status_code(),
            400,
            "Security Fail: Buyer allowed blank name!"
        );

        // 7. Teste de Lógica de Negócio (Double-Spend / Overselling):
        // Colheita tem 50 sacas. Vender 30 sacas primeiro:
        let res_sale_first = req
            .post("/api/sales")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "bags_sold": 30,
                "price": 1100.0,
                "date": "2024-06-01",
                "harvest_id": harvest_id,
                "buyer_id": buyer_id
            }))
            .await;
        assert_eq!(res_sale_first.status_code(), 201);

        // Tentativa de double-spend: vender mais 25 sacas (restavam apenas 20) -> DEVE RETORNAR 400
        let res_sale_oversell = req
            .post("/api/sales")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "bags_sold": 25,
                "price": 1100.0,
                "date": "2024-06-01",
                "harvest_id": harvest_id,
                "buyer_id": buyer_id
            }))
            .await;
        assert_eq!(
            res_sale_oversell.status_code(),
            400,
            "Security Fail: Allowed overselling / double-spend of harvest bags!"
        );
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_offline_batch_sync() {
    let tombstones = prepare_data::set_tombstone_path();
    request::<App, _, _>(|req, ctx| async move {
        let (_user, token) = create_and_login_user(&req, &ctx, "sync_user@test.com").await;

        // 1. Criar fazenda e talhão primeiro para termos IDs válidos
        let res_farm = req
            .post("/farms/api/farms")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "name": "Fazenda Sync",
                "municipality": "Cachoeiro",
                "total_area": 25.0
            }))
            .await;
        let farm_json: serde_json::Value = serde_json::from_str(&res_farm.text()).unwrap();
        let farm_id = farm_json["id"].as_i64().unwrap();

        let res_plot = req
            .post("/plots/api/plots")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "name": "Talhão Sync 01",
                "area": 10.0,
                "variety": "Conilon",
                "farm_id": farm_id
            }))
            .await;
        let plot_json: serde_json::Value = serde_json::from_str(&res_plot.text()).unwrap();
        let plot_id = plot_json["id"].as_i64().unwrap();

        // 2. Simular envio de lote offline (contendo custo, colheita e um registro inválido com amount <= 0)
        let sync_payload = json!({
            "records": [
                {
                    "id": "00000000-0000-4000-8000-000000000001",
                    "type": "/costs/api/costs",
                    "data": {
                        "category": "Insumos",
                        "amount": 450.0,
                        "date": "2024-05-10",
                        "farm_id": farm_id,
                        "plot_id": plot_id,
                        "description": "Adubo sincronizado offline"
                    }
                },
                {
                    "id": "00000000-0000-4000-8000-000000000002",
                    "type": "/harvests/api/harvests",
                    "data": {
                        "plot_id": plot_id,
                        "year": "2024",
                        "bags_harvested": 85,
                        "harvest_type": "Manual"
                    }
                },
                {
                    "id": "00000000-0000-4000-8000-000000000003",
                    "type": "/costs/api/costs",
                    "data": {
                        "category": "Insumos Inválido",
                        "amount": -50.0,
                        "date": "2024-05-10",
                        "farm_id": farm_id,
                        "plot_id": plot_id
                    }
                }
            ]
        });

        let res_sync = req
            .post("/api/sync")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&sync_payload)
            .await;

        assert_eq!(res_sync.status_code(), 200);
        let sync_res: serde_json::Value = serde_json::from_str(&res_sync.text()).unwrap();
        assert_eq!(sync_res["total"].as_i64().unwrap(), 3);
        assert_eq!(sync_res["processed"].as_i64().unwrap(), 2);
        assert_eq!(sync_res["failed"].as_i64().unwrap(), 1);
        assert_eq!(sync_res["confirmed_ids"].as_array().unwrap().len(), 2);

        let retry = req.post("/api/sync")
            .add_header(prepare_data::auth_header(&token).0, prepare_data::auth_header(&token).1)
            .json(&sync_payload).await;
        assert_eq!(retry.status_code(), 200);
        let retry_body: serde_json::Value = serde_json::from_str(&retry.text()).unwrap();
        assert_eq!(retry_body["processed"], 2);
        assert_eq!(retry_body["failed"], 1);
        assert_eq!(costs::Entity::find().filter(costs::Column::FarmId.eq(farm_id)).all(&ctx.db).await.unwrap().len(), 1);

        let mut changed = sync_payload["records"][0].clone();
        changed["data"]["amount"] = json!(999.0);
        let conflict = req.post("/api/sync")
            .add_header(prepare_data::auth_header(&token).0, prepare_data::auth_header(&token).1)
            .json(&json!({"records": [changed]})).await;
        let conflict_body: serde_json::Value = serde_json::from_str(&conflict.text()).unwrap();
        assert_eq!(conflict_body["processed"], 0);
        assert_eq!(conflict_body["failed"], 1);
        assert!(conflict_body["confirmed_ids"].as_array().unwrap().is_empty());
        assert_eq!(sync_receipts::Entity::find().all(&ctx.db).await.unwrap().len(), 2);

        let deleted = req.delete("/api/auth/account")
            .add_header(prepare_data::auth_header(&token).0, prepare_data::auth_header(&token).1)
            .json(&json!({"password": "Password123", "confirmation": "EXCLUIR"})).await;
        assert_eq!(deleted.status_code(), 200, "{}", deleted.text());
        assert!(sync_receipts::Entity::find().all(&ctx.db).await.unwrap().is_empty());
    })
    .await;
    prepare_data::clear_tombstone_path(&tombstones);
}

#[tokio::test]
#[serial_test::serial]
async fn offline_cost_sync_rejects_a_foreign_plot_and_keeps_global_costs() {
    request::<App, _, _>(|req, ctx| async move {
        let (_a, token_a) = create_and_login_user(&req, &ctx, "sync-ownership-a@test.com").await;
        let (_b, token_b) = create_and_login_user(&req, &ctx, "sync-ownership-b@test.com").await;
        let mut ids = Vec::new();
        for (token, suffix) in [(&token_a, "A"), (&token_b, "B")] {
            let (name, value) = prepare_data::auth_header(token);
            let farm = req.post("/farms/api/farms")
                .add_header(name, value)
                .json(&json!({"name": format!("Fazenda {suffix}"), "municipality": "Teste", "total_area": 5.0}))
                .await;
            assert_eq!(farm.status_code(), 200);
            let farm: serde_json::Value = serde_json::from_str(&farm.text()).unwrap();
            let farm_id = farm["id"].as_i64().unwrap();
            let (name, value) = prepare_data::auth_header(token);
            let plot = req.post("/plots/api/plots")
                .add_header(name, value)
                .json(&json!({"name": format!("Talhão {suffix}"), "area": 1.0, "variety": "Conilon", "farm_id": farm_id}))
                .await;
            assert_eq!(plot.status_code(), 200);
            let plot: serde_json::Value = serde_json::from_str(&plot.text()).unwrap();
            ids.push((farm_id, plot["id"].as_i64().unwrap()));
        }
        let (farm_a, plot_a) = ids[0];
        let (_, plot_b) = ids[1];

        let cost = |plot_id: serde_json::Value| json!({
            "category": "Teste", "amount": 12.0, "date": "2024-05-10",
            "farm_id": farm_a, "plot_id": plot_id
        });
        let (name, value) = prepare_data::auth_header(&token_a);
        let normal = req.post("/costs/api/costs")
            .add_header(name, value)
            .json(&cost(json!(plot_b)))
            .await;
        assert_eq!(normal.status_code(), 400);

        let (name, value) = prepare_data::auth_header(&token_a);
        let synced = req.post("/api/sync")
            .add_header(name, value)
            .json(&json!({"records": [
                {"id": "00000000-0000-4000-8000-000000000004", "type": "cost", "data": cost(json!(plot_b))},
                {"id": "00000000-0000-4000-8000-000000000005", "type": "cost", "data": cost(json!(plot_a))},
                {"id": "00000000-0000-4000-8000-000000000006", "type": "cost", "data": cost(serde_json::Value::Null)}
            ]}))
            .await;
        assert_eq!(synced.status_code(), 200);
        let result: serde_json::Value = serde_json::from_str(&synced.text()).unwrap();
        assert_eq!(result["processed"], 2);
        assert_eq!(result["failed"], 1);

        let saved = costs::Entity::find()
            .filter(costs::Column::FarmId.eq(farm_a))
            .all(&ctx.db).await.unwrap();
        assert_eq!(saved.len(), 2);
        assert!(saved.iter().any(|row| row.plot_id == Some(plot_a)));
        assert!(saved.iter().any(|row| row.plot_id.is_none()));
        assert!(!saved.iter().any(|row| row.plot_id == Some(plot_b)));
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_crud_deletions_and_global_farm_cost() {
    request::<App, _, _>(|req, ctx| async move {
        let (_user_a, token_a) = create_and_login_user(&req, &ctx, "user_a_del@test.com").await;
        let (_user_b, token_b) = create_and_login_user(&req, &ctx, "user_b_del@test.com").await;

        // 1. User A cria uma fazenda
        let res_farm = req
            .post("/farms/api/farms")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Fazenda Deletável",
                "municipality": "Muqui",
                "total_area": 40.0
            }))
            .await;
        assert_eq!(res_farm.status_code(), 200);
        let farm_json: serde_json::Value = serde_json::from_str(&res_farm.text()).unwrap();
        let farm_id = farm_json["id"].as_i64().unwrap();

        // 2. User A cria um custo global na fazenda (plot_id = null)
        let res_cost_global = req
            .post("/costs/api/costs")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "category": "Energia Elétrica",
                "amount": 350.0,
                "date": "2024-06-01",
                "farm_id": farm_id,
                "plot_id": null,
                "description": "Conta de luz global da sede"
            }))
            .await;
        assert_eq!(res_cost_global.status_code(), 200);
        let cost_global_json: serde_json::Value =
            serde_json::from_str(&res_cost_global.text()).unwrap();
        let cost_id = cost_global_json["id"].as_i64().unwrap();

        // 3. User B tenta deletar o custo de User A -> DEVE RETORNAR 401 Unauthorized
        let res_del_cost_b = req
            .delete(&format!("/costs/api/costs/{cost_id}"))
            .add_header(
                prepare_data::auth_header(&token_b).0,
                prepare_data::auth_header(&token_b).1,
            )
            .await;
        assert_eq!(res_del_cost_b.status_code(), 401);

        // 4. User A deleta seu próprio custo -> DEVE RETORNAR 200
        let res_del_cost_a = req
            .delete(&format!("/costs/api/costs/{cost_id}"))
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .await;
        assert_eq!(res_del_cost_a.status_code(), 200);

        // 5. User B tenta deletar a fazenda de User A -> DEVE RETORNAR 401 Unauthorized
        let res_del_farm_b = req
            .delete(&format!("/farms/api/farms/{farm_id}"))
            .add_header(
                prepare_data::auth_header(&token_b).0,
                prepare_data::auth_header(&token_b).1,
            )
            .await;
        assert_eq!(res_del_farm_b.status_code(), 401);

        // 6. User A deleta sua própria fazenda -> DEVE RETORNAR 200
        let res_del_farm_a = req
            .delete(&format!("/farms/api/farms/{farm_id}"))
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .await;
        assert_eq!(res_del_farm_a.status_code(), 200);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_csv_reports_export_with_idor_isolation() {
    request::<App, _, _>(|req, ctx| async move {
        let (_user_a, token_a) = create_and_login_user(&req, &ctx, "rep_a@test.com").await;
        let (_user_b, token_b) = create_and_login_user(&req, &ctx, "rep_b@test.com").await;

        // User A cria fazenda e custo
        let res_farm = req
            .post("/farms/api/farms")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Fazenda Exportadora",
                "municipality": "Castelo",
                "total_area": 50.0
            }))
            .await;
        let farm_json: serde_json::Value = serde_json::from_str(&res_farm.text()).unwrap();
        let farm_id = farm_json["id"].as_i64().unwrap();

        req.post("/costs/api/costs")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "category": "Adubação Especial",
                "amount": 1800.0,
                "date": "2024-06-15",
                "farm_id": farm_id,
                "plot_id": null,
                "description": "Superfosfato"
            }))
            .await;

        // User A exporta CSV de custos -> Deve conter o custo cadastrado
        let res_csv_a = req
            .get("/api/reports/costs.csv")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .await;
        assert_eq!(res_csv_a.status_code(), 200);
        let csv_text_a = res_csv_a.text();
        assert!(csv_text_a.contains("Adubação Especial"));
        assert!(csv_text_a.contains("1800.00"));

        // User B exporta CSV de custos -> NÃO PODE conter dados de User A (isolamento IDOR)
        let res_csv_b = req
            .get("/api/reports/costs.csv")
            .add_header(
                prepare_data::auth_header(&token_b).0,
                prepare_data::auth_header(&token_b).1,
            )
            .await;
        assert_eq!(res_csv_b.status_code(), 200);
        let csv_text_b = res_csv_b.text();
        assert!(!csv_text_b.contains("Adubação Especial"));
        assert!(!csv_text_b.contains("1800.00"));
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn csv_export_keeps_untrusted_text_in_one_cell_without_formula_prefix() {
    request::<App, _, _>(|req, ctx| async move {
        let (_user, token) = create_and_login_user(&req, &ctx, "csv-safe@test.com").await;
        let farm = req.post("/farms/api/farms")
            .add_header(prepare_data::auth_header(&token).0, prepare_data::auth_header(&token).1)
            .json(&json!({"name": "Fazenda CSV", "municipality": "Castelo", "total_area": 5.0}))
            .await;
        assert_eq!(farm.status_code(), 200);
        let farm: serde_json::Value = serde_json::from_str(&farm.text()).unwrap();
        let cost = req.post("/costs/api/costs")
            .add_header(prepare_data::auth_header(&token).0, prepare_data::auth_header(&token).1)
            .json(&json!({
                "category": "=1+1",
                "amount": 10.0,
                "date": "2026-09-29",
                "farm_id": farm["id"],
                "plot_id": null,
                "description": "texto\"\n=2+2"
            }))
            .await;
        assert_eq!(cost.status_code(), 200, "{}", cost.text());
        let export = req.get("/api/reports/costs.csv")
            .add_header(prepare_data::auth_header(&token).0, prepare_data::auth_header(&token).1)
            .await;
        assert_eq!(export.status_code(), 200);
        let body = export.text();
        assert!(body.contains("\"'=1+1\""), "{body}");
        assert!(body.contains("\"texto\"\"\n=2+2\""), "{body}");
        assert_eq!(body.matches("=2+2").count(), 1);
    }).await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_harvester_and_picking_with_idor_protection() {
    request::<App, _, _>(|req, ctx| async move {
        let (_user_a, token_a) = create_and_login_user(&req, &ctx, "panha_a@test.com").await;
        let (_user_b, token_b) = create_and_login_user(&req, &ctx, "panha_b@test.com").await;

        // 1. User A cadastra um apanhador
        let res_worker_a = req
            .post("/api/harvesters")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Tião da Colheita",
                "document": "12345678900",
                "daily_rate": 120.0
            }))
            .await;
        assert_eq!(res_worker_a.status_code(), 200);
        let worker_json: serde_json::Value = serde_json::from_str(&res_worker_a.text()).unwrap();
        let worker_id_a = worker_json["id"].as_i64().unwrap();

        // 2. User A cadastra fazenda, talhão e colheita
        let res_farm = req
            .post("/farms/api/farms")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Fazenda Panha",
                "municipality": "Iúna",
                "total_area": 15.0
            }))
            .await;
        let farm_json: serde_json::Value = serde_json::from_str(&res_farm.text()).unwrap();
        let farm_id = farm_json["id"].as_i64().unwrap();

        let res_plot = req
            .post("/plots/api/plots")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Talhão Panha 1",
                "area": 5.0,
                "variety": "Catuaí 81",
                "farm_id": farm_id
            }))
            .await;
        let plot_json: serde_json::Value = serde_json::from_str(&res_plot.text()).unwrap();
        let plot_id = plot_json["id"].as_i64().unwrap();

        let res_harvest = req
            .post("/harvests/api/harvests")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "plot_id": plot_id,
                "year": "2024",
                "bags_harvested": 100
            }))
            .await;
        let harvest_json: serde_json::Value = serde_json::from_str(&res_harvest.text()).unwrap();
        let harvest_id = harvest_json["id"].as_i64().unwrap();

        // 3. User B tenta apontar panha no apanhador do User A -> DEVE FALHAR (401)
        let res_picking_attack = req
            .post("/api/pickings")
            .add_header(
                prepare_data::auth_header(&token_b).0,
                prepare_data::auth_header(&token_b).1,
            )
            .json(&json!({
                "harvester_id": worker_id_a,
                "harvest_id": harvest_id,
                "date": "2024-06-20",
                "volume_units": 10.0,
                "unit_price": 30.0,
                "advances": 0.0
            }))
            .await;
        assert_eq!(res_picking_attack.status_code(), 401);

        // 4. User A aponta panha com sucesso (10 latas a R$ 30, com R$ 50 de adiantamento)
        let res_picking_ok = req
            .post("/api/pickings")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "harvester_id": worker_id_a,
                "harvest_id": harvest_id,
                "date": "2024-06-20",
                "volume_units": 10.0,
                "unit_price": 30.0,
                "advances": 50.0
            }))
            .await;
        assert_eq!(res_picking_ok.status_code(), 200);
        let picking_json: serde_json::Value = serde_json::from_str(&res_picking_ok.text()).unwrap();
        assert_eq!(picking_json["total_due"].as_f64().unwrap(), 250.0); // 10 * 30 - 50 = 250
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_batch_trace_idor_and_public_access() {
    request::<App, _, _>(|req, ctx| async move {
        let (_user_a, token_a) = create_and_login_user(&req, &ctx, "trace_a@test.com").await;
        let (_user_b, token_b) = create_and_login_user(&req, &ctx, "trace_b@test.com").await;

        // 1. User A cadastra fazenda, talhão e colheita
        let res_farm = req
            .post("/farms/api/farms")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Fazenda Alto Caparaó",
                "municipality": "Dores do Rio Preto",
                "total_area": 25.0
            }))
            .await;
        let farm_json: serde_json::Value = serde_json::from_str(&res_farm.text()).unwrap();
        let farm_id = farm_json["id"].as_i64().unwrap();

        let res_plot = req
            .post("/plots/api/plots")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Talhão das Nuvens",
                "area": 4.0,
                "variety": "Catuaí Vermelho",
                "farm_id": farm_id
            }))
            .await;
        let plot_json: serde_json::Value = serde_json::from_str(&res_plot.text()).unwrap();
        let plot_id = plot_json["id"].as_i64().unwrap();

        let res_harvest = req
            .post("/harvests/api/harvests")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "plot_id": plot_id,
                "year": "2024",
                "bags_harvested": 50
            }))
            .await;
        let harvest_json: serde_json::Value = serde_json::from_str(&res_harvest.text()).unwrap();
        let harvest_id = harvest_json["id"].as_i64().unwrap();

        // 2. User B tenta emitir lote na colheita do User A -> DEVE RETORNAR 401
        let res_trace_attack = req
            .post("/api/traces")
            .add_header(
                prepare_data::auth_header(&token_b).0,
                prepare_data::auth_header(&token_b).1,
            )
            .json(&json!({
                "harvest_id": harvest_id,
                "batch_name": "Lote Pirata",
                "altitude": 1200
            }))
            .await;
        assert_eq!(res_trace_attack.status_code(), 401);

        // 3. User A emite o lote com pontuação SCA 87.5 e notas florais
        let res_trace_ok = req
            .post("/api/traces")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "harvest_id": harvest_id,
                "batch_name": "Micro-lote Caparaó Supremo",
                "altitude": 1250,
                "process_type": "Cereja Descascado",
                "sca_score": 87.5,
                "sensory_notes": "Floral de jasmim, mel de laranjeira e acidez brilhante"
            }))
            .await;
        assert_eq!(res_trace_ok.status_code(), 200);
        let trace_json: serde_json::Value = serde_json::from_str(&res_trace_ok.text()).unwrap();
        let public_code = trace_json["public_code"].as_str().unwrap();

        // 4. Acesso PÚBLICO à rota /trace/{code} sem token JWT -> DEVE RETORNAR 200 (HTML da ficha)
        let res_public_trace = req.get(&format!("/trace/{public_code}")).await;
        assert_eq!(res_public_trace.status_code(), 200);
        let public_html = res_public_trace.text();
        assert!(public_html.contains("Micro-lote Caparaó Supremo"));
        assert!(public_html.contains("1250 metros"));
        assert!(public_html.contains("87.5 pts"));
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_lcdpr_export_with_idor_isolation() {
    request::<App, _, _>(|req, ctx| async move {
        let (_user_a, token_a) = create_and_login_user(&req, &ctx, "lcdpr_a@test.com").await;
        let (_user_b, token_b) = create_and_login_user(&req, &ctx, "lcdpr_b@test.com").await;

        // User A cadastra fazenda e custo
        let res_farm = req
            .post("/farms/api/farms")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Fazenda Fiscal",
                "municipality": "Alegre",
                "total_area": 30.0
            }))
            .await;
        let farm_json: serde_json::Value = serde_json::from_str(&res_farm.text()).unwrap();
        let farm_id = farm_json["id"].as_i64().unwrap();

        req.post("/costs/api/costs")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "category": "Adubo Organomineral",
                "amount": 2500.0,
                "date": "2024-05-10",
                "farm_id": farm_id,
                "plot_id": null
            }))
            .await;

        // User A exporta LCDPR -> Deve conter registro 0000, 0030, Q100 e 9999
        let res_lcdpr_a = req
            .get("/api/reports/lcdpr.txt")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .await;
        assert_eq!(res_lcdpr_a.status_code(), 200);
        let lcdpr_txt_a = res_lcdpr_a.text();
        assert!(lcdpr_txt_a.contains("0000|LCDPR|0013|"));
        assert!(lcdpr_txt_a.contains("Fazenda Fiscal"));
        assert!(lcdpr_txt_a.contains("2500.00"));
        assert!(lcdpr_txt_a.contains("9999|FIM|SAFRACAFE"));

        // User B exporta LCDPR -> NÃO PODE conter Fazenda Fiscal nem 2500.00 (IDOR isolado)
        let res_lcdpr_b = req
            .get("/api/reports/lcdpr.txt")
            .add_header(
                prepare_data::auth_header(&token_b).0,
                prepare_data::auth_header(&token_b).1,
            )
            .await;
        assert_eq!(res_lcdpr_b.status_code(), 200);
        let lcdpr_txt_b = res_lcdpr_b.text();
        assert!(!lcdpr_txt_b.contains("Fazenda Fiscal"));
        assert!(!lcdpr_txt_b.contains("2500.00"));
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_crop_cycle_stages_and_safra_costs() {
    request::<App, _, _>(|req, ctx| async move {
        let (_user_a, token_a) = create_and_login_user(&req, &ctx, "ciclo_a@test.com").await;

        // 1. Cria fazenda
        let res_farm = req
            .post("/farms/api/farms")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "name": "Fazenda Ciclo Cafeeiro",
                "municipality": "Cachoeiro de Itapemirim",
                "total_area": 35.0
            }))
            .await;
        assert_eq!(res_farm.status_code(), 200);
        let farm_json: serde_json::Value = serde_json::from_str(&res_farm.text()).unwrap();
        let farm_id = farm_json["id"].as_i64().unwrap();

        // 2. Lança custos nas diversas etapas do ciclo do café
        let res_cost_preparo = req
            .post("/costs/api/costs")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "farm_id": farm_id,
                "plot_id": null,
                "crop_year": "2024/2025",
                "crop_stage": "1. Preparo do Solo",
                "cost_type": "Serviços & Frete",
                "category": "Calagem e Aração com Trator",
                "amount": 1400.0,
                "date": "2024-02-15",
                "description": "2 diárias de tratorista e 5 toneladas de calcário"
            }))
            .await;
        assert_eq!(res_cost_preparo.status_code(), 200);
        let cost_preparo_json: serde_json::Value =
            serde_json::from_str(&res_cost_preparo.text()).unwrap();
        assert_eq!(
            cost_preparo_json["crop_stage"].as_str().unwrap(),
            "1. Preparo do Solo"
        );
        assert_eq!(
            cost_preparo_json["crop_year"].as_str().unwrap(),
            "2024/2025"
        );
        assert_eq!(
            cost_preparo_json["cost_type"].as_str().unwrap(),
            "Serviços & Frete"
        );

        // 3. Lança custo de pós-colheita/secagem
        let res_cost_secagem = req
            .post("/costs/api/costs")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .json(&json!({
                "farm_id": farm_id,
                "plot_id": null,
                "crop_year": "2024/2025",
                "crop_stage": "5. Pós-Colheita / Secagem",
                "cost_type": "Combustível / Energia",
                "category": "Lenha de Eucalipto para Secador",
                "amount": 850.0,
                "date": "2024-06-25",
                "description": "Carga fechada de lenha de reflorestamento"
            }))
            .await;
        assert_eq!(res_cost_secagem.status_code(), 200);

        // 4. Exporta CSV e verifica se as etapas e safras estão presentes nas colunas
        let res_csv = req
            .get("/api/reports/costs.csv")
            .add_header(
                prepare_data::auth_header(&token_a).0,
                prepare_data::auth_header(&token_a).1,
            )
            .await;
        assert_eq!(res_csv.status_code(), 200);
        let csv_txt = res_csv.text();
        assert!(csv_txt.contains("1. Preparo do Solo"));
        assert!(csv_txt.contains("5. Pós-Colheita / Secagem"));
        assert!(csv_txt.contains("2024/2025"));
        assert!(csv_txt.contains("Combustível / Energia"));
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn manual_quotes_require_an_owned_buyer_and_do_not_replace_market_quotes() {
    request::<App, _, _>(|req, ctx| async move {
        let (_a, token_a) = create_and_login_user(&req, &ctx, "quotes-owner-a@test.com").await;
        let (_b, token_b) = create_and_login_user(&req, &ctx, "quotes-owner-b@test.com").await;
        let mut buyer_ids = Vec::new();
        for (token, suffix) in [(&token_a, "A"), (&token_b, "B")] {
            let (name, value) = prepare_data::auth_header(token);
            let buyer = req.post("/api/buyers")
                .add_header(name, value)
                .json(&json!({"name": format!("Comprador {suffix}"), "buyer_type": "Cooperativa"}))
                .await;
            assert_eq!(buyer.status_code(), 201);
            let buyer: serde_json::Value = serde_json::from_str(&buyer.text()).unwrap();
            buyer_ids.push(buyer["id"].as_i64().unwrap());
        }
        let market_id = Worker::get_or_create_market_buyer(&ctx).await.unwrap();
        assert_ne!(market_id, buyer_ids[0]);
        assert_ne!(market_id, buyer_ids[1]);

        let today = chrono::Local::now().date_naive();
        let payload = |buyer_id: i64| json!({
            "coffee_type": "Conilon Tipo 7/8 (Espírito Santo)",
            "price_per_bag": 1000.0,
            "date": today.to_string(),
            "source": "cotação manual",
            "buyer_id": buyer_id
        });
        for buyer_id in [buyer_ids[1], market_id] {
            let (name, value) = prepare_data::auth_header(&token_a);
            let response = req.post("/api/price-quotes")
                .add_header(name, value)
                .json(&payload(buyer_id)).await;
            assert_eq!(response.status_code(), 404);
        }
        let (name, value) = prepare_data::auth_header(&token_a);
        let own = req.post("/api/price-quotes")
            .add_header(name, value)
            .json(&payload(buyer_ids[0])).await;
        assert_eq!(own.status_code(), 201);

        Worker::save_quote(&ctx, FetchedQuote {
            coffee_type: "Conilon Tipo 7/8 (Espírito Santo)".to_string(),
            price_per_bag: 900.0,
            date: today,
            source: "worker de teste".to_string(),
        }).await.unwrap();
        let own_quote = price_quotes::Entity::find()
            .filter(price_quotes::Column::BuyerId.eq(buyer_ids[0]))
            .one(&ctx.db).await.unwrap().unwrap();
        let market_quote = price_quotes::Entity::find()
            .filter(price_quotes::Column::BuyerId.eq(market_id))
            .one(&ctx.db).await.unwrap().unwrap();
        assert_eq!(own_quote.price_per_bag, 1000.0);
        assert_eq!(market_quote.price_per_bag, 900.0);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_quote_history_and_market_stats_endpoint() {
    request::<App, _, _>(|req, ctx| async move {
        let (_user, token) = create_and_login_user(&req, &ctx, "market_user@test.com").await;

        // 1. Cadastra comprador de referência para cotação
        let res_buyer = req
            .post("/api/buyers")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "name": "Mercado Físico Teste",
                "buyer_type": "Cooperativa"
            }))
            .await;
        assert_eq!(res_buyer.status_code(), 201);
        let buyer_json: serde_json::Value = serde_json::from_str(&res_buyer.text()).unwrap();
        let buyer_id = buyer_json["id"].as_i64().unwrap();

        // 2. Insere cotações históricas de Conilon e Arábica
        let today = chrono::Local::now().date_naive();
        let yesterday = today - chrono::Duration::days(1);
        let three_days_ago = today - chrono::Duration::days(3);

        let res_q1 = req
            .post("/api/price-quotes")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "coffee_type": "Conilon Tipo 7/8 (Espírito Santo)",
                "price_per_bag": 1200.0,
                "date": three_days_ago.to_string(),
                "source": "CCCV",
                "buyer_id": buyer_id
            }))
            .await;
        assert_eq!(res_q1.status_code(), 201);

        let res_q2 = req
            .post("/api/price-quotes")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "coffee_type": "Conilon Tipo 7/8 (Espírito Santo)",
                "price_per_bag": 1250.0,
                "date": today.to_string(),
                "source": "CCCV",
                "buyer_id": buyer_id
            }))
            .await;
        assert_eq!(res_q2.status_code(), 201);

        let res_q3 = req
            .post("/api/price-quotes")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "coffee_type": "Arábica Tipo 6 (Caparaó / Regional)",
                "price_per_bag": 1500.0,
                "date": yesterday.to_string(),
                "source": "Caparaó",
                "buyer_id": buyer_id
            }))
            .await;
        assert_eq!(res_q3.status_code(), 201);

        // A curva é de mercado: cotações manuais do comprador não entram nela.
        for (date, coffee_type, price_per_bag) in [
            (three_days_ago, "Conilon Tipo 7/8 (Espírito Santo)", 900.0),
            (today, "Conilon Tipo 7/8 (Espírito Santo)", 950.0),
            (yesterday, "Arábica Bebida Dura (Espírito Santo)", 1400.0),
            (today, "Arábica Bebida Dura (Espírito Santo)", 1465.0),
        ] {
            Worker::save_quote(&ctx, FetchedQuote {
                coffee_type: coffee_type.to_string(),
                price_per_bag,
                date,
                source: "Mercado de teste".to_string(),
            }).await.unwrap();
        }

        // 3. Consulta endpoint de histórico com days=30
        let res_history = req
            .get("/api/price-quotes/history?days=30")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .await;
        assert_eq!(res_history.status_code(), 200);
        let history_json: serde_json::Value = serde_json::from_str(&res_history.text()).unwrap();

        assert_eq!(history_json["period_days"].as_u64().unwrap(), 30);
        let history_points = history_json["history"].as_array().unwrap();
        assert!(
            !history_points.is_empty(),
            "Histórico de cotações não deve estar vazio"
        );

        // Valida estatísticas de mercado do Conilon
        let conilon_stats = &history_json["conilon_stats"];
        assert!(conilon_stats.is_object());
        assert_eq!(conilon_stats["min_price"].as_f64().unwrap(), 900.0);
        assert_eq!(conilon_stats["max_price"].as_f64().unwrap(), 950.0);
        assert_eq!(conilon_stats["avg_price"].as_f64().unwrap(), 925.0);
        assert_eq!(history_points.len(), 3);
        assert_eq!(history_points[1]["arabica_price"].as_f64(), Some(1400.0));
        assert_eq!(history_points[2]["arabica_price"].as_f64(), Some(1465.0));
        assert!(conilon_stats["variation_pct"].as_f64().unwrap() > 5.0);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn test_agronomy_and_weather_endpoints() {
    request::<App, _, _>(|req, ctx| async move {
        let (_user, token) = create_and_login_user(&req, &ctx, "agronomy_test@test.com").await;

        // 1. Teste de Calagem: Saturação atual 35%, CTC 8.0, Meta 60%, PRNT 85%
        // NC = ((60 - 35) * 8.0) / 85 = 200 / 85 = 2.35 t/ha
        let res_calagem = req
            .post("/api/agronomy/calagem")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "v1_percent": 35.0,
                "ctc_t": 8.0,
                "target_v2_percent": 60.0,
                "prnt_percent": 85.0,
                "area_ha": 3.0
            }))
            .await;

        assert_eq!(res_calagem.status_code(), 200);
        let calagem_json: serde_json::Value = serde_json::from_str(&res_calagem.text()).unwrap();
        assert_eq!(calagem_json["nc_tons_per_ha"].as_f64().unwrap(), 2.35);
        assert_eq!(calagem_json["bags_50kg_per_ha"].as_u64().unwrap(), 47);
        assert_eq!(calagem_json["total_tons_area"].as_f64().unwrap(), 7.05);

        // 2. Teste de Adubação N-P-K para Conilon (60 sacas/ha)
        let res_adubacao = req
            .post("/api/agronomy/adubacao")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .json(&json!({
                "coffee_type": "Conilon",
                "expected_bags_ha": 60.0,
                "p_soil_mg_dm3": 15.0,
                "k_soil_mg_dm3": 85.0
            }))
            .await;

        assert_eq!(res_adubacao.status_code(), 200);
        let adubacao_json: serde_json::Value = serde_json::from_str(&res_adubacao.text()).unwrap();
        assert_eq!(
            adubacao_json["coffee_type"].as_str().unwrap(),
            "Café Conilon"
        );
        assert_eq!(adubacao_json["total_n_kg_ha"].as_f64().unwrap(), 300.0);
        let splits = adubacao_json["splits"].as_array().unwrap();
        assert_eq!(splits.len(), 4);

        // 3. Teste da Previsão Meteorológica Hiperlocal (Open-Meteo com fallback)
        let res_weather = req
            .get("/api/weather/forecast")
            .add_header(
                prepare_data::auth_header(&token).0,
                prepare_data::auth_header(&token).1,
            )
            .await;

        assert_eq!(res_weather.status_code(), 200);
        let weather_json: serde_json::Value = serde_json::from_str(&res_weather.text()).unwrap();
        assert!(weather_json["location_name"].is_string());
        let daily = weather_json["daily_forecast"].as_array().unwrap();
        if weather_json["spray_window_level"] == "unknown" {
            assert!(weather_json["current_temperature"].is_null());
            assert!(daily.is_empty());
        } else {
            assert!(weather_json["current_temperature"].is_number());
            assert!(!daily.is_empty(), "Previsão diária deve conter registros");
            assert!(daily[0]["spray_condition"].is_string());
            assert!(daily[0]["spray_level"].is_string());
        }
    })
    .await;
}
