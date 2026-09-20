use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();

        // Adiciona crop_stage (Etapa do Ciclo: Preparo, Plantio, Manejo, Colheita, Secagem, Comercialização)
        db.execute_unprepared(
            "ALTER TABLE costs ADD COLUMN crop_stage TEXT NOT NULL DEFAULT 'Manejo'",
        )
        .await?;

        // Adiciona crop_year (Safra de Referência, ex: '2024/2025' ou '2024')
        db.execute_unprepared(
            "ALTER TABLE costs ADD COLUMN crop_year TEXT NOT NULL DEFAULT '2024'",
        )
        .await?;

        // Adiciona cost_type (Tipo de Custo: Insumos, Mão de Obra, Combustível/Energia, Serviços, Impostos/Taxas)
        db.execute_unprepared(
            "ALTER TABLE costs ADD COLUMN cost_type TEXT NOT NULL DEFAULT 'Insumos'",
        )
        .await?;

        Ok(())
    }

    async fn down(&self, _m: &SchemaManager) -> Result<(), DbErr> {
        // SQLite não suporta DROP COLUMN em versões legadas de forma direta e sem impacto; mantemos no-op
        Ok(())
    }
}
