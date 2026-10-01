use async_trait::async_trait;
use loco_rs::{
    app::{AppContext, Hooks, Initializer},
    bgworker::{BackgroundWorker, Queue},
    boot::{create_app, BootResult, StartMode},
    config::Config,
    controller::AppRoutes,
    db::{self, truncate_table},
    environment::Environment,
    task::Tasks,
    Result,
};
use migration::Migrator;
use std::path::Path;

#[allow(unused_imports)]
use crate::{
    controllers, initializers,
    models::_entities::{
        admin_access_attempts, admin_audit_log, admin_totp_secrets, batch_traces, buyers, costs,
        farms, harvest_pickings, harvesters, harvests, plots, price_quotes, refresh_tokens, sales,
        sync_receipts, users,
    },
    tasks,
};

pub struct App;
#[async_trait]
impl Hooks for App {
    fn app_name() -> &'static str {
        env!("CARGO_CRATE_NAME")
    }

    fn app_version() -> String {
        format!(
            "{} ({})",
            env!("CARGO_PKG_VERSION"),
            option_env!("BUILD_SHA")
                .or(option_env!("GITHUB_SHA"))
                .unwrap_or("dev")
        )
    }

    async fn boot(
        mode: StartMode,
        environment: &Environment,
        config: Config,
    ) -> Result<BootResult> {
        create_app::<Self, Migrator>(mode, environment, config).await
    }

    async fn initializers(_ctx: &AppContext) -> Result<Vec<Box<dyn Initializer>>> {
        Ok(vec![Box::new(
            initializers::view_engine::ViewEngineInitializer,
        )])
    }

    /// Depois das migrations e antes de servir: se uma restauração de backup acabou de ser aplicada, apaga de novo as
    /// contas que os titulares já tinham apagado (LGPD).
    async fn before_run(ctx: &AppContext) -> Result<()> {
        crate::controllers::qa::marcar_inicio();
        crate::backups::finish_restore(&ctx.db, &ctx.config.database.uri).await?;
        if ctx.environment != Environment::Test {
            crate::backups::spawn_scheduler(ctx.db.clone());
            crate::models::users::Model::spawn_purge_scheduler(ctx.db.clone());
        }
        Ok(())
    }

    fn routes(_ctx: &AppContext) -> AppRoutes {
        AppRoutes::with_default_routes() // controller routes below
            .add_route(controllers::dashboard::routes())
            .add_route(controllers::frontend_auth::routes())
            .add_route(controllers::farms::routes())
            .add_route(controllers::buyers::routes())
            .add_route(controllers::sales::routes())
            .add_route(controllers::costs::routes())
            .add_route(controllers::harvests::routes())
            .add_route(controllers::harvests::api_routes())
            .add_route(controllers::plots::routes())
            .add_route(controllers::pickings::routes())
            .add_route(controllers::reports::routes())
            .add_route(controllers::traces::routes())
            .add_route(controllers::sync::routes())
            .add_route(controllers::agronomy::routes())
            .add_route(controllers::weather::routes())
            .add_route(controllers::auth::routes())
            .add_route(controllers::admin::routes())
            .add_route(controllers::qa::routes())
    }
    async fn connect_workers(ctx: &AppContext, queue: &Queue) -> Result<()> {
        queue
            .register(crate::workers::fetch_quotes::Worker::build(ctx))
            .await?;
        Ok(())
    }

    #[allow(unused_variables)]
    fn register_tasks(tasks: &mut Tasks) {
        // tasks-inject (do not remove)
        tasks.register(tasks::purge_pending::PurgePending);
        tasks.register(tasks::reapply_deletions::ReapplyDeletions);
        tasks.register(tasks::quotes_sync::QuotesSync);
    }
    async fn truncate(ctx: &AppContext) -> Result<()> {
        truncate_table(&ctx.db, batch_traces::Entity).await?;
        truncate_table(&ctx.db, harvest_pickings::Entity).await?;
        truncate_table(&ctx.db, harvesters::Entity).await?;
        truncate_table(&ctx.db, sales::Entity).await?;
        truncate_table(&ctx.db, sync_receipts::Entity).await?;
        truncate_table(&ctx.db, price_quotes::Entity).await?;
        truncate_table(&ctx.db, buyers::Entity).await?;
        truncate_table(&ctx.db, harvests::Entity).await?;
        truncate_table(&ctx.db, costs::Entity).await?;
        truncate_table(&ctx.db, plots::Entity).await?;
        truncate_table(&ctx.db, farms::Entity).await?;
        truncate_table(&ctx.db, admin_access_attempts::Entity).await?;
        truncate_table(&ctx.db, admin_audit_log::Entity).await?;
        truncate_table(&ctx.db, admin_totp_secrets::Entity).await?;
        truncate_table(&ctx.db, refresh_tokens::Entity).await?;
        truncate_table(&ctx.db, users::Entity).await?;
        Ok(())
    }
    async fn seed(ctx: &AppContext, base: &Path) -> Result<()> {
        db::seed::<users::ActiveModel>(&ctx.db, &base.join("users.yaml").display().to_string())
            .await?;
        Ok(())
    }
}
