use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::{Deserialize, Serialize};

use crate::models::_entities::{
    costs, farms, harvests, plots,
    price_quotes::{self, Entity as PqEntity},
    users,
};

#[derive(Serialize, Deserialize, Debug)]
pub struct DashboardData {
    pub farms: Vec<String>,
    pub avg_cost: String,
    pub current_price: String,
    pub total_production: String,
    pub chart_labels: String,
    pub chart_data: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct DashboardMetricsDto {
    pub avg_cost_per_bag: f32,
    pub total_production_bags: i64,
    pub current_price_conilon: f32,
    pub current_price_arabica: f32,
    pub latest_quote_date: String,
    pub chart_years: Vec<String>,
    pub chart_bags: Vec<i64>,
}

async fn get_user_id(ctx: &AppContext, auth: &auth::JWT) -> Result<i64> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    Ok(user.id)
}

pub async fn home(
    ViewEngine(v): ViewEngine<TeraView>,
    State(_ctx): State<AppContext>,
) -> Result<Response> {
    let data = DashboardData {
        farms: vec![],
        avg_cost: "--".to_string(),
        current_price: "--".to_string(),
        total_production: "--".to_string(),
        chart_labels: "['2022', '2023', '2024']".to_string(),
        chart_data: "[0, 0, 0]".to_string(),
    };
    format::render().view(&v, "home/index.html", data)
}

/// GET /api/dashboard/metrics
pub async fn metrics(auth: auth::JWT, State(ctx): State<AppContext>) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
    let farm_ids: Vec<i64> = user_farms.iter().map(|f| f.id).collect();

    let user_plots = plots::Entity::find()
        .filter(plots::Column::FarmId.is_in(farm_ids.clone()))
        .all(&ctx.db)
        .await?;
    let plot_ids: Vec<i64> = user_plots.iter().map(|p| p.id).collect();

    // Colheitas do produtor
    let user_harvests = harvests::Entity::find()
        .filter(harvests::Column::PlotId.is_in(plot_ids.clone()))
        .all(&ctx.db)
        .await?;

    let total_production_bags: i64 = user_harvests
        .iter()
        .map(|h| h.bags_harvested.unwrap_or(0))
        .sum();

    // Custos do produtor
    let user_costs = costs::Entity::find()
        .filter(costs::Column::FarmId.is_in(farm_ids.clone()))
        .all(&ctx.db)
        .await?;
    let total_cost_amount: f32 = user_costs.iter().map(|c| c.amount).sum();

    let avg_cost_per_bag = if total_production_bags > 0 {
        total_cost_amount / (total_production_bags as f32)
    } else {
        0.0
    };

    // Agrupamento de colheitas por ano/safra para o gráfico
    let mut harvest_by_year: std::collections::BTreeMap<String, i64> =
        std::collections::BTreeMap::new();
    for h in &user_harvests {
        let bags = h.bags_harvested.unwrap_or(0);
        let entry = harvest_by_year.entry(h.year.clone()).or_insert(0);
        *entry += bags;
    }

    let (chart_years, chart_bags): (Vec<String>, Vec<i64>) = if harvest_by_year.is_empty() {
        (
            vec!["2024".into(), "2025".into(), "2026".into()],
            vec![0, 0, 0],
        )
    } else {
        (
            harvest_by_year.keys().cloned().collect(),
            harvest_by_year.values().cloned().collect(),
        )
    };

    // Últimas cotações
    let conilon_quote = PqEntity::find()
        .filter(price_quotes::Column::CoffeeType.contains("Conilon"))
        .order_by_desc(price_quotes::Column::Date)
        .one(&ctx.db)
        .await?;

    let arabica_quote = PqEntity::find()
        .filter(price_quotes::Column::CoffeeType.contains("Arábica"))
        .order_by_desc(price_quotes::Column::Date)
        .one(&ctx.db)
        .await?;

    let current_price_conilon = conilon_quote
        .as_ref()
        .map(|q| q.price_per_bag)
        .unwrap_or(0.0);
    let current_price_arabica = arabica_quote
        .as_ref()
        .map(|q| q.price_per_bag)
        .unwrap_or(0.0);
    let latest_quote_date = conilon_quote
        .map(|q| q.date.to_string())
        .or_else(|| arabica_quote.map(|q| q.date.to_string()))
        .unwrap_or_else(|| "-".to_string());

    let dto = DashboardMetricsDto {
        avg_cost_per_bag,
        total_production_bags,
        current_price_conilon,
        current_price_arabica,
        latest_quote_date,
        chart_years,
        chart_bags,
    };

    format::json(dto)
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/")
        .add("/", get(home))
        .add("/api/dashboard/metrics", get(metrics))
}
