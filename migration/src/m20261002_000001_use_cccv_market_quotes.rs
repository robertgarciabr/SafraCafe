use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();
        // Remove somente cotações coletadas pelo antigo comprador global de mercado.
        // Cotações particulares, ligadas a compradores do usuário, não são alteradas.
        db.execute_unprepared(
            "DELETE FROM price_quotes WHERE buyer_id IN (
                SELECT id FROM buyers WHERE user_id IS NULL
                AND name = 'Mercado Regional ES (Cooabriel / CCCV)'
            ) AND (coffee_type <> 'Conilon Tipo 7/8 (Espírito Santo)'
                OR source <> 'CCCV — mercado físico do ES')",
        )
        .await?;
        db.execute_unprepared(
            "UPDATE buyers SET name = 'Mercado físico ES (CCCV)'
             WHERE user_id IS NULL AND name = 'Mercado Regional ES (Cooabriel / CCCV)'",
        )
        .await?;
        Ok(())
    }

    async fn down(&self, _m: &SchemaManager) -> Result<(), DbErr> {
        // Dados removidos a pedido do proprietário não podem ser recriados.
        Ok(())
    }
}
