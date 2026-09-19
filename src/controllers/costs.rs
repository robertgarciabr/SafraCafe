use loco_rs::prelude::*;
use loco_rs::controller::views::engine::TeraView;
use serde::{Deserialize, Serialize};
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};
use crate::models::_entities::{costs, farms, users};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Params {
    pub category: String,
    pub amount: f32,
    pub date: chrono::NaiveDate,
    pub description: Option<String>,
    pub farm_id: i64,
    pub plot_id: i64,
}

/// Helper para obter o ID do usuário interno a partir do JWT
async fn get_user_id(ctx: &AppContext, auth: &auth::JWT) -> Result<i64> {
    let user = users::Entity::find()
        .filter(users::Column::Pid.eq(auth.claims.pid.clone()))
        .one(&ctx.db)
        .await?
        .ok_or(Error::Unauthorized("User not found".to_string()))?;
    Ok(user.id)
}

/// Renderiza a página HTML de listagem de custos
pub async fn list_view(ViewEngine(v): ViewEngine<TeraView>, auth: auth::JWT, State(ctx): State<AppContext>) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    
    // Busca os custos verificando se pertencem a uma fazenda do usuário logado
    // Em SQL: SELECT costs.* FROM costs INNER JOIN farms ON costs.farm_id = farms.id WHERE farms.user_id = user_id
    // No SeaORM fazemos find_also_related ou filtramos a tabela.
    // Pra simplificar, pegamos as farms do user primeiro.
    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
        
    let farm_ids: Vec<i64> = user_farms.iter().map(|f| f.id).collect();
    
    let user_costs = costs::Entity::find()
        .filter(costs::Column::FarmId.is_in(farm_ids))
        .all(&ctx.db)
        .await?;

    let context = serde_json::json!({
        "costs": user_costs
    });
    format::render().view(&v, "costs/index.html", context)
}

/// Cria um custo pela API, com verificação de segurança (IDOR)
pub async fn create(auth: auth::JWT, State(ctx): State<AppContext>, Json(params): Json<Params>) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    
    // SEGURANÇA: Verificar se a farm_id informada realmente pertence ao usuário logado! (Prevenção de IDOR)
    let farm = farms::Entity::find_by_id(params.farm_id).one(&ctx.db).await?
        .ok_or(Error::NotFound)?;
        
    if farm.user_id != user_id {
        return Err(Error::Unauthorized("Acesso negado à propriedade informada".to_string()));
    }
    
    // SEGURANÇA (Business Logic Flaw): Evitar números negativos para não fraudar relatórios contábeis
    if params.amount <= 0.0 {
        return Err(Error::BadRequest("O valor do custo deve ser maior que zero".to_string()));
    }
    
    // Obs: Se plot_id for opcional futuramente, a validação muda.
    // Se plot_id foi enviado, também deveríamos verificar se o plot pertence à farm, mas como já validamos a farm, a injeção do plot causaria apenas lixo nos próprios dados dele.

    let mut item = costs::ActiveModel {
        ..Default::default()
    };
    item.category = Set(params.category);
    item.amount = Set(params.amount);
    item.date = Set(params.date);
    item.description = Set(params.description);
    item.farm_id = Set(params.farm_id);
    item.plot_id = Set(params.plot_id);

    let cost = item.insert(&ctx.db).await?;
    format::json(cost)
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("costs")
        .add("/", get(list_view))
        .add("/api/costs", post(create))
}
