use crate::models::users::Session;
use crate::models::_entities::{farms, harvests, plots, users};
use crate::dtos::{common::Page, harvests::HarvestDto};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, ModelTrait, QueryFilter, QueryOrder, Set};
use serde::{Deserialize, Serialize};
async fn get_user_id(ctx: &AppContext, auth: &Session) -> Result<i64> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    Ok(user.id)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Params {
    pub plot_id: i64,
    pub year: String,
    pub start_date: Option<chrono::NaiveDate>,
    pub end_date: Option<chrono::NaiveDate>,
    pub bags_harvested: Option<i64>,
    pub harvest_type: Option<String>,
    pub notes: Option<String>,
}

pub async fn list_view(
    ViewEngine(v): ViewEngine<TeraView>,
    auth: Session,
    State(ctx): State<AppContext>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    // Buscar fazendas do usuario
    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
    let farm_ids: Vec<i64> = user_farms.iter().map(|f| f.id).collect();

    // Buscar talhões
    let user_plots = plots::Entity::find()
        .filter(plots::Column::FarmId.is_in(farm_ids))
        .all(&ctx.db)
        .await?;
    let plot_ids: Vec<i64> = user_plots.iter().map(|p| p.id).collect();

    // Buscar colheitas atreladas aos talhões deste usuário
    let user_harvests = harvests::Entity::find()
        .filter(harvests::Column::PlotId.is_in(plot_ids))
        .all(&ctx.db)
        .await?;

    let context = serde_json::json!({
        "harvests": user_harvests
    });
    format::render().view(&v, "harvests/index.html", context)
}

#[debug_handler]
async fn list_api(
    auth: Session,
    State(ctx): State<AppContext>,
    Query(mut pagination): Query<query::PaginationQuery>,
) -> Result<Json<Page<HarvestDto>>> {
    pagination.page_size = pagination.page_size.clamp(1, 100);
    pagination.page = pagination.page.max(1);
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    let plot_ids = user.get_plot_ids(&ctx.db).await?;
    let result = query::paginate(
        &ctx.db,
        harvests::Entity::find()
            .filter(harvests::Column::PlotId.is_in(plot_ids))
            .order_by_desc(harvests::Column::Id),
        None,
        &pagination,
    )
    .await?;
    Ok(Json(Page::from_query(result)))
}

pub async fn new_harvest_view(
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

    let context = serde_json::json!({
        "plots": user_plots
    });
    format::render().view(&v, "harvests/new.html", context)
}

pub async fn create(
    auth: Session,
    State(ctx): State<AppContext>,
    Json(params): Json<Params>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    // SEGURANÇA (IDOR): A Colheita só pode ser registrada em um talhão (plot) que pertence a uma fazenda (farm) do usuário
    let plot = plots::Entity::find_by_id(params.plot_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;

    let farm = farms::Entity::find_by_id(plot.farm_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;

    if farm.user_id != user_id {
        return Err(Error::Unauthorized(
            "Acesso negado à propriedade do talhão informado".to_string(),
        ));
    }

    // Business Logic Validation
    if let Some(bags) = params.bags_harvested {
        if bags < 0 {
            return Err(Error::BadRequest(
                "O total de sacas não pode ser negativo".to_string(),
            ));
        }
    }

    let mut item = harvests::ActiveModel {
        ..Default::default()
    };
    item.plot_id = Set(params.plot_id);
    item.year = Set(params.year);
    item.start_date = Set(params.start_date);
    item.end_date = Set(params.end_date);
    item.bags_harvested = Set(params.bags_harvested);
    item.harvest_type = Set(params.harvest_type);
    item.notes = Set(params.notes);

    let harvest = item.insert(&ctx.db).await?;

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "HX-Redirect",
        axum::http::HeaderValue::from_static("/harvests"),
    );
    Ok((headers, format::json(harvest)).into_response())
}

pub async fn remove(
    auth: Session,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let harvest = harvests::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    // IDOR: verifica cadeia colheita → talhão → fazenda → usuário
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
    harvest.delete(&ctx.db).await?;
    format::json(serde_json::json!({ "ok": true }))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("harvests")
        .add("/", get(list_view))
        .add("/new", get(new_harvest_view))
        .add("/api/harvests", post(create))
        .add("/api/harvests/{id}", delete(remove))
}

pub fn api_routes() -> Routes {
    Routes::new().add("/api/harvests", get(list_api))
}
