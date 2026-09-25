use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        create_table(
            m,
            "admin_access_attempts",
            &[
                ("id", ColType::PkAuto),
                ("ip", ColType::String),
                ("ip_source", ColType::String),
                ("forwarded_for", ColType::TextNull),
                ("method", ColType::String),
                ("path", ColType::Text),
                ("query", ColType::TextNull),
                ("user_agent", ColType::TextNull),
                ("referer", ColType::TextNull),
                ("accept_language", ColType::StringNull),
                ("country", ColType::StringNull),
                ("cf_ray", ColType::StringNull),
                ("host", ColType::StringNull),
            ],
            &[],
        )
        .await
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        drop_table(m, "admin_access_attempts").await
    }
}
