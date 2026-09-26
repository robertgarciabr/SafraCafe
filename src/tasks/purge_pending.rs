use loco_rs::prelude::*;

use crate::models::users;

/// Prazo padrão (dias) para um pedido de cadastro ficar pendente antes de ser apagado.
const DEFAULT_DAYS: i64 = 30;

pub struct PurgePending;
#[async_trait]
impl Task for PurgePending {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "users:purge_pending".to_string(),
            detail: "Apaga cadastros PENDENTES criados há mais de N dias (padrão 30). Nunca toca em aprovados ou suspensos.\nUsage:\nsafracafe task users:purge_pending days:30".to_string(),
        }
    }
    async fn run(&self, app_context: &AppContext, vars: &task::Vars) -> Result<()> {
        let days = match vars.cli_arg("days") {
            Ok(v) => v
                .parse::<i64>()
                .ok()
                .filter(|d| *d >= 1)
                .ok_or_else(|| Error::string("days must be an integer >= 1"))?,
            Err(_) => DEFAULT_DAYS,
        };

        let removed = users::Model::purge_pending_older_than(&app_context.db, days).await?;
        tracing::info!(days, removed, "Cadastros pendentes antigos apagados");
        println!(
            "purge_pending: {removed} cadastro(s) pendente(s) com mais de {days} dias apagado(s)"
        );
        Ok(())
    }
}
