use crate::models::users::Session;
use crate::models::_entities::{farms, plots, users};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, ModelTrait, QueryFilter, Set};
use serde::{Deserialize, Serialize};
async fn get_user_id(ctx: &AppContext, auth: &Session) -> Result<i64> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    Ok(user.id)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Params {
    pub name: String,
    pub area: f32,
    pub variety: String,
    pub planted_year: Option<i64>,
    pub spacing: Option<String>,
    pub plants_density: Option<i64>,
    pub farm_id: i64,
}

pub async fn list_view(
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

    // Busca talhões junto com o nome da fazenda (se usasse find_also_related seria melhor, mas pra MVP listamos cru)
    let user_plots = plots::Entity::find()
        .filter(plots::Column::FarmId.is_in(farm_ids))
        .all(&ctx.db)
        .await?;

    let context = serde_json::json!({
        "plots": user_plots
    });
    format::render().view(&v, "plots/index.html", context)
}

pub async fn new_plot_view(
    ViewEngine(v): ViewEngine<TeraView>,
    auth: Session,
    State(ctx): State<AppContext>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;

    let context = serde_json::json!({
        "farms": user_farms
    });
    format::render().view(&v, "plots/new.html", context)
}

pub async fn create(
    auth: Session,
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
            "Você não tem permissão para cadastrar talhões nesta fazenda".to_string(),
        ));
    }

    if params.area <= 0.0 {
        return Err(Error::BadRequest(
            "A área deve ser maior que zero".to_string(),
        ));
    }

    let mut item = plots::ActiveModel {
        ..Default::default()
    };
    item.name = Set(params.name);
    item.area = Set(params.area);
    item.variety = Set(params.variety);
    item.planted_year = Set(params.planted_year);
    item.spacing = Set(params.spacing);
    item.plants_density = Set(params.plants_density);
    item.farm_id = Set(params.farm_id);

    let plot = item.insert(&ctx.db).await?;
    // Formulario HTML via HTMX geralmente exige redirecionamento ou fragmento:
    // Retornamos 200 pro script HTMX interceptar (HX-Redirect na response)
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "HX-Redirect",
        axum::http::HeaderValue::from_static("/plots"),
    );
    Ok((headers, format::json(plot)).into_response())
}

pub async fn remove(
    auth: Session,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let plot = plots::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    // IDOR: verifica se o talhão pertence a uma fazenda do usuário
    let farm = farms::Entity::find_by_id(plot.farm_id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    if farm.user_id != user_id {
        return Err(Error::Unauthorized(
            "Acesso negado ao talhão informado".to_string(),
        ));
    }
    plot.delete(&ctx.db).await?;
    format::json(serde_json::json!({ "ok": true }))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("plots")
        .add("/", get(list_view))
        .add("/new", get(new_plot_view))
        .add("/api/plots", post(create))
        .add("/api/plots/{id}", delete(remove))
}
