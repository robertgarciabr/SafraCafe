//! Painel administrativo (`/coffee`): sessão com 2FA, usuários, segurança e resumo.

mod accounts;
mod audit;
mod auth;
mod backups;
mod security;
mod summary;

use axum::http::header;
use loco_rs::prelude::*;
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter,
};
use serde::Deserialize;

use crate::models::{_entities::{admin_totp_secrets, users}, users::{ROLE_MASTER, STATUS_PENDING}};

const COFFEE_COOKIE: &str = "coffee_auth_session";
const COFFEE_PENDING_COOKIE: &str = "coffee_2fa_pending";

/// Padrões Estritos OWASP / NIST para Interfaces Administrativas:
/// - Absolute Lifetime: 2 horas (7200s)
/// - Idle Inactivity Timeout: 30 minutos (1800s)
/// - 2FA Challenge Window: 2 minutos (120s)
const ADMIN_SESSION_ABSOLUTE_LIFETIME: u64 = 7200; // 2 horas
const ADMIN_IDLE_TIMEOUT_SECONDS: i64 = 1800; // 30 minutos de inatividade
const ADMIN_2FA_CHALLENGE_TIMEOUT: u64 = 120; // 2 minutos para desafio TOTP

/// Helper para obter o usuário admin autenticado e validar Idle Timeout
async fn get_authenticated_admin(
    ctx: &AppContext,
    headers: &axum::http::HeaderMap,
) -> Option<users::Model> {
    let cookie_header = headers.get(header::COOKIE)?.to_str().ok()?;
    let token = cookie_header.split(';').find_map(|cookie| {
        let mut parts = cookie.trim().split('=');
        if parts.next()? == COFFEE_COOKIE {
            parts.next()
        } else {
            None
        }
    })?;

    let jwt_config = ctx.config.get_jwt_config().ok()?;
    let claims = loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
        .validate(token)
        .ok()?;
    if claims.claims.claims.get("step").and_then(serde_json::Value::as_str) != Some("admin_authenticated")
        || claims.claims.claims.get("role").and_then(serde_json::Value::as_str) != Some(ROLE_MASTER)
    {
        return None;
    }

    let user = users::Model::find_by_pid(&ctx.db, &claims.claims.pid)
        .await
        .ok()?;
    if !user.is_master()
        || claims.claims.claims.get("token_version").and_then(serde_json::Value::as_i64)
            != Some(user.token_version)
    {
        return None;
    }
    let totp_verified = admin_totp_secrets::Entity::find()
        .filter(admin_totp_secrets::Column::UserId.eq(user.id))
        .filter(admin_totp_secrets::Column::IsVerified.eq(true))
        .one(&ctx.db)
        .await
        .ok()?
        .is_some();
    if !totp_verified {
        return None;
    }

    // OWASP Idle Timeout: Checa se excedeu 30 minutos desde a última requisição
    let now = chrono::Utc::now();
    if let Some(last_act) = user.last_activity_at {
        let diff = now.signed_duration_since(last_act).num_seconds();
        if diff > ADMIN_IDLE_TIMEOUT_SECONDS {
            tracing::warn!(
                admin = user.email,
                idle_seconds = diff,
                "Sessão administrativa expirada por inatividade (Idle Timeout)"
            );
            return None;
        }
    }

    // Atualiza last_activity_at para estender a janela de inatividade (Sliding Idle)
    let mut active = user.clone().into_active_model();
    active.last_activity_at = ActiveValue::set(Some(now.into()));
    let _ = active.update(&ctx.db).await;

    Some(user)
}

/// Helper para pegar ID do admin durante o desafio de 2FA
fn get_pending_admin_pid(ctx: &AppContext, headers: &axum::http::HeaderMap, expected_step: &str) -> Option<String> {
    let cookie_header = headers.get(header::COOKIE)?.to_str().ok()?;
    let token = cookie_header.split(';').find_map(|cookie| {
        let mut parts = cookie.trim().split('=');
        if parts.next()? == COFFEE_PENDING_COOKIE {
            parts.next()
        } else {
            None
        }
    })?;

    let jwt_config = ctx.config.get_jwt_config().ok()?;
    let claims = loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
        .validate(token)
        .ok()?;
    if claims.claims.claims.get("step").and_then(serde_json::Value::as_str) != Some(expected_step) {
        return None;
    }

    Some(claims.claims.pid)
}

