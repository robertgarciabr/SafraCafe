use loco_rs::cli;
use migration::Migrator;
use safracafe::app::App;

#[tokio::main]
async fn main() -> loco_rs::Result<()> {
    // Restauração de backup marcada pelo painel: troca o arquivo do banco ANTES de ele ser aberto.
    safracafe::backups::apply_pending_restore();
    cli::main::<App, Migrator>().await
}
