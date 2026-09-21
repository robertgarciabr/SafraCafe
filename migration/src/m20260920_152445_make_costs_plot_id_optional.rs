use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// SQLite não suporta ALTER COLUMN, então recriamos a tabela com plot_id nullable.
/// Dados existentes são preservados via INSERT INTO ... SELECT.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();

        // 1. Cria tabela temporária com plot_id nullable
        db.execute_unprepared(
            "CREATE TABLE IF NOT EXISTS costs_new (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                category    TEXT    NOT NULL,
                amount      REAL    NOT NULL,
                date        DATE    NOT NULL,
                description TEXT,
                farm_id     INTEGER NOT NULL REFERENCES farms(id),
                plot_id     INTEGER REFERENCES plots(id),
                created_at  DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at  DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
        )
        .await?;

        // 2. Se a tabela costs já existir, copia dados existentes (plot_id = 0 vira NULL para custos globais migrados) e a remove
        let table_exists = m.has_table("costs").await?;

        if table_exists {
            db.execute_unprepared(
                "INSERT INTO costs_new (id, category, amount, date, description, farm_id, plot_id, created_at, updated_at)
                 SELECT id, category, amount, date, description, farm_id,
                        CASE WHEN plot_id = 0 THEN NULL ELSE plot_id END,
                        created_at, updated_at
                 FROM costs",
            )
            .await?;

            db.execute_unprepared("DROP TABLE costs").await?;
            db.execute_unprepared("ALTER TABLE costs_new RENAME TO costs")
                .await?;
        } else {
            // Se costs não existia ou já foi dropada, apenas renomeia costs_new para costs
            db.execute_unprepared("ALTER TABLE costs_new RENAME TO costs")
                .await?;
        }

        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();

        // Reverte: recria costs com plot_id NOT NULL (usando 0 como placeholder)
        db.execute_unprepared(
            "CREATE TABLE IF NOT EXISTS costs_old (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                category    TEXT    NOT NULL,
                amount      REAL    NOT NULL,
                date        DATE    NOT NULL,
                description TEXT,
                farm_id     INTEGER NOT NULL REFERENCES farms(id),
                plot_id     INTEGER NOT NULL DEFAULT 0 REFERENCES plots(id),
                created_at  DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at  DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
        )
        .await?;

        db.execute_unprepared(
            "INSERT INTO costs_old SELECT id, category, amount, date, description, farm_id,
                    COALESCE(plot_id, 0), created_at, updated_at FROM costs",
        )
        .await?;

        db.execute_unprepared("DROP TABLE costs").await?;
        db.execute_unprepared("ALTER TABLE costs_old RENAME TO costs")
            .await?;

        Ok(())
    }
}
