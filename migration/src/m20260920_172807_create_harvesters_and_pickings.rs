use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();

        // 1. Tabela de Trabalhadores / Apanhadores vinculada ao Produtor (users)
        db.execute_unprepared(
            "CREATE TABLE IF NOT EXISTS harvesters (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id     INTEGER NOT NULL REFERENCES users(id),
                name        TEXT    NOT NULL,
                document    TEXT,
                daily_rate  REAL,
                active      INTEGER NOT NULL DEFAULT 1,
                created_at  DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at  DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
        )
        .await?;

        // 2. Tabela de Apontamentos Diários de Panha (latas/medidas colhidas)
        db.execute_unprepared(
            "CREATE TABLE IF NOT EXISTS harvest_pickings (
                id            INTEGER PRIMARY KEY AUTOINCREMENT,
                harvester_id  INTEGER NOT NULL REFERENCES harvesters(id),
                harvest_id    INTEGER NOT NULL REFERENCES harvests(id),
                date          DATE    NOT NULL,
                volume_units  REAL    NOT NULL,
                unit_price    REAL    NOT NULL,
                advances      REAL    NOT NULL DEFAULT 0.0,
                total_due     REAL    NOT NULL,
                paid          INTEGER NOT NULL DEFAULT 0,
                created_at    DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at    DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
        )
        .await?;

        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();
        db.execute_unprepared("DROP TABLE IF EXISTS harvest_pickings")
            .await?;
        db.execute_unprepared("DROP TABLE IF EXISTS harvesters")
            .await?;
        Ok(())
    }
}
