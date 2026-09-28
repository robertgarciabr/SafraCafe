use crate::models::users::Session;
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, ModelTrait, QueryFilter, QueryOrder, Set,
};
use serde::{Deserialize, Serialize};

use crate::models::_entities::{farms, harvest_pickings, harvesters, harvests, plots, users};

async fn get_user_id(ctx: &AppContext, auth: &Session) -> Result<i64> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    Ok(user.id)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreateHarvesterParams {
    pub name: String,
    pub document: Option<String>,
    pub daily_rate: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreatePickingParams {
    pub harvester_id: i64,
    pub harvest_id: i64,
    pub date: chrono::NaiveDate,
    pub volume_units: f32,
    pub unit_price: f32,
    pub advances: Option<f32>,
}

// ── Views HTML ───────────────────────────────────────────────────────────────

pub async fn index_view(
    ViewEngine(v): ViewEngine<TeraView>,
    auth: Session,
    State(ctx): State<AppContext>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    let worker_list = harvesters::Entity::find()
        .filter(harvesters::Column::UserId.eq(user_id))
        .order_by_asc(harvesters::Column::Name)
        .all(&ctx.db)
        .await?;
    let worker_ids: Vec<i64> = worker_list.iter().map(|w| w.id).collect();

    let pickings = harvest_pickings::Entity::find()
        .filter(harvest_pickings::Column::HarvesterId.is_in(worker_ids))
        .order_by_desc(harvest_pickings::Column::Date)
        .all(&ctx.db)
        .await?;

    // Colheitas ativas do produtor para alimentar o formulário
    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
    let farm_ids: Vec<i64> = user_farms.iter().map(|f| f.id).collect();

    let user_plots = plots::Entity::find()
        .filter(plots::Column::FarmId.is_in(farm_ids))
        .all(&ctx.db)
        .await?;
    let plot_ids: Vec<i64> = user_plots.iter().map(|p| p.id).collect();

    let user_harvests = harvests::Entity::find()
        .filter(harvests::Column::PlotId.is_in(plot_ids))
        .all(&ctx.db)
        .await?;

    let total_volume: f32 = pickings.iter().map(|p| p.volume_units).sum();
    let total_due: f32 = pickings.iter().map(|p| p.total_due).sum();

    let context = serde_json::json!({
        "harvesters": worker_list,
        "pickings": pickings,
        "harvests": user_harvests,
        "total_volume": total_volume,
        "total_due": total_due,
    });

    format::render().view(&v, "pickings/index.html", context)
}

// ── API REST: Apanhadores ────────────────────────────────────────────────────

pub async fn list_harvesters(auth: Session, State(ctx): State<AppContext>) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let items = harvesters::Entity::find()
        .filter(harvesters::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
    format::json(items)
}

pub async fn create_harvester(
    auth: Session,
    State(ctx): State<AppContext>,
    Json(params): Json<CreateHarvesterParams>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    if params.name.trim().is_empty() {
        return Err(Error::BadRequest(
            "O nome do apanhador não pode ser vazio".to_string(),
        ));
    }

    let mut item = harvesters::ActiveModel {
        ..Default::default()
    };
    item.name = Set(params.name.trim().to_string());
    item.document = Set(params.document);
    item.daily_rate = Set(params.daily_rate);
    item.user_id = Set(user_id);
    item.active = Set(true);

    let created = item.insert(&ctx.db).await?;
    format::json(created)
}

pub async fn remove_harvester(
    auth: Session,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let worker = harvesters::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;

    if worker.user_id != user_id {
        return Err(Error::Unauthorized(
            "Acesso negado ao trabalhador informado".to_string(),
        ));
    }

    // Exclui apontamentos vinculados primeiro
    harvest_pickings::Entity::delete_many()
        .filter(harvest_pickings::Column::HarvesterId.eq(id))
        .exec(&ctx.db)
        .await?;

    worker.delete(&ctx.db).await?;
    format::json(serde_json::json!({ "ok": true }))
}

// ── API REST: Apontamentos Diários de Panha ──────────────────────────────────

pub async fn create_picking(
    auth: Session,
    State(ctx): State<AppContext>,
    Json(params): Json<CreatePickingParams>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    // 1. Validação IDOR do Apanhador
    let worker = harvesters::Entity::find_by_id(params.harvester_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    if worker.user_id != user_id {
        return Err(Error::Unauthorized(
            "Apanhador não pertence a este produtor".to_string(),
        ));
    }

    // 2. Validação IDOR da Colheita (Cadeia: harvest -> plot -> farm -> user)
    let harvest = harvests::Entity::find_by_id(params.harvest_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    let plot = plots::Entity::find_by_id(harvest.plot_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    let farm = farms::Entity::find_by_id(plot.farm_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    if farm.user_id != user_id {
        return Err(Error::Unauthorized(
            "Colheita não pertence a este produtor".to_string(),
        ));
    }

    // 3. Validação de Negócio
    if params.volume_units <= 0.0 {
        return Err(Error::BadRequest(
            "O volume de latas/medidas deve ser maior que zero".to_string(),
        ));
    }
    if params.unit_price <= 0.0 {
        return Err(Error::BadRequest(
            "O valor unitário por lata deve ser maior que zero".to_string(),
        ));
    }

    let advances = params.advances.unwrap_or(0.0);
    let gross_total = params.volume_units * params.unit_price;
    let total_due = (gross_total - advances).max(0.0);

    let mut item = harvest_pickings::ActiveModel {
        ..Default::default()
    };
    item.harvester_id = Set(params.harvester_id);
    item.harvest_id = Set(params.harvest_id);
    item.date = Set(params.date);
    item.volume_units = Set(params.volume_units);
    item.unit_price = Set(params.unit_price);
    item.advances = Set(advances);
    item.total_due = Set(total_due);
    item.paid = Set(false);

    let picking = item.insert(&ctx.db).await?;
    format::json(picking)
}

pub async fn remove_picking(
    auth: Session,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let picking = harvest_pickings::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;

    let worker = harvesters::Entity::find_by_id(picking.harvester_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    if worker.user_id != user_id {
        return Err(Error::Unauthorized(
            "Acesso negado ao apontamento informado".to_string(),
        ));
    }

    picking.delete(&ctx.db).await?;
    format::json(serde_json::json!({ "ok": true }))
}

pub fn routes() -> Routes {
    Routes::new()
        .add("/pickings", get(index_view))
        .add("/api/harvesters", get(list_harvesters))
        .add("/api/harvesters", post(create_harvester))
        .add("/api/harvesters/{id}", delete(remove_harvester))
        .add("/api/pickings", post(create_picking))
        .add("/api/pickings/{id}", delete(remove_picking))
}
