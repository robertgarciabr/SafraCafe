use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

const UNUSED: [&str; 7] = [
    "reset_token",
    "reset_sent_at",
    "email_verification_token",
    "email_verification_sent_at",
    "magic_link_token",
    "magic_link_expiration",
    "customer_external_id",
];

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        for col in UNUSED {
            if m.has_column("users", col).await? {
                m.get_connection()
                    .execute_unprepared(&format!("ALTER TABLE users DROP COLUMN {col}"))
                    .await?;
            }
        }
        Ok(())
    }

    async fn down(&self, _m: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
