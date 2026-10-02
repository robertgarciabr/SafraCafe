#![allow(elided_lifetimes_in_paths)]
#![allow(clippy::wildcard_imports)]
pub use sea_orm_migration::prelude::*;
mod m20220101_000001_users;

mod m20260919_193707_farms;
mod m20260919_194248_plots;
mod m20260919_200403_harvests;
mod m20260919_200536_costs;
mod m20260919_200701_buyers;
mod m20260919_200819_price_quotes;
mod m20260919_201114_sales;
mod m20260920_130800_add_auth_security_features;
mod m20260920_152445_make_costs_plot_id_optional;
mod m20260920_172807_create_harvesters_and_pickings;
mod m20260920_174048_create_batch_traces;
mod m20260920_181153_add_crop_stage_and_safra_to_costs;
mod m20260920_190000_add_index_to_price_quotes;
mod m20260922_031000_add_user_approval_and_admin_totp;
mod m20260922_093000_add_subscription_columns;
mod m20260924_035006_add_user_id_to_buyers;
mod m20260925_125123_admin_access_attempts;
mod m20260926_120000_drop_unused_user_columns;
mod m20260926_190000_add_terms_acceptance_to_users;
mod m20260926_200000_create_admin_audit_log;
mod m20260927_202136_backup_settings;
mod m20260927_204053_add_last_run_at_to_backup_settings;
mod m20260928_000001_sync_receipts;
mod m20260930_000001_add_ownership_indexes;
mod m20261002_000001_use_cccv_market_quotes;
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20220101_000001_users::Migration),
            Box::new(m20260919_193707_farms::Migration),
            Box::new(m20260919_194248_plots::Migration),
            Box::new(m20260919_200403_harvests::Migration),
            Box::new(m20260919_200536_costs::Migration),
            Box::new(m20260919_200701_buyers::Migration),
            Box::new(m20260919_200819_price_quotes::Migration),
            Box::new(m20260919_201114_sales::Migration),
            Box::new(m20260920_130800_add_auth_security_features::Migration),
            Box::new(m20260920_152445_make_costs_plot_id_optional::Migration),
            Box::new(m20260920_172807_create_harvesters_and_pickings::Migration),
            Box::new(m20260920_174048_create_batch_traces::Migration),
            Box::new(m20260920_181153_add_crop_stage_and_safra_to_costs::Migration),
            Box::new(m20260920_190000_add_index_to_price_quotes::Migration),
            Box::new(m20260922_031000_add_user_approval_and_admin_totp::Migration),
            Box::new(m20260922_093000_add_subscription_columns::Migration),
            Box::new(m20260924_035006_add_user_id_to_buyers::Migration),
            Box::new(m20260925_125123_admin_access_attempts::Migration),
            Box::new(m20260926_120000_drop_unused_user_columns::Migration),
            Box::new(m20260926_190000_add_terms_acceptance_to_users::Migration),
            Box::new(m20260926_200000_create_admin_audit_log::Migration),
            Box::new(m20260927_202136_backup_settings::Migration),
            Box::new(m20260927_204053_add_last_run_at_to_backup_settings::Migration),
            Box::new(m20260928_000001_sync_receipts::Migration),
            Box::new(m20260930_000001_add_ownership_indexes::Migration),
            Box::new(m20261002_000001_use_cccv_market_quotes::Migration),
            // inject-above (do not remove this comment)
        ]
    }
}