/// Corpo das ações destrutivas do painel: a palavra de confirmação (o backend a exige, não só a tela).
#[derive(Deserialize)]
pub struct ConfirmParams {
    #[serde(default)]
    pub confirmation: String,
}

/// Para onde o painel volta depois de uma ação (`?volta=usuarios|seguranca`; o padrão é o resumo).
#[derive(Debug, Default, Deserialize)]
pub struct Volta {
    #[serde(default)]
    pub volta: String,
}

impl Volta {
    pub fn destino(&self) -> &'static str {
        match self.volta.as_str() {
            "usuarios" => "/coffee/users",
            "seguranca" => "/coffee/security",
            _ => "/coffee/dashboard",
        }
    }
}

/// Momento em que o app subiu (o resumo mostra há quanto tempo está no ar).
static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

fn uptime_text() -> String {
    let s = STARTED
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs();
    format!(
        "{}d {}h {}min",
        s / 86400,
        (s % 86400) / 3600,
        (s % 3600) / 60
    )
}

/// Dados que todas as páginas do painel precisam (cabeçalho, navegação e o selo de pendentes).
async fn layout_context(
    ctx: &AppContext,
    admin: &users::Model,
    active: &str,
) -> Result<serde_json::Value> {
    let pending = users::Entity::find()
        .filter(users::Column::ApprovalStatus.eq(STATUS_PENDING))
        .count(&ctx.db)
        .await?;
    Ok(serde_json::json!({
        "admin_name": admin.name,
        "admin_email": admin.email,
        "active": active,
        "pending_count": pending,
    }))
}

/// Junta os campos de `extra` ao objeto `base`.
fn merge(mut base: serde_json::Value, extra: serde_json::Value) -> serde_json::Value {
    if let (Some(b), serde_json::Value::Object(e)) = (base.as_object_mut(), extra) {
        b.extend(e);
    }
    base
}

pub fn routes() -> Routes {
    let _ = STARTED.get_or_init(std::time::Instant::now);
    Routes::new()
        .prefix("/coffee")
        .add("/", get(auth::login_view))
        .add("/", post(auth::login_action))
        .add("/login", get(auth::login_legacy))
        .add("/setup-2fa", get(auth::setup_2fa_view))
        .add("/setup-2fa", post(auth::setup_2fa_confirm))
        .add("/verify-2fa", get(auth::verify_2fa_view))
        .add("/verify-2fa", post(auth::verify_2fa_action))
        .add("/dashboard", get(summary::dashboard_view))
        .add("/price-quotes/refresh", post(summary::refresh_market))
        .add("/users", get(accounts::users_view))
        .add("/security", get(security::security_view))
        .add("/audit", get(audit::audit_view))
        .add("/backups", get(backups::backups_view))
        .add("/backups/config", post(backups::save_backup_config))
        .add("/backups/create", post(backups::create_backup))
        .add("/backups/delete", post(backups::delete_backup))
        .add("/backups/delete-all", post(backups::delete_all_backups))
        .add("/backups/restore", post(backups::restore_backup))
        .add("/users/{id}/password", post(accounts::reset_password))
        .add("/users/{id}/approve", post(accounts::approve_user))
        .add("/users/{id}/reject", post(accounts::reject_user))
        .add("/users/{id}/suspend", post(accounts::suspend_user))
        .add("/users/{id}/unlock", post(accounts::unlock_user))
        .add("/users/{id}/plan", post(accounts::update_user_plan))
        .add("/users/{id}/delete", post(accounts::delete_user))
        .add("/honeypot/clear", post(security::clear_honeypot))
        .add("/logout", get(auth::logout))
}
