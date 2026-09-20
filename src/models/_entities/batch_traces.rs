use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "batch_traces")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub harvest_id: i64,
    #[sea_orm(unique)]
    pub public_code: String,
    pub batch_name: String,
    pub altitude: Option<i32>,
    pub process_type: String,
    #[sea_orm(column_type = "Float", nullable)]
    pub sca_score: Option<f32>,
    #[sea_orm(column_type = "Text", nullable)]
    pub sensory_notes: Option<String>,
    pub is_public: bool,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::harvests::Entity",
        from = "Column::HarvestId",
        to = "super::harvests::Column::Id",
        on_update = "Cascade",
        on_delete = "Cascade"
    )]
    Harvests,
}

impl Related<super::harvests::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Harvests.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
