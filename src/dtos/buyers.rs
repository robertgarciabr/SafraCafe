use sea_orm::prelude::DateTimeWithTimeZone;
use ts_rs::TS;

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct BuyerDto {
    #[ts(type = "number")]
    pub id: i64,
    pub name: String,
    pub buyer_type: String,
    pub contact: Option<String>,
    pub municipality: Option<String>,
    #[ts(type = "string")]
    pub created_at: DateTimeWithTimeZone,
    #[ts(type = "string")]
    pub updated_at: DateTimeWithTimeZone,
}

impl From<crate::models::_entities::buyers::Model> for BuyerDto {
    fn from(m: crate::models::_entities::buyers::Model) -> Self {
        Self {
            id: m.id,
            name: m.name,
            buyer_type: m.buyer_type,
            contact: m.contact,
            municipality: m.municipality,
            created_at: m.created_at,
            updated_at: m.updated_at,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct CreateBuyer {
    pub name: String,
    pub buyer_type: String,
    pub contact: Option<String>,
    pub municipality: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct UpdateBuyer {
    pub name: String,
    pub buyer_type: String,
    pub contact: Option<String>,
    pub municipality: Option<String>,
}
