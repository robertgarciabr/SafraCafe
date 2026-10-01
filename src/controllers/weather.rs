use crate::models::users::Session;
use axum::http::StatusCode;
use chrono::{FixedOffset, NaiveDateTime, TimeZone, Utc};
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
    time: String,
    temperature_2m: f32,
    relative_humidity_2m: u8,
    precipitation: f32,
    wind_speed_10m: f32,
    wind_gusts_10m: f32,
    is_day: u8,
}

#[derive(Deserialize, Debug)]
struct OpenMeteoHourly {
    time: Vec<String>,
    temperature_2m: Vec<f32>,
    relative_humidity_2m: Vec<u8>,
    precipitation: Vec<f32>,
    precipitation_probability: Vec<u8>,
    wind_speed_10m: Vec<f32>,
    wind_gusts_10m: Vec<f32>,
    is_day: Vec<u8>,
}

#[derive(Deserialize, Debug)]
struct OpenMeteoResponse {
    utc_offset_seconds: i32,
    current: Option<OpenMeteoCurrent>,
    hourly: Option<OpenMeteoHourly>,
    daily: OpenMeteoDaily,
}

const SPRAY_WINDOW_HOURS: usize = 4;

#[derive(Clone, Copy)]
struct SprayReading {
    temperature: f32,
    humidity: u8,
    precipitation: f32,
    rain_probability: u8,
    wind: f32,
    gust: f32,
    is_day: bool,
}

impl SprayReading {
    fn is_valid(self) -> bool {
        self.temperature.is_finite()
            && self.precipitation.is_finite()
            && self.wind.is_finite()
            && self.gust.is_finite()
            && self.humidity <= 100
            && self.rain_probability <= 100
    }

    // Critérios meteorológicos conservadores; a bula do produto continua obrigatória.
    fn risk(self) -> Option<&'static str> {
        if !self.is_day {
            Some("fora do período diurno")
        } else if self.precipitation > 0.1 || self.rain_probability >= 50 {
            Some("chuva presente ou provável")
        } else if self.temperature >= 30.0 {
            Some("temperatura de 30 °C ou mais")
        } else if self.humidity < 60 {
            Some("umidade abaixo de 60%")
        } else if self.wind < 3.0 || self.wind > 10.0 || self.gust > 18.0 {
            Some("vento fora de 3–10 km/h ou rajadas acima de 18 km/h")
        } else {
            None
        }
    }
}

impl OpenMeteoHourly {
    fn is_complete(&self) -> bool {
        let len = self.time.len();
        len > SPRAY_WINDOW_HOURS
            && self.temperature_2m.len() == len
            && self.relative_humidity_2m.len() == len
            && self.precipitation.len() == len
            && self.precipitation_probability.len() == len
            && self.wind_speed_10m.len() == len
            && self.wind_gusts_10m.len() == len
            && self.is_day.len() == len
    }

    fn reading(&self, index: usize) -> Option<SprayReading> {
        let reading = SprayReading {
            temperature: *self.temperature_2m.get(index)?,
            humidity: *self.relative_humidity_2m.get(index)?,
            precipitation: *self.precipitation.get(index)?,
            rain_probability: *self.precipitation_probability.get(index)?,
            wind: *self.wind_speed_10m.get(index)?,
            gust: *self.wind_gusts_10m.get(index)?,
            is_day: *self.is_day.get(index)? == 1,
        };
        reading.is_valid().then_some(reading)
    }
}

struct SprayAdvice {
    level: &'static str,
    status: &'static str,
    detail: String,
}

fn current_is_fresh(current: &OpenMeteoCurrent, utc_offset_seconds: i32) -> bool {
    let Some(offset) = FixedOffset::east_opt(utc_offset_seconds) else {
        return false;
    };
    let Ok(local_time) = NaiveDateTime::parse_from_str(&current.time, "%Y-%m-%dT%H:%M") else {
        return false;
    };
    let Some(timestamp) = offset.from_local_datetime(&local_time).single() else {
        return false;
    };
    (-15..=60).contains(&Utc::now().signed_duration_since(timestamp).num_minutes())
}

