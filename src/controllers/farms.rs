use loco_rs::prelude::*;
use loco_rs::controller::views::engine::TeraView;
use serde::{Deserialize, Serialize};
use crate::models::_entities::farms;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Params {
    pub name: String,
    pub municipality: String,
    pub total_area: f32,
    pub lat: Option<f32>,
    pub lng: Option<f32>,
}

pub async fn list(ViewEngine(v): ViewEngine<TeraView>, auth: auth::JWT, State(ctx): State<AppContext>) -> Result<Response> {
    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(auth.claims.pid.parse::<i64>().unwrap_or(1)))
        .all(&ctx.db)
        .await?;

    let context = serde_json::json!({
        "farms": user_farms
    });
    format::render().view(&v, "farms/index.html", context)
}

pub async fn new_farm_view(ViewEngine(v): ViewEngine<TeraView>, auth: auth::JWT, State(ctx): State<AppContext>) -> Result<Response> {
    format::render().view(&v, "farms/new.html", serde_json::json!({}))
}

pub async fn create(auth: auth::JWT, State(ctx): State<AppContext>, Json(params): Json<Params>) -> Result<Response> {
    let mut item = farms::ActiveModel {
        ..Default::default()
    };
    item.name = Set(params.name);
    item.municipality = Set(params.municipality);
    item.total_area = Set(params.total_area);
    item.lat = Set(params.lat);
    item.lng = Set(params.lng);
    
    use crate::models::_entities::users;
    let user = users::Entity::find()
        .filter(users::Column::Pid.eq(auth.claims.pid.clone()))
        .one(&ctx.db)
        .await?
        .ok_or(Error::Unauthorized("User not found".to_string()))?;
        
    item.user_id = Set(user.id);
    
    let farm = item.insert(&ctx.db).await?;
    format::json(farm)
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("farms")
        .add("/", get(list))
        .add("/new", get(new_farm_view))
        .add("/api/farms", post(create))
}
