use chrono::Utc;
use loco_rs::prelude::*;

use crate::models::{deleted_accounts, users};

pub struct ReapplyDeletions;
#[async_trait]
impl Task for ReapplyDeletions {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "users:reapply_deletions".to_string(),
            detail: "Depois de restaurar um backup do banco: apaga de novo as contas que os titulares apagaram nos últimos 14 dias (lidas do arquivo de contas apagadas). Nunca apaga a conta mestre.\nUsage:\nsafracafe task users:reapply_deletions".to_string(),
        }
    }
    async fn run(&self, app_context: &AppContext, _vars: &task::Vars) -> Result<()> {
        let path = deleted_accounts::default_path();
        let now = Utc::now();
        let pids = deleted_accounts::recent(&path, now, deleted_accounts::RETENTION_DAYS)
            .map_err(|e| Error::string(&format!("não foi possível ler {}: {e}", path.display())))?;

        let mut removed = 0_u64;
        for pid in &pids {
            let Ok(user) = users::Model::find_by_pid(&app_context.db, &pid.to_string()).await
            else {
                continue; // já não existe: nada a fazer
            };
            if user.is_master() {
                tracing::warn!(user_id = user.id, "Conta mestre ignorada na reaplicação");
                continue;
            }
            user.delete_with_data(&app_context.db).await?;
            tracing::info!(
                user_id = user.id,
                "Conta apagada de novo após restauração de backup"
            );
            removed += 1;
        }

        let pruned = deleted_accounts::prune(&path, now, deleted_accounts::RETENTION_DAYS)
            .map_err(|e| {
                Error::string(&format!("não foi possível limpar {}: {e}", path.display()))
            })?;
        println!(
            "reapply_deletions: {removed} conta(s) apagada(s) de novo; {pruned} anotação(ões) antiga(s) descartada(s)"
        );
        Ok(())
    }
}