fn evaluate_current(current: &OpenMeteoCurrent, hourly: &OpenMeteoHourly) -> SprayAdvice {
    let reading = SprayReading {
        temperature: current.temperature_2m,
        humidity: current.relative_humidity_2m,
        precipitation: current.precipitation,
        rain_probability: 0,
        wind: current.wind_speed_10m,
        gust: current.wind_gusts_10m,
        is_day: current.is_day == 1,
    };
    if !reading.is_valid() {
        return SprayAdvice {
            level: "unknown",
            status: "Dados insuficientes para avaliar",
            detail:
                "Condições atuais inválidas; nenhuma aplicação deve ser liberada por este painel."
                    .into(),
        };
    }
    if let Some(reason) = reading.risk() {
        return SprayAdvice {
            level: "avoid",
            status: "Não aplicar agora",
            detail: format!("Condição atual: {reason}. Confira a bula do produto."),
        };
    }

    let next_hours: Vec<usize> = hourly
        .time
        .iter()
        .enumerate()
        .filter(|(_, time)| time.as_str() > current.time.as_str())
        .take(SPRAY_WINDOW_HOURS)
        .map(|(index, _)| index)
        .collect();
    if next_hours.len() != SPRAY_WINDOW_HOURS {
        return SprayAdvice {
            level: "unknown",
            status: "Dados insuficientes para avaliar",
            detail: "Falta previsão para as próximas 4 horas.".into(),
        };
    }
    for index in next_hours {
        let Some(forecast) = hourly.reading(index) else {
            return SprayAdvice {
                level: "unknown",
                status: "Dados insuficientes para avaliar",
                detail: "Previsão horária incompleta.".into(),
            };
        };
        if let Some(reason) = forecast.risk() {
            return SprayAdvice {
                level: "avoid",
                status: "Não aplicar agora",
                detail: format!("Próximas 4 horas: {reason}. Confira a bula do produto."),
            };
        }
    }
    SprayAdvice {
        level: "favorable",
        status: "Janela climática favorável agora",
        detail: "Condições atuais e próximas 4 horas dentro dos critérios meteorológicos; confira a bula do produto.".into(),
    }
}

fn first_day_window(hourly: &OpenMeteoHourly, date: &str, after: &str) -> Option<String> {
    for start in 0..hourly.time.len().saturating_sub(SPRAY_WINDOW_HOURS) {
        let start_time = hourly.time.get(start)?;
        let end_time = hourly.time.get(start + SPRAY_WINDOW_HOURS)?;
        if start_time.get(..10) != Some(date)
            || end_time.get(..10) != Some(date)
            || start_time.as_str() <= after
        {
            continue;
        }
        if (start..=start + SPRAY_WINDOW_HOURS).all(|index| {
            hourly
                .reading(index)
                .is_some_and(|reading| reading.risk().is_none())
        }) {
            let start_dt = NaiveDateTime::parse_from_str(start_time, "%Y-%m-%dT%H:%M").ok()?;
            let end_dt = NaiveDateTime::parse_from_str(end_time, "%Y-%m-%dT%H:%M").ok()?;
            return Some(format!(
                "{}–{}",
                start_dt.format("%Hh"),
                end_dt.format("%Hh")
            ));
        }
    }
    None
}

