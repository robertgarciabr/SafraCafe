use sea_orm::prelude::{Date, DateTimeWithTimeZone};
use ts_rs::TS;

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct HarvestDto {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub plot_id: i64,
    pub year: String,
    #[ts(type = "string | null")]
    pub start_date: Option<Date>,
    #[ts(type = "string | null")]
    pub end_date: Option<Date>,
    #[ts(type = "number | null")]
    pub bags_harvested: Option<i64>,
    pub harvest_type: Option<String>,
    pub notes: Option<String>,
    #[ts(type = "string")]
    pub created_at: DateTimeWithTimeZone,
    #[ts(type = "string")]
    pub updated_at: DateTimeWithTimeZone,
}

impl From<crate::models::_entities::harvests::Model> for HarvestDto {
    fn from(m: crate::models::_entities::harvests::Model) -> Self {
        Self {
            id: m.id,
            plot_id: m.plot_id,
            year: m.year,
            start_date: m.start_date,
            end_date: m.end_date,
            bags_harvested: m.bags_harvested,
            harvest_type: m.harvest_type,
            notes: m.notes,
            created_at: m.created_at,
            updated_at: m.updated_at,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct CreateHarvest {
    #[ts(type = "number")]
    pub plot_id: i64,
    pub year: String,
    #[ts(type = "string | null")]
    pub start_date: Option<Date>,
    #[ts(type = "string | null")]
    pub end_date: Option<Date>,
    #[ts(type = "number | null")]
    pub bags_harvested: Option<i64>,
    pub harvest_type: Option<String>,
    pub notes: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct UpdateHarvest {
    #[ts(type = "number")]
    pub plot_id: i64,
    pub year: String,
    #[ts(type = "string | null")]
    pub start_date: Option<Date>,
    #[ts(type = "string | null")]
    pub end_date: Option<Date>,
    #[ts(type = "number | null")]
    pub bags_harvested: Option<i64>,
    pub harvest_type: Option<String>,
    pub notes: Option<String>,
}
