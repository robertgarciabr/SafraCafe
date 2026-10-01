use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CalagemRequest {
    /// Saturação por bases atual (V1 em %)
    pub v1_percent: f32,
    /// Capacidade de Troca Catiônica (CTC ou T a pH 7, em cmol_c/dm3)
    pub ctc_t: f32,
    /// PRNT do calcário comercial (em %, default 80% a 100%)
    pub prnt_percent: Option<f32>,
    /// Meta de saturação por bases (V2 em %, default 60% para café)
    pub target_v2_percent: Option<f32>,
    /// Área do talhão ou gleba em hectares (opcional)
    pub area_ha: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CalagemResponse {
    /// Necessidade de Calagem em toneladas por hectare (t/ha)
    pub nc_tons_per_ha: f32,
    /// Quantidade recomendada em sacos de 50kg por hectare
    pub bags_50kg_per_ha: u32,
    /// Total para a área informada (em toneladas)
    pub total_tons_area: Option<f32>,
    /// Interpretação agronômica e orientação de aplicação
    pub recommendation: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdubacaoRequest {
    /// "Conilon" ou "Arábica"
    pub coffee_type: String,
    /// Produtividade esperada (sacas de 60kg beneficiadas por ha)
    pub expected_bags_ha: f32,
    /// Teor de Fósforo no solo (P em mg/dm3) - opcional
    pub p_soil_mg_dm3: Option<f32>,
    /// Teor de Potássio no solo (K em mg/dm3 ou cmol_c/dm3) - opcional
    pub k_soil_mg_dm3: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdubacaoParcela {
    pub period: String,
    pub n_kg: f32,
    pub p2o5_kg: f32,
    pub k2o_kg: f32,
    pub obs: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdubacaoResponse {
    pub coffee_type: String,
    pub expected_bags_ha: f32,
    pub total_n_kg_ha: f32,
    pub total_p2o5_kg_ha: f32,
    pub total_k2o_kg_ha: f32,
    pub splits: Vec<AdubacaoParcela>,
    pub agronomic_advice: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WeatherDayForecast {
    pub date: String,
    pub temp_min: f32,
    pub temp_max: f32,
    pub precipitation_sum_mm: f32,
    pub precipitation_probability_max: u8,
    pub wind_speed_max_kmh: f32,
    pub condition_label: String,
    pub spray_condition: String, // "Ideal", "Atenção", "Não Recomendado"
    pub spray_level: String,
    pub drying_risk_label: String, // "Favorável", "Risco de Chuva no Terreiro"
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WeatherForecastResponse {
    pub location_name: String,
    pub latitude: f32,
    pub longitude: f32,
    pub current_temperature: Option<f32>,
    pub current_wind_speed: Option<f32>,
    pub current_humidity: Option<u8>,
    pub weather_updated_at: Option<String>,
    pub spray_window_status: String,
    pub spray_window_detail: String,
    pub spray_window_level: String,
    pub daily_forecast: Vec<WeatherDayForecast>,
}
