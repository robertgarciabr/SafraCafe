use crate::models::users::Session;
use crate::models::_entities::{farms, users};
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
    pub municipality: String,
    pub total_area: f32,
}

pub async fn list_view(
    ViewEngine(v): ViewEngine<TeraView>,
    auth: Session,
    State(ctx): State<AppContext>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let items = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;

    let context = serde_json::json!({
        "farms": items
    });
    format::render().view(&v, "farms/index.html", context)
}

pub async fn new_farm_view(
    ViewEngine(v): ViewEngine<TeraView>,
    _auth: Session,
    State(_ctx): State<AppContext>,
) -> Result<Response> {
    let context = serde_json::json!({});
    format::render().view(&v, "farms/new.html", context)
}

pub async fn create(
    auth: Session,
    State(ctx): State<AppContext>,
    Json(params): Json<Params>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    if params.name.trim().is_empty() {
        return Err(Error::BadRequest(
            "O nome da propriedade não pode ser vazio".to_string(),
        ));
    }

    if params.total_area <= 0.0 {
        return Err(Error::BadRequest(
            "A área total deve ser maior que zero".to_string(),
        ));
    }

    let mut item = farms::ActiveModel {
        ..Default::default()
    };
    item.name = Set(params.name);
    item.municipality = Set(params.municipality);
    item.total_area = Set(params.total_area);
    item.user_id = Set(user_id);

    let farm = item.insert(&ctx.db).await?;

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        "HX-Redirect",
        axum::http::HeaderValue::from_static("/farms"),
    );
    Ok((headers, format::json(farm)).into_response())
}

pub async fn remove(
    auth: Session,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let farm = farms::Entity::find_by_id(id)
        .one(&ctx.db)
        .await?
        .ok_or(Error::NotFound)?;
    if farm.user_id != user_id {
        return Err(Error::Unauthorized(
            "Acesso negado à propriedade informada".to_string(),
        ));
    }
    farm.delete(&ctx.db).await?;
    format::json(serde_json::json!({ "ok": true }))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("farms")
        .add("/", get(list_view))
        .add("/new", get(new_farm_view))
        .add("/api/farms", post(create))
        .add("/api/farms/{id}", delete(remove))
}
