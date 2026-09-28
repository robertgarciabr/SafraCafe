use crate::models::users::Session;
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, ModelTrait, QueryFilter, Set};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::_entities::{batch_traces, farms, harvests, plots, users};

async fn get_user_id(ctx: &AppContext, auth: &Session) -> Result<i64> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    Ok(user.id)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreateBatchTraceParams {
    pub harvest_id: i64,
    pub batch_name: String,
    pub altitude: Option<i32>,
    pub process_type: Option<String>,
    pub sca_score: Option<f32>,
    pub sensory_notes: Option<String>,
}

// ── View Pública de Rastreabilidade (Sem JWT) ────────────────────────────────

/// Rota pública acessível pelo consumidor ao escanear o QR Code da saca
pub async fn public_trace_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    Path(code): Path<String>,
) -> Result<Response> {
    let trace = batch_traces::Entity::find()
        .filter(batch_traces::Column::PublicCode.eq(&code))
        .filter(batch_traces::Column::IsPublic.eq(true))
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;

    let harvest = harvests::Entity::find_by_id(trace.harvest_id)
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

    let producer = users::Entity::find_by_id(farm.user_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;

    let context = serde_json::json!({
        "trace": trace,
        "harvest": harvest,
        "plot": plot,
        "farm": farm,
        "producer_name": producer.name,
    });

    format::render().view(&v, "trace/public.html", context)
}

// ── Painel de Rastreabilidade do Produtor (Requer Auth) ──────────────────────

pub async fn list_traces_view(
    ViewEngine(v): ViewEngine<TeraView>,
    auth: Session,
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
    let plot_ids: Vec<i64> = user_plots.iter().map(|p| p.id).collect();

    let user_harvests = harvests::Entity::find()
        .filter(harvests::Column::PlotId.is_in(plot_ids))
        .all(&ctx.db)
        .await?;
    let harvest_ids: Vec<i64> = user_harvests.iter().map(|h| h.id).collect();

    let traces = batch_traces::Entity::find()
        .filter(batch_traces::Column::HarvestId.is_in(harvest_ids))
        .all(&ctx.db)
        .await?;

    let context = serde_json::json!({
        "traces": traces,
        "harvests": user_harvests,
    });

    format::render().view(&v, "trace/index.html", context)
}

pub async fn create_trace(
    auth: Session,
    State(ctx): State<AppContext>,
    Json(params): Json<CreateBatchTraceParams>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    // Validação IDOR: O lote só pode ser emitido para colheitas do produtor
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
            "Acesso negado à colheita informada".to_string(),
        ));
    }

    if params.batch_name.trim().is_empty() {
        return Err(Error::BadRequest(
            "O nome do lote é obrigatório".to_string(),
        ));
    }

    let public_code = format!(
        "ES-{}",
        Uuid::new_v4().to_string().replace('-', "")[..8].to_uppercase()
    );

    let mut item = batch_traces::ActiveModel {
        ..Default::default()
    };
    item.harvest_id = Set(params.harvest_id);
    item.public_code = Set(public_code);
    item.batch_name = Set(params.batch_name.trim().to_string());
    item.altitude = Set(params.altitude);
    item.process_type = Set(params.process_type.unwrap_or_else(|| "Natural".to_string()));
    item.sca_score = Set(params.sca_score);
    item.sensory_notes = Set(params.sensory_notes);
    item.is_public = Set(true);

    let created = item.insert(&ctx.db).await?;
    format::json(created)
}

pub async fn remove_trace(
    auth: Session,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    let trace = batch_traces::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    let harvest = harvests::Entity::find_by_id(trace.harvest_id)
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
            "Acesso negado ao lote informado".to_string(),
        ));
    }

    trace.delete(&ctx.db).await?;
    format::json(serde_json::json!({ "ok": true }))
}

pub fn routes() -> Routes {
    Routes::new()
        // Rota pública para leitura de QR Code do lote
        .add("/trace/{code}", get(public_trace_view))
        // Painel privado do cafeicultor
        .add("/traces", get(list_traces_view))
        .add("/api/traces", post(create_trace))
        .add("/api/traces/{id}", delete(remove_trace))
}