fn unavailable_response(
    location_name: String,
    latitude: f32,
    longitude: f32,
) -> WeatherForecastResponse {
    WeatherForecastResponse {
        location_name,
        latitude,
        longitude,
        current_temperature: None,
        current_wind_speed: None,
        current_humidity: None,
        weather_updated_at: None,
        spray_window_status: "Dados climáticos indisponíveis".into(),
        spray_window_detail: "Não foi possível avaliar a pulverização com segurança.".into(),
        spray_window_level: "unknown".into(),
        daily_forecast: Vec::new(),
    }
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
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,relative_humidity_2m,precipitation,wind_speed_10m,wind_gusts_10m,is_day&hourly=temperature_2m,relative_humidity_2m,precipitation,precipitation_probability,wind_speed_10m,wind_gusts_10m,is_day&daily=temperature_2m_max,temperature_2m_min,precipitation_sum,precipitation_probability_max,wind_speed_10m_max&timezone=America%2FSao_Paulo",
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
                let (Some(current), Some(hourly), Some(probabilities)) = (
                    om_data.current.as_ref(),
                    om_data.hourly.as_ref(),
                    om_data.daily.precipitation_probability_max.as_ref(),
                ) else {
                    return Ok((
                        StatusCode::OK,
                        Json(unavailable_response(location_name, lat, lon)),
                    )
                        .into_response());
                };
                if !current_is_fresh(current, om_data.utc_offset_seconds) || !hourly.is_complete() {
                    return Ok((
                        StatusCode::OK,
                        Json(unavailable_response(location_name, lat, lon)),
                    )
                        .into_response());
                }
                let current_advice = evaluate_current(current, hourly);
                if current_advice.level == "unknown" {
                    return Ok((
                        StatusCode::OK,
                        Json(unavailable_response(location_name, lat, lon)),
                    )
                        .into_response());
                }

                let mut daily_forecast: Vec<WeatherDayForecast> = Vec::new();
                let days_count = [
                    om_data.daily.time.len(),
                    om_data.daily.temperature_2m_min.len(),
                    om_data.daily.temperature_2m_max.len(),
                    om_data.daily.precipitation_sum.len(),
                    probabilities.len(),
                    om_data.daily.wind_speed_10m_max.len(),
                ]
                .into_iter()
                .min()
                .unwrap_or(0)
                .min(7);

                for i in 0..days_count {
                    let date = om_data.daily.time.get(i).cloned().unwrap_or_default();
                    let temp_min = om_data.daily.temperature_2m_min[i];
                    let temp_max = om_data.daily.temperature_2m_max[i];
                    let precip_mm = om_data.daily.precipitation_sum[i];
                    let precip_prob = probabilities[i];
                    let wind_max = om_data.daily.wind_speed_10m_max[i];

                    // O selo atual e o card de hoje usam a mesma regra horária.
                    // Para os demais dias, procurar a primeira janela diurna de 4h.
                    let (spray_condition, spray_level) =
                        if i == 0 && current_advice.level == "favorable" {
                            ("🌱 Janela favorável agora".to_string(), "favorable")
                        } else if let Some(window) =
                            first_day_window(hourly, &date, if i == 0 { &current.time } else { "" })
                        {
                            (format!("🌱 Janela potencial {window}"), "favorable")
                        } else {
                            ("⛔ Sem janela diurna de 4h".to_string(), "avoid")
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
                        spray_level: spray_level.to_string(),
                        drying_risk_label,
                    });
                }

                let response = WeatherForecastResponse {
                    location_name,
                    latitude: lat,
                    longitude: lon,
                    current_temperature: Some(current.temperature_2m),
                    current_wind_speed: Some(current.wind_speed_10m),
                    current_humidity: Some(current.relative_humidity_2m),
                    weather_updated_at: Some(current.time.clone()),
                    spray_window_status: current_advice.status.to_string(),
                    spray_window_detail: current_advice.detail,
                    spray_window_level: current_advice.level.to_string(),
                    daily_forecast,
                };

                return Ok((StatusCode::OK, Json(response)).into_response());
            }
        }
        _ => {
            tracing::warn!("Falha ao conectar na API Open-Meteo; sem recomendação climática.");
        }
    }

    Ok((
        StatusCode::OK,
        Json(unavailable_response(location_name, lat, lon)),
    )
        .into_response())
}

pub fn routes() -> Routes {
    Routes::new().add("/api/weather/forecast", get(get_forecast))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn current() -> OpenMeteoCurrent {
        OpenMeteoCurrent {
            time: "2026-10-01T08:30".into(),
            temperature_2m: 24.0,
            relative_humidity_2m: 70,
            precipitation: 0.0,
            wind_speed_10m: 6.0,
            wind_gusts_10m: 12.0,
            is_day: 1,
        }
    }

    fn hourly() -> OpenMeteoHourly {
        OpenMeteoHourly {
            time: (8..17)
                .map(|hour| format!("2026-10-01T{hour:02}:00"))
                .collect(),
            temperature_2m: vec![24.0; 9],
            relative_humidity_2m: vec![70; 9],
            precipitation: vec![0.0; 9],
            precipitation_probability: vec![10; 9],
            wind_speed_10m: vec![6.0; 9],
            wind_gusts_10m: vec![12.0; 9],
            is_day: vec![1; 9],
        }
    }

    #[test]
    fn current_heat_blocks_spray_despite_good_wind() {
        let mut now = current();
        now.temperature_2m = 34.1;
        now.relative_humidity_2m = 52;
        assert_eq!(evaluate_current(&now, &hourly()).level, "avoid");
    }

    #[test]
    fn rain_in_next_four_hours_blocks_current_window() {
        let mut forecast = hourly();
        forecast.precipitation_probability[11 - 8] = 60;
        assert_eq!(evaluate_current(&current(), &forecast).level, "avoid");
        assert!(first_day_window(&forecast, "2026-10-01", &current().time).is_some());
    }

    #[test]
    fn favorable_now_matches_today_window() {
        let forecast = hourly();
        assert_eq!(evaluate_current(&current(), &forecast).level, "favorable");
        assert_eq!(
            first_day_window(&forecast, "2026-10-01", ""),
            Some("08h–12h".into())
        );
    }

    #[test]
    fn unavailable_weather_never_reports_favorable() {
        let response = unavailable_response("Cachoeiro".into(), -20.8, -41.1);
        assert_eq!(response.spray_window_level, "unknown");
        assert!(response.current_temperature.is_none());
        assert!(response.daily_forecast.is_empty());
    }
}
