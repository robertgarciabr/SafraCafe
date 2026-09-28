use crate::models::users::Session;
use axum::http::StatusCode;
use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::models::_entities::{costs, farms, harvests, plots, users};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncRecord {
    pub r#type: String, // ex: "/costs/api/costs", "/harvests/api/harvests", "cost", "harvest"
    pub data: serde_json::Value,
    pub ts: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncBatchRequest {
    pub records: Vec<SyncRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncBatchResponse {
    pub total: usize,
    pub processed: usize,
    pub failed: usize,
    pub errors: Vec<String>,
}

async fn get_user_id(ctx: &AppContext, auth: &Session) -> Result<i64> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    Ok(user.id)
}

/// POST /api/sync
/// Endpoint para sincronização em lote de registros criados offline (PWA Offline-First)
#[debug_handler]
pub async fn sync_batch(
    auth: Session,
    State(ctx): State<AppContext>,
    Json(payload): Json<SyncBatchRequest>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    let mut processed = 0;
    let mut failed = 0;
    let mut errors = Vec::new();

    // Cache de IDs das fazendas do usuário para validação IDOR
    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
    let farm_ids: Vec<i64> = user_farms.iter().map(|f| f.id).collect();

    // Cache de talhões do usuário
    let user_plots = plots::Entity::find()
        .filter(plots::Column::FarmId.is_in(farm_ids.clone()))
        .all(&ctx.db)
        .await?;
    let plot_ids: Vec<i64> = user_plots.iter().map(|p| p.id).collect();
    let plot_farm_ids: HashMap<i64, i64> = user_plots.iter().map(|p| (p.id, p.farm_id)).collect();

    for record in payload.records {
        let endpoint = record.r#type.as_str();

        if endpoint == "/costs/api/costs" || endpoint == "cost" {
            // Processar lançamento de custo
            match process_cost_record(&ctx, &record.data, &farm_ids, &plot_farm_ids).await {
                Ok(_) => processed += 1,
                Err(e) => {
                    failed += 1;
                    errors.push(format!("Falha ao sincronizar custo: {e}"));
                }
            }
        } else if endpoint == "/harvests/api/harvests" || endpoint == "harvest" {
            // Processar lançamento de colheita
            match process_harvest_record(&ctx, &record.data, &plot_ids).await {
                Ok(_) => processed += 1,
                Err(e) => {
                    failed += 1;
                    errors.push(format!("Falha ao sincronizar colheita: {e}"));
                }
            }
        } else if endpoint == "/plots/api/plots" || endpoint == "plot" {
            // Processar lançamento de talhão
            match process_plot_record(&ctx, &record.data, &farm_ids).await {
                Ok(_) => processed += 1,
                Err(e) => {
                    failed += 1;
                    errors.push(format!("Falha ao sincronizar talhão: {e}"));
                }
            }
        } else if endpoint == "/farms/api/farms" || endpoint == "farm" {
            // Processar lançamento de fazenda
            match process_farm_record(&ctx, &record.data, user_id).await {
                Ok(_) => processed += 1,
                Err(e) => {
                    failed += 1;
                    errors.push(format!("Falha ao sincronizar fazenda: {e}"));
                }
            }
        } else {
            failed += 1;
            errors.push(format!(
                "Tipo de registro desconhecido para sincronização: {endpoint}"
            ));
        }
    }

    let response = SyncBatchResponse {
        total: processed + failed,
        processed,
        failed,
        errors,
    };

    Ok((StatusCode::OK, Json(response)).into_response())
}

async fn process_cost_record(
    ctx: &AppContext,
    data: &serde_json::Value,
    allowed_farm_ids: &[i64],
    plot_farm_ids: &HashMap<i64, i64>,
) -> std::result::Result<(), String> {
    let farm_id = data["farm_id"]
        .as_i64()
        .or_else(|| data["farm_id"].as_str().and_then(|s| s.parse::<i64>().ok()))
        .ok_or("farm_id ausente ou inválido")?;

    if !allowed_farm_ids.contains(&farm_id) {
        return Err("Acesso negado à fazenda informada no custo".to_string());
    }

    let plot_id = match data.get("plot_id") {
        None | Some(serde_json::Value::Null) => None,
        Some(value) => {
            let id = value
                .as_i64()
                .or_else(|| value.as_str().and_then(|s| s.parse::<i64>().ok()))
                .ok_or("plot_id inválido")?;
            if id <= 0 || plot_farm_ids.get(&id) != Some(&farm_id) {
                return Err("O talhão não pertence à fazenda informada".to_string());
            }
            Some(id)
        }
    };

    let amount = data["amount"]
        .as_f64()
        .or_else(|| data["amount"].as_str().and_then(|s| s.parse::<f64>().ok()))
        .ok_or("amount ausente ou inválido")? as f32;

    if !amount.is_finite() || amount <= 0.0 {
        return Err("O valor do custo deve ser maior que zero".to_string());
    }

    let category = data["category"].as_str().unwrap_or("Outros").to_string();

    let date_str = data["date"].as_str().ok_or("date ausente")?;

    let date = date_str
        .parse::<chrono::NaiveDate>()
        .map_err(|e| format!("Formato de data inválido (use YYYY-MM-DD): {e}"))?;

    let description = data["description"].as_str().map(|s| s.to_string());
    let crop_stage = data["crop_stage"].as_str().unwrap_or("Manejo").to_string();
    let crop_year = data["crop_year"].as_str().unwrap_or("2024").to_string();
    let cost_type = data["cost_type"].as_str().unwrap_or("Insumos").to_string();

    let item = costs::ActiveModel {
        category: Set(category),
        amount: Set(amount),
        date: Set(date),
        description: Set(description),
        farm_id: Set(farm_id),
        plot_id: Set(plot_id),
        crop_stage: Set(crop_stage),
        crop_year: Set(crop_year),
        cost_type: Set(cost_type),
        ..Default::default()
    };

    item.insert(&ctx.db)
        .await
        .map_err(|e| format!("Erro no banco ao salvar custo: {e}"))?;

    Ok(())
}

async fn process_harvest_record(
    ctx: &AppContext,
    data: &serde_json::Value,
    allowed_plot_ids: &[i64],
) -> std::result::Result<(), String> {
    let plot_id = data["plot_id"]
        .as_i64()
        .or_else(|| data["plot_id"].as_str().and_then(|s| s.parse::<i64>().ok()))
        .ok_or("plot_id ausente ou inválido")?;

    if !allowed_plot_ids.contains(&plot_id) {
        return Err("Acesso negado ao talhão informado na colheita".to_string());
    }

    let year = data["year"].as_str().ok_or("year ausente")?.to_string();

    let bags_harvested = data["bags_harvested"]
        .as_i64()
        .or_else(|| {
            data["bags_harvested"]
                .as_str()
                .and_then(|s| s.parse::<i64>().ok())
        })
        .unwrap_or(0);

    if bags_harvested < 0 {
        return Err("A quantidade de sacas não pode ser negativa".to_string());
    }

    let harvest_type = data["harvest_type"].as_str().map(|s| s.to_string());

    let notes = data["notes"].as_str().map(|s| s.to_string());

    let item = harvests::ActiveModel {
        plot_id: Set(plot_id),
        year: Set(year),
        bags_harvested: Set(Some(bags_harvested)),
        harvest_type: Set(harvest_type),
        notes: Set(notes),
        ..Default::default()
    };

    item.insert(&ctx.db)
        .await
        .map_err(|e| format!("Erro no banco ao salvar colheita: {e}"))?;

    Ok(())
}

async fn process_plot_record(
    ctx: &AppContext,
    data: &serde_json::Value,
    allowed_farm_ids: &[i64],
) -> std::result::Result<(), String> {
    let farm_id = data["farm_id"]
        .as_i64()
        .or_else(|| data["farm_id"].as_str().and_then(|s| s.parse::<i64>().ok()))
        .ok_or("farm_id ausente ou inválido")?;

    if !allowed_farm_ids.contains(&farm_id) {
        return Err("Acesso negado à fazenda informada no talhão".to_string());
    }

    let name = data["name"]
        .as_str()
        .ok_or("name ausente")?
        .trim()
        .to_string();

    if name.is_empty() {
        return Err("O nome do talhão não pode ser vazio".to_string());
    }

    let area = data["area"]
        .as_f64()
        .or_else(|| data["area"].as_str().and_then(|s| s.parse::<f64>().ok()))
        .ok_or("area ausente ou inválida")? as f32;

    if area <= 0.0 {
        return Err("A área do talhão deve ser maior que zero".to_string());
    }

    let variety = data["variety"].as_str().unwrap_or("Conilon").to_string();

    let planted_year = data["planted_year"].as_i64().or_else(|| {
        data["planted_year"]
            .as_str()
            .and_then(|s| s.parse::<i64>().ok())
    });

    let spacing = data["spacing"].as_str().map(|s| s.to_string());
    let plants_density = data["plants_density"].as_i64().or_else(|| {
        data["plants_density"]
            .as_str()
            .and_then(|s| s.parse::<i64>().ok())
    });

    let item = plots::ActiveModel {
        name: Set(name),
        area: Set(area),
        variety: Set(variety),
        planted_year: Set(planted_year),
        spacing: Set(spacing),
        plants_density: Set(plants_density),
        farm_id: Set(farm_id),
        ..Default::default()
    };

    item.insert(&ctx.db)
        .await
        .map_err(|e| format!("Erro no banco ao salvar talhão: {e}"))?;

    Ok(())
}

async fn process_farm_record(
    ctx: &AppContext,
    data: &serde_json::Value,
    user_id: i64,
) -> std::result::Result<(), String> {
    let name = data["name"]
        .as_str()
        .ok_or("name ausente")?
        .trim()
        .to_string();

    if name.is_empty() {
        return Err("O nome da fazenda não pode ser vazio".to_string());
    }

    let municipality = data["municipality"]
        .as_str()
        .unwrap_or("Cachoeiro de Itapemirim")
        .to_string();

    let total_area = data["total_area"]
        .as_f64()
        .or_else(|| {
            data["total_area"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
        })
        .ok_or("total_area ausente ou inválida")? as f32;

    if total_area <= 0.0 {
        return Err("A área total deve ser maior que zero".to_string());
    }

    let item = farms::ActiveModel {
        name: Set(name),
        municipality: Set(municipality),
        total_area: Set(total_area),
        user_id: Set(user_id),
        ..Default::default()
    };

    item.insert(&ctx.db)
        .await
        .map_err(|e| format!("Erro no banco ao salvar fazenda: {e}"))?;

    Ok(())
}

pub fn routes() -> Routes {
    Routes::new().prefix("api/sync").add("/", post(sync_batch))
}
