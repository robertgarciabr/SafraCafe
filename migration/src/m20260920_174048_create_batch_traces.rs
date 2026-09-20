use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();

        db.execute_unprepared(
            "CREATE TABLE IF NOT EXISTS batch_traces (
                id             INTEGER PRIMARY KEY AUTOINCREMENT,
                harvest_id     INTEGER NOT NULL REFERENCES harvests(id),
                public_code    TEXT    NOT NULL UNIQUE,
                batch_name     TEXT    NOT NULL,
                altitude       INTEGER,
                process_type   TEXT    NOT NULL DEFAULT 'Natural',
                sca_score      REAL,
                sensory_notes  TEXT,
                is_public      INTEGER NOT NULL DEFAULT 1,
                created_at     DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at     DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
            )",
        )
        .await?;

        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();
        db.execute_unprepared("DROP TABLE IF EXISTS batch_traces")
            .await?;
        Ok(())
    }
}
