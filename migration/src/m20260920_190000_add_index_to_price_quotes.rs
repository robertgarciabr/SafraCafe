use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();

        // Cria índice composto para acelerar buscas por tipo de café e data (série temporal)
        db.execute_unprepared(
            "CREATE INDEX IF NOT EXISTS idx_price_quotes_type_date ON price_quotes (coffee_type, date)",
        )
        .await?;

        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();
        db.execute_unprepared("DROP INDEX IF EXISTS idx_price_quotes_type_date")
            .await?;
        Ok(())
    }
}
