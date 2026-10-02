use loco_rs::prelude::*;

use crate::workers::fetch_quotes::Worker;

pub struct QuotesSync;

#[async_trait]
impl Task for QuotesSync {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "quotes:sync".to_string(),
            detail: "Atualiza as cotações CCCV publicadas; days:365 reprocessa os dias disponíveis nas fontes."
                .to_string(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        let days = match vars.cli_arg("days") {
            Ok(value) => value
                .parse::<i64>()
                .ok()
                .filter(|days| (1..=365).contains(days))
                .ok_or_else(|| Error::string("days deve estar entre 1 e 365"))?,
            Err(_) => 0,
        };
        if days == 0 {
            let quote = Worker::execute_fetch_and_store(ctx).await?;
            tracing::info!(date = %quote.date, "Cotação de mercado atualizada");
        } else {
            let (scanned, saved) = Worker::backfill_history(ctx, days).await?;
            tracing::info!(scanned, saved, "Histórico de mercado sincronizado");
            println!("Pregões consultados: {scanned}; cotações novas ou corrigidas: {saved}");
        }
        Ok(())
    }
}
