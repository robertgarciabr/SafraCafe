use crate::models::users::Session;
use axum::http::StatusCode;
use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde::Deserialize;

use crate::{
    dtos::agronomy::{WeatherDayForecast, WeatherForecastResponse},
    models::_entities::{farms, users},
};

#[derive(Deserialize, Debug)]
pub struct WeatherQuery {
    pub farm_id: Option<i64>,
}

#[derive(Deserialize, Debug)]
struct OpenMeteoDaily {
    time: Vec<String>,
    temperature_2m_max: Vec<f32>,
    temperature_2m_min: Vec<f32>,
    precipitation_sum: Vec<f32>,
    precipitation_probability_max: Option<Vec<u8>>,
    wind_speed_10m_max: Vec<f32>,
}

#[derive(Deserialize, Debug)]
struct OpenMeteoCurrent {
    temperature_2m: f32,
    wind_speed_10m: f32,
}

#[derive(Deserialize, Debug)]
struct OpenMeteoResponse {
    current: Option<OpenMeteoCurrent>,
    daily: OpenMeteoDaily,
}

/// GET /api/weather/forecast?farm_id=123
pub async fn get_forecast(
    auth: Session,
    State(ctx): State<AppContext>,
    Query(params): Query<WeatherQuery>,
) -> Result<Response> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;

    // Coordenadas default: Cachoeiro de Itapemirim / Sul do Espírito Santo
    let mut lat = -20.8489;
    let mut lon = -41.1128;
    let mut location_name = "Cachoeiro de Itapemirim / Região Sul ES".to_string();

    if let Some(farm_id) = params.farm_id {
        let farm = farms::Entity::find_by_id(farm_id)
            .one(&ctx.db)
            .await?
            .ok_or(Error::NotFound)?;

        if farm.user_id != user.id {
            return Err(Error::Unauthorized(
                "Acesso negado à fazenda informada".into(),
            ));
        }

        if let (Some(f_lat), Some(f_lng)) = (farm.lat, farm.lng) {
            lat = f_lat;
            lon = f_lng;
            location_name = format!("{} ({})", farm.name, farm.municipality);
        } else {
            location_name = format!("{} - Padrão Regional", farm.name);
        }
    } else {
        // Tenta buscar a primeira fazenda do produtor
        let first_farm = farms::Entity::find()
            .filter(farms::Column::UserId.eq(user.id))
            .one(&ctx.db)
            .await?;
        if let Some(farm) = first_farm {
            if let (Some(f_lat), Some(f_lng)) = (farm.lat, farm.lng) {
                lat = f_lat;
                lon = f_lng;
                location_name = format!("{} ({})", farm.name, farm.municipality);
            } else {
                location_name = farm.name;
            }
        }
    }

    // Requisição para a Open-Meteo API
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,wind_speed_10m&daily=temperature_2m_max,temperature_2m_min,precipitation_sum,precipitation_probability_max,wind_speed_10m_max&timezone=America%2FSao_Paulo",
        lat, lon
    );

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        .build()
        .map_err(|e| Error::string(&e.to_string()))?;

    let weather_res = client.get(&url).send().await;

    match weather_res {
        Ok(res) if res.status().is_success() => {
            if let Ok(om_data) = res.json::<OpenMeteoResponse>().await {
                let current_temp = om_data
                    .current
                    .as_ref()
                    .map(|c| c.temperature_2m)
                    .unwrap_or(24.5);
                let current_wind = om_data
                    .current
                    .as_ref()
                    .map(|c| c.wind_speed_10m)
                    .unwrap_or(8.0);

                let mut daily_forecast: Vec<WeatherDayForecast> = Vec::new();
                let days_count = om_data.daily.time.len().min(7);

                for i in 0..days_count {
                    let date = om_data.daily.time.get(i).cloned().unwrap_or_default();
                    let temp_min = om_data
                        .daily
                        .temperature_2m_min
                        .get(i)
                        .cloned()
                        .unwrap_or(18.0);
                    let temp_max = om_data
                        .daily
                        .temperature_2m_max
                        .get(i)
                        .cloned()
                        .unwrap_or(28.0);
                    let precip_mm = om_data
                        .daily
                        .precipitation_sum
                        .get(i)
                        .cloned()
                        .unwrap_or(0.0);
                    let precip_prob = om_data
                        .daily
                        .precipitation_probability_max
                        .as_ref()
                        .and_then(|v| v.get(i))
                        .cloned()
                        .unwrap_or(0);
                    let wind_max = om_data
                        .daily
                        .wind_speed_10m_max
                        .get(i)
                        .cloned()
                        .unwrap_or(10.0);

                    // Lógica agronômica do cafeeiro:
                    // 1. Pulverização (Fungicidas contra ferrugem, inseticidas para bicho-mineiro/broca, foliares):
                    //    - Vento ideal para aplicação: 3 a 10 km/h.
                    //    - Vento entre 11 e 18 km/h: rajada vespertina comum no ES -> aplicar nas primeiras horas da manhã.
                    //    - Vento > 18 km/h: risco severo de deriva.
                    //    - Chuva (> 2mm ou prob > 50%): lavar calda -> não aplicar.
                    let spray_condition = if precip_mm > 2.0 || precip_prob > 50 {
                        "🌧️ Não Aplicar (Chuva Prevista)".to_string()
                    } else if wind_max > 18.0 {
                        "💨 Vento Forte (Risco Deriva)".to_string()
                    } else if wind_max > 10.0 {
                        "🌅 Aplicar Cedo (Vento à Tarde)".to_string()
                    } else {
                        "🌱 Janela Ideal o Dia Todo".to_string()
                    };

                    // 2. Terreiro de Café (Secagem):
                    let drying_risk_label = if precip_mm > 1.0 || precip_prob > 40 {
                        "☕ Enleirar e Cobrir Terreiro".to_string()
                    } else {
                        "☀️ Secagem Boa no Terreiro".to_string()
                    };

                    let condition_label = if precip_mm > 10.0 {
                        "Chuva Moderada a Forte".to_string()
                    } else if precip_mm > 1.0 {
                        "Pancadas de Chuva".to_string()
                    } else if precip_prob > 40 {
                        "Nublado com Possibilidade de Chuva".to_string()
                    } else {
                        "Ensolarado a Parcialmente Nublado".to_string()
                    };

                    daily_forecast.push(WeatherDayForecast {
                        date,
                        temp_min,
                        temp_max,
                        precipitation_sum_mm: precip_mm,
                        precipitation_probability_max: precip_prob,
                        wind_speed_max_kmh: wind_max,
                        condition_label,
                        spray_condition,
                        drying_risk_label,
                    });
                }

                let spray_window_status = if current_wind <= 10.0 {
                    "Condição Atual Favorável para Pulverização".to_string()
                } else {
                    "Atenção: Vento moderado no momento".to_string()
                };

                let response = WeatherForecastResponse {
                    location_name,
                    latitude: lat,
                    longitude: lon,
                    current_temperature: current_temp,
                    current_wind_speed: current_wind,
                    spray_window_status,
                    daily_forecast,
                };

                return Ok((StatusCode::OK, Json(response)).into_response());
            }
        }
        _ => {
            tracing::warn!(
                "Falha ao conectar na API Open-Meteo. Usando fallback climático simulado."
            );
        }
    }

    // Fallback gracioso com valores climatológicos regionais se a API externa falhar
    let today = chrono::Local::now().date_naive();
    let mut fallback_days: Vec<WeatherDayForecast> = Vec::new();

    for d in 0..7 {
        let current_date = today + chrono::Duration::days(d);
        fallback_days.push(WeatherDayForecast {
            date: current_date.to_string(),
            temp_min: 19.0,
            temp_max: 29.5,
            precipitation_sum_mm: 0.0,
            precipitation_probability_max: 15,
            wind_speed_max_kmh: 9.0,
            condition_label: "Tempo Firme / Ensolarado".to_string(),
            spray_condition: "Janela Ideal (Vento Calmo & Seco)".to_string(),
            drying_risk_label: "Secagem Favorável em Terreiro".to_string(),
        });
    }

    let fallback_response = WeatherForecastResponse {
        location_name: format!("{} (Climatologia Regional)", location_name),
        latitude: lat,
        longitude: lon,
        current_temperature: 25.0,
        current_wind_speed: 7.5,
        spray_window_status: "Janela Favorável para Pulverização".to_string(),
        daily_forecast: fallback_days,
    };

    Ok((StatusCode::OK, Json(fallback_response)).into_response())
}

pub fn routes() -> Routes {
    Routes::new().add("/api/weather/forecast", get(get_forecast))
}
