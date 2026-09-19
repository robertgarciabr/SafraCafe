use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        create_table(
            m,
            "harvests",
            &[
                ("id", ColType::PkAuto),
                ("year", ColType::String),
                ("start_date", ColType::DateNull),
                ("end_date", ColType::DateNull),
                ("bags_harvested", ColType::BigIntegerNull),
                ("harvest_type", ColType::StringNull),
                ("notes", ColType::TextNull),
            ],
            &[("plot", "")],
        )
        .await
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        drop_table(m, "harvests").await
    }
}
