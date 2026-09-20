use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "harvest_pickings")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub harvester_id: i64,
    pub harvest_id: i64,
    pub date: Date,
    #[sea_orm(column_type = "Float")]
    pub volume_units: f32,
    #[sea_orm(column_type = "Float")]
    pub unit_price: f32,
    #[sea_orm(column_type = "Float")]
    pub advances: f32,
    #[sea_orm(column_type = "Float")]
    pub total_due: f32,
    pub paid: bool,
    pub created_at: DateTimeWithTimeZone,
    pub updated_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::harvesters::Entity",
        from = "Column::HarvesterId",
        to = "super::harvesters::Column::Id",
        on_update = "Cascade",
        on_delete = "Cascade"
    )]
    Harvesters,
    #[sea_orm(
        belongs_to = "super::harvests::Entity",
        from = "Column::HarvestId",
        to = "super::harvests::Column::Id",
        on_update = "Cascade",
        on_delete = "Cascade"
    )]
    Harvests,
}

impl Related<super::harvesters::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Harvesters.def()
    }
}

impl Related<super::harvests::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Harvests.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
