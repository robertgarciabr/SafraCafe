use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        // 1. Adicionar colunas de segurança na tabela users individualmente se não existirem
        if !m.has_column("users", "failed_login_attempts").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::FailedLoginAttempts)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .to_owned(),
            )
            .await?;
        }

        if !m.has_column("users", "locked_until").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::LockedUntil)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .to_owned(),
            )
            .await?;
        }

        if !m.has_column("users", "token_version").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::TokenVersion)
                            .integer()
                            .not_null()
                            .default(1),
                    )
                    .to_owned(),
            )
            .await?;
        }

        if !m.has_column("users", "last_activity_at").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::LastActivityAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .to_owned(),
            )
            .await?;
        }

        // 2. Criar tabela de refresh_tokens para rotação de tokens (Refresh Token Rotation)
        create_table(
            m,
            "refresh_tokens",
            &[
                ("id", ColType::PkAuto),
                ("token_hash", ColType::StringUniq),
                ("expires_at", ColType::TimestampWithTimeZone),
                ("revoked_at", ColType::TimestampWithTimeZoneNull),
            ],
            &[("user", "")],
        )
        .await?;

        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        drop_table(m, "refresh_tokens").await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Users {
    Table,
    FailedLoginAttempts,
    LockedUntil,
    TokenVersion,
    LastActivityAt,
}
