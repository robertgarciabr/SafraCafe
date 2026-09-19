use loco_rs::prelude::*;
use serde::{Deserialize, Serialize};
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};
use crate::models::_entities::{plots, farms, users};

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

async fn get_user_id(ctx: &AppContext, auth: &auth::JWT) -> Result<i64> {
    let user = users::Entity::find()
        .filter(users::Column::Pid.eq(auth.claims.pid.clone()))
        .one(&ctx.db)
        .await?
        .ok_or(Error::Unauthorized("User not found".to_string()))?;
    Ok(user.id)
}

pub async fn list(auth: auth::JWT, State(ctx): State<AppContext>) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    
    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
        
    let farm_ids: Vec<i64> = user_farms.iter().map(|f| f.id).collect();
    
    let items = plots::Entity::find()
        .filter(plots::Column::FarmId.is_in(farm_ids))
        .all(&ctx.db)
        .await?;
        
    format::json(items)
}

pub async fn create(auth: auth::JWT, State(ctx): State<AppContext>, Json(params): Json<Params>) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    
    // SEGURANÇA (IDOR): O Talhão (plot) só pode ser criado em uma fazenda (farm) do usuário logado
    let farm = farms::Entity::find_by_id(params.farm_id).one(&ctx.db).await?
        .ok_or(Error::NotFound)?;
        
    if farm.user_id != user_id {
        return Err(Error::Unauthorized("Você não tem permissão para cadastrar talhões nesta fazenda".to_string()));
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
    format::json(plot)
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("plots")
        .add("/api/plots", get(list))
        .add("/api/plots", post(create))
}
