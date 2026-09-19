use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        create_table(
            m,
            "price_quotes",
            &[
                ("id", ColType::PkAuto),
                ("coffee_type", ColType::String),
                ("price_per_bag", ColType::Float),
                ("date", ColType::Date),
                ("source", ColType::String),
            ],
            &[("buyer", "")],
        )
        .await
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        drop_table(m, "price_quotes").await
    }
}
