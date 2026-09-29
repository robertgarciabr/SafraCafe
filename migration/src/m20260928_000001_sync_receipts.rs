use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        if m.has_table("sync_receipts").await? {
            return Ok(());
        }
        create_table(
            m,
            "sync_receipts",
            &[
                ("id", ColType::PkAuto),
                ("client_id", ColType::String),
                ("payload_hash", ColType::String),
            ],
            &[("user", "")],
        )
        .await?;
        m.create_index(
            Index::create()
                .name("idx_sync_receipts_user_client")
                .table(Alias::new("sync_receipts"))
                .col(Alias::new("user_id"))
                .col(Alias::new("client_id"))
                .unique()
                .to_owned(),
        )
        .await
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        drop_table(m, "sync_receipts").await
    }
}
