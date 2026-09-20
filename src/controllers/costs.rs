use crate::models::_entities::{costs, farms, harvests, plots, users};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, ModelTrait, QueryFilter, QueryOrder, Set};
use serde::{Deserialize, Serialize};
async fn get_user_id(ctx: &AppContext, auth: &auth::JWT) -> Result<i64> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    Ok(user.id)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Params {
    pub category: String,
    pub amount: f32,
    pub date: chrono::NaiveDate,
    pub description: Option<String>,
    pub farm_id: i64,
    pub plot_id: Option<i64>,
    pub crop_stage: Option<String>,
    pub crop_year: Option<String>,
    pub cost_type: Option<String>,
}

pub async fn list_view(
    ViewEngine(v): ViewEngine<TeraView>,
    auth: auth::JWT,
    State(ctx): State<AppContext>,
) -> Result<Response> {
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

    let user_costs = costs::Entity::find()
        .filter(costs::Column::FarmId.is_in(farm_ids))
        .all(&ctx.db)
        .await?;

    let total_cost: f32 = user_costs.iter().map(|c| c.amount).sum();

    // Agrupamento de custos por etapa do ciclo
    let mut stage_breakdown: std::collections::BTreeMap<String, f32> = std::collections::BTreeMap::new();
    for c in &user_costs {
        let entry = stage_breakdown.entry(c.crop_stage.clone()).or_insert(0.0);
        *entry += c.amount;
    }

    // Agrupamento de custos por safra
    let mut year_breakdown: std::collections::BTreeMap<String, f32> = std::collections::BTreeMap::new();
    for c in &user_costs {
        let entry = year_breakdown.entry(c.crop_year.clone()).or_insert(0.0);
        *entry += c.amount;
    }

    // Colheita acumulada do produtor
    let user_harvests = harvests::Entity::find()
        .filter(harvests::Column::PlotId.is_in(plot_ids))
        .all(&ctx.db)
        .await?;
    let total_bags: i64 = user_harvests.iter().map(|h| h.bags_harvested.unwrap_or(0)).sum();

    // Ponto de equilíbrio (Break-even: Custo Médio por Saca)
    let break_even_per_bag = if total_bags > 0 {
        total_cost / (total_bags as f32)
    } else {
        0.0
    };

    // Cotações locais para cálculo de margem
    let conilon_quote = crate::models::_entities::price_quotes::Entity::find()
        .filter(crate::models::_entities::price_quotes::Column::CoffeeType.contains("Conilon"))
        .order_by_desc(crate::models::_entities::price_quotes::Column::Date)
        .one(&ctx.db)
        .await?;
    let conilon_price = conilon_quote.map(|q| q.price_per_bag).unwrap_or(0.0);

    let context = serde_json::json!({
        "costs": user_costs,
        "total_cost": total_cost,
        "total_bags": total_bags,
        "break_even_per_bag": break_even_per_bag,
        "conilon_price": conilon_price,
        "stage_breakdown": stage_breakdown,
        "year_breakdown": year_breakdown,
    });
    format::render().view(&v, "costs/index.html", context)
}

pub async fn new_cost_view(
    ViewEngine(v): ViewEngine<TeraView>,
    auth: auth::JWT,
    State(ctx): State<AppContext>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
    let farm_ids: Vec<i64> = user_farms.iter().map(|f| f.id).collect();

    let user_plots = plots::Entity::find()
        .filter(plots::Column::FarmId.is_in(farm_ids))
        .all(&ctx.db)
        .await?;

    let context = serde_json::json!({
        "farms": user_farms,
        "plots": user_plots
    });
    format::render().view(&v, "costs/new.html", context)
}

pub async fn create(
    auth: auth::JWT,
    State(ctx): State<AppContext>,
    Json(params): Json<Params>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let farm = farms::Entity::find_by_id(params.farm_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    if farm.user_id != user_id {
        return Err(Error::Unauthorized(
            "Acesso negado à propriedade informada".to_string(),
        ));
    }
    if params.amount <= 0.0 {
        return Err(Error::BadRequest(
            "O valor do custo deve ser maior que zero".to_string(),
        ));
    }
    // Se plot_id foi fornecido, valida ownership via fazenda
    if let Some(plot_id) = params.plot_id {
        let plot = plots::Entity::find_by_id(plot_id)
            .one(&ctx.db)
            .await?
            .ok_or(Error::NotFound)?;
        if plot.farm_id != params.farm_id {
            return Err(Error::BadRequest(
                "O talhão não pertence à fazenda informada".to_string(),
            ));
        }
    }

    let crop_stage = params.crop_stage.unwrap_or_else(|| "Manejo".to_string());
    let crop_year = params.crop_year.unwrap_or_else(|| "2024".to_string());
    let cost_type = params.cost_type.unwrap_or_else(|| "Insumos".to_string());

    let mut item = costs::ActiveModel {
        ..Default::default()
    };
    item.category = Set(params.category);
    item.amount = Set(params.amount);
    item.date = Set(params.date);
    item.description = Set(params.description);
    item.farm_id = Set(params.farm_id);
    item.plot_id = Set(params.plot_id);
    item.crop_stage = Set(crop_stage);
    item.crop_year = Set(crop_year);
    item.cost_type = Set(cost_type);

    let cost = item.insert(&ctx.db).await?;

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "HX-Redirect",
        axum::http::HeaderValue::from_static("/costs"),
    );
    Ok((headers, format::json(cost)).into_response())
}

pub async fn remove(
    auth: auth::JWT,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let cost = costs::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    // IDOR: verifica ownership via farm_id
    let farm = farms::Entity::find_by_id(cost.farm_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    if farm.user_id != user_id {
        return Err(Error::Unauthorized(
            "Acesso negado ao custo informado".to_string(),
        ));
    }
    cost.delete(&ctx.db).await?;
    format::json(serde_json::json!({ "ok": true }))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("costs")
        .add("/", get(list_view))
        .add("/new", get(new_cost_view))
        .add("/api/costs", post(create))
        .add("/api/costs/{id}", delete(remove))
}
