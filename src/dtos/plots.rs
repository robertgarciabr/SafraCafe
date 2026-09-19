use sea_orm::prelude::DateTimeWithTimeZone;
use ts_rs::TS;

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct PlotDto {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    #[ts(type = "number")]
    pub farm_id: i64,
    pub area: f32,
    pub variety: String,
    #[ts(type = "number | null")]
    pub planted_year: Option<i64>,
    pub spacing: Option<String>,
    #[ts(type = "number | null")]
    pub plants_density: Option<i64>,
    #[ts(type = "string")]
    pub created_at: DateTimeWithTimeZone,
    #[ts(type = "string")]
    pub updated_at: DateTimeWithTimeZone,
}

impl From<crate::models::_entities::plots::Model> for PlotDto {
    fn from(m: crate::models::_entities::plots::Model) -> Self {
        Self {
            id: m.id,
            name: m.name,
            farm_id: m.farm_id,
            area: m.area,
            variety: m.variety,
            planted_year: m.planted_year,
            spacing: m.spacing,
            plants_density: m.plants_density,
            created_at: m.created_at,
            updated_at: m.updated_at,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct CreatePlot {
    pub name: String,
    #[ts(type = "number")]
    pub farm_id: i64,
    pub area: f32,
    pub variety: String,
    #[ts(type = "number | null")]
    pub planted_year: Option<i64>,
    pub spacing: Option<String>,
    #[ts(type = "number | null")]
    pub plants_density: Option<i64>,
}

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct UpdatePlot {
    pub name: String,
    #[ts(type = "number")]
    pub farm_id: i64,
    pub area: f32,
    pub variety: String,
    #[ts(type = "number | null")]
    pub planted_year: Option<i64>,
    pub spacing: Option<String>,
    #[ts(type = "number | null")]
    pub plants_density: Option<i64>,
}
