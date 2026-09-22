use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        // Pavimentação SaaS: Adicionar colunas de assinatura na tabela users
        if !m.has_column("users", "subscription_plan").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::SubscriptionPlan)
                            .string()
                            .not_null()
                            .default("free_tier"),
                    )
                    .to_owned(),
            )
            .await?;
        }

        if !m.has_column("users", "subscription_status").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::SubscriptionStatus)
                            .string()
                            .not_null()
                            .default("active"),
                    )
                    .to_owned(),
            )
            .await?;
        }

        if !m.has_column("users", "subscription_period").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::SubscriptionPeriod)
                            .string()
                            .not_null()
                            .default("yearly"),
                    )
                    .to_owned(),
            )
            .await?;
        }

        if !m.has_column("users", "subscription_expires_at").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::SubscriptionExpiresAt)
                            .timestamp_with_time_zone()
                            .null(),
                    )
                    .to_owned(),
            )
            .await?;
        }

        if !m.has_column("users", "customer_external_id").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(
                        ColumnDef::new(Users::CustomerExternalId)
                            .string()
                            .null(),
                    )
                    .to_owned(),
            )
            .await?;
        }

        Ok(())
    }

    async fn down(&self, _m: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}

#[derive(DeriveIden)]
enum Users {
    Table,
    SubscriptionPlan,
    SubscriptionStatus,
    SubscriptionPeriod,
    SubscriptionExpiresAt,
    CustomerExternalId,
}
