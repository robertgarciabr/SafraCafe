use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

// Trilha de auditoria do painel admin: quem (id do admin) fez o quê, sobre qual alvo (id, sem dado pessoal).
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        if m.has_table("admin_audit_logs").await? {
            return Ok(());
        }
        create_table(
            m,
            "admin_audit_logs",
            &[
                ("id", ColType::PkAuto),
                ("admin_id", ColType::BigInteger),
                ("action", ColType::String),
                ("target", ColType::StringNull),
                ("detail", ColType::TextNull),
            ],
            &[],
        )
        .await
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        drop_table(m, "admin_audit_logs").await
    }
}
