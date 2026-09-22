use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        // 1. Adicionar colunas role e approval_status na tabela users
        if !m.has_column("users", "role").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::Role)
                            .string()
                            .not_null()
                            .default("r_4c7e2d9"),
                    )
                    .to_owned(),
            )
            .await?;
        }

        if !m.has_column("users", "approval_status").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::ApprovalStatus)
                            .string()
                            .not_null()
                            .default("s_7a3d1e5"),
                    )
                    .to_owned(),
            )
            .await?;
        }

        if !m.has_column("users", "approved_at").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::ApprovedAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .to_owned(),
            )
            .await?;
        }

        if !m.has_column("users", "approved_by_user_id").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::ApprovedByUserId)
                            .big_integer()
                            .null(),
                    )
                    .to_owned(),
            )
            .await?;
        }

        // Promover ronaldo para role mestre ofuscada e teste para produtor ofuscado, ambos aprovados
        m.get_connection()
            .execute_unprepared(
                "UPDATE users SET role = 'r_9f83a1b', approval_status = 's_2b91c7a' WHERE email = 'ronaldo@cachoeirodeitapemirim.es.leg.br'"
            )
            .await?;
        m.get_connection()
            .execute_unprepared(
                "UPDATE users SET role = 'r_4c7e2d9', approval_status = 's_2b91c7a' WHERE email = 'teste@cafe.com'"
            )
            .await?;
        // Qualquer outro que já existisse garante status aprovado
        m.get_connection()
            .execute_unprepared(
                "UPDATE users SET approval_status = 's_2b91c7a' WHERE approval_status = 'pending'"
            )
            .await?;

        // 2. Criar tabela admin_totp_secrets para 2FA TOTP (Microsoft Authenticator)
        if !m.has_table("admin_totp_secrets").await? {
            create_table(
                m,
                "admin_totp_secrets",
                &[
                    ("id", ColType::PkAuto),
                    ("secret_base32", ColType::String),
                    ("is_verified", ColType::Boolean),
                ],
                &[("user", "")],
            )
            .await?;
        }

        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        drop_table(m, "admin_totp_secrets").await?;
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Users {
    Table,
    Role,
    ApprovalStatus,
    ApprovedAt,
    ApprovedByUserId,
}
