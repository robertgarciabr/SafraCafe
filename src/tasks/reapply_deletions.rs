use loco_rs::prelude::*;

use crate::models::deleted_accounts;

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
        let (removed, pruned) = deleted_accounts::reapply_all(&app_context.db).await?;
        println!(
            "reapply_deletions: {removed} conta(s) apagada(s) de novo; {pruned} anotação(ões) antiga(s) descartada(s)"
        );
        Ok(())
    }
}
