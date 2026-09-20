use sea_orm::prelude::{Date, DateTimeWithTimeZone};
use ts_rs::TS;

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct CostDto {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub farm_id: i64,
    #[ts(type = "number | null")]
    pub plot_id: Option<i64>,
    pub category: String,
    pub amount: f32,
    #[ts(type = "string")]
    pub date: Date,
    pub description: Option<String>,
    pub crop_stage: String,
    pub crop_year: String,
    pub cost_type: String,
    #[ts(type = "string")]
    pub created_at: DateTimeWithTimeZone,
    #[ts(type = "string")]
    pub updated_at: DateTimeWithTimeZone,
}

impl From<crate::models::_entities::costs::Model> for CostDto {
    fn from(m: crate::models::_entities::costs::Model) -> Self {
        Self {
            id: m.id,
            farm_id: m.farm_id,
            plot_id: m.plot_id,
            category: m.category,
            amount: m.amount,
            date: m.date,
            description: m.description,
            crop_stage: m.crop_stage,
            crop_year: m.crop_year,
            cost_type: m.cost_type,
            created_at: m.created_at,
            updated_at: m.updated_at,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct CreateCost {
    #[ts(type = "number")]
    pub farm_id: i64,
    #[ts(type = "number | null")]
    pub plot_id: Option<i64>,
    pub category: String,
    pub amount: f32,
    #[ts(type = "string")]
    pub date: Date,
    pub description: Option<String>,
    pub crop_stage: Option<String>,
    pub crop_year: Option<String>,
    pub cost_type: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct UpdateCost {
    #[ts(type = "number")]
    pub farm_id: i64,
    #[ts(type = "number | null")]
    pub plot_id: Option<i64>,
    pub category: String,
    pub amount: f32,
    #[ts(type = "string")]
    pub date: Date,
    pub description: Option<String>,
    pub crop_stage: Option<String>,
    pub crop_year: Option<String>,
    pub cost_type: Option<String>,
}
