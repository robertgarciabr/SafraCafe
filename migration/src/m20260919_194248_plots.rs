use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        create_table(
            m,
            "plots",
            &[
                ("id", ColType::PkAuto),
                ("name", ColType::String),
                ("area", ColType::Float),
                ("variety", ColType::String),
                ("planted_year", ColType::BigIntegerNull),
                ("spacing", ColType::StringNull),
                ("plants_density", ColType::BigIntegerNull),
            ],
            &[("farm", "")],
        )
        .await
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        drop_table(m, "plots").await
    }
}
