mod account_deletion;
mod admin_backups;
mod admin_audit_filters;
mod admin_login;
mod admin_manage;
mod admin_dashboard_quotes;
mod admin_panel;
mod admin_price_quotes_refresh;
mod admin_reject;
mod auth;
mod crawler;
mod export_data;
mod honeypot;
mod prepare_data;
mod privacy_notice;
pub mod security_auth;
pub mod security_idor;
mod terms_acceptance;
mod uncovered_routes;
mod vendor_libs;

async fn admin_session_token(ctx: &loco_rs::app::AppContext, admin: &safracafe::models::users::Model) -> String {
    use safracafe::models::_entities::admin_totp_secrets;
    use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};

    if admin_totp_secrets::Entity::find()
        .filter(admin_totp_secrets::Column::UserId.eq(admin.id))
        .one(&ctx.db)
        .await
        .unwrap()
        .is_none()
    {
        admin_totp_secrets::ActiveModel {
            user_id: Set(admin.id),
            secret_base32: Set("JBSWY3DPEHPK3PXP".to_string()),
            is_verified: Set(true),
            ..Default::default()
        }
        .insert(&ctx.db)
        .await
        .unwrap();
    }
    let mut claims = serde_json::Map::new();
    claims.insert("step".into(), "admin_authenticated".into());
    claims.insert("role".into(), safracafe::models::users::ROLE_MASTER.into());
    claims.insert("token_version".into(), admin.token_version.into());
    let jwt = ctx.config.get_jwt_config().unwrap();
    loco_rs::auth::jwt::JWT::new(&jwt.secret)
        .generate_token(3600, admin.pid.to_string(), claims)
        .unwrap()
}
