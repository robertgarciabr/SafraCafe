use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Isola `buyers` por produtor: a tabela nasceu sem `user_id` (compartilhada
/// entre todos os produtores, ao contrário de todo o resto do sistema).
/// `user_id` é NULLABLE de propósito: NULL representa um comprador de
/// referência do sistema (ex.: o "Mercado Regional ES" que o worker
/// `FetchQuotes` cria automaticamente para ancorar `price_quotes` — dado
/// de mercado compartilhado, não pertence a nenhum produtor). Um valor
/// preenchido representa um comprador privado, visível e editável só pelo
/// produtor dono. Recria a tabela em vez de ALTER porque SQLite não
/// suporta ALTER COLUMN. Não há dado de produção vinculável a preservar
/// (nenhuma venda referenciava um comprador antes desta migration).
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();

        db.execute_unprepared("DROP TABLE IF EXISTS buyers").await?;

        db.execute_unprepared(
            "CREATE TABLE buyers (
                id           INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id      INTEGER REFERENCES users(id),
                name         TEXT    NOT NULL,
                buyer_type   TEXT    NOT NULL,
                contact      TEXT,
                municipality TEXT,
                created_at   DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at   DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
        )
        .await?;

        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();

        db.execute_unprepared("DROP TABLE IF EXISTS buyers").await?;

        db.execute_unprepared(
            "CREATE TABLE buyers (
                id           INTEGER PRIMARY KEY AUTOINCREMENT,
                name         TEXT NOT NULL,
                buyer_type   TEXT NOT NULL,
                contact      TEXT,
                municipality TEXT,
                created_at   DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at   DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
        )
        .await?;

        Ok(())
    }
}
