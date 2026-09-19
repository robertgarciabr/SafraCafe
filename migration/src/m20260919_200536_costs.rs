use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        create_table(
            m,
            "costs",
            &[
                ("id", ColType::PkAuto),
                ("category", ColType::String),
                ("amount", ColType::Float),
                ("date", ColType::Date),
                ("description", ColType::TextNull),
            ],
            &[("farm", ""), ("plot", "")],
        )
        .await
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        drop_table(m, "costs").await
    }
}
