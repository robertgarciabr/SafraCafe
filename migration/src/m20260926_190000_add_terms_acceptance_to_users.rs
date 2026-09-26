use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

// Aceite da Política de Privacidade e dos Termos de Uso no primeiro login do produtor: guarda só a data e a
// versão dos textos aceitos (sem IP). Usuários existentes ficam com NULL e aceitam no próximo login.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        if !m.has_column("users", "terms_accepted_at").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(ColumnDef::new(Users::TermsAcceptedAt).timestamp_with_time_zone().null())
                    .to_owned(),
            )
            .await?;
        }
        if !m.has_column("users", "terms_version").await? {
            m.alter_table(
                Table::alter()
                    .table(Users::Table)
                    .add_column(ColumnDef::new(Users::TermsVersion).string().null())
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
    TermsAcceptedAt,
    TermsVersion,
}
