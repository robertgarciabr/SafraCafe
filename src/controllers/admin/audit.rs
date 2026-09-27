//! Trilha de auditoria do painel: quem (admin) fez o quê, sobre qual alvo e quando.

use std::collections::HashMap;

use axum::{
    extract::State,
    response::{IntoResponse, Redirect, Response},
};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde::Serialize;

use super::{get_authenticated_admin, layout_context, merge};
use crate::models::{_entities::users, admin_audit_log};

const SHOWN: u64 = 200;

#[derive(Serialize)]
struct AuditRow {
    when: String,
    admin: String,
    action: String,
    target: String,
    detail: String,
}

/// Texto mostrado para cada código de ação gravado na trilha.
fn label(action: &str) -> &str {
    match action {
        "approve" => "Aprovou ou reativou o acesso",
        "reject" => "Recusou o usuário (suspenso)",
        "reject_pending" => "Recusou e apagou um cadastro pendente",
        "suspend" => "Suspendeu o acesso",
        "unlock" => "Desbloqueou a conta",
        "plan" => "Trocou o plano",
        "password_reset" => "Redefiniu a senha",
        "delete_user" => "Excluiu o usuário e os dados",
        "honeypot_clear" => "Limpou o log do honeypot",
        "backup_create" => "Criou um backup do banco",
        "backup_delete" => "Apagou um backup do banco",
        "backup_delete_all" => "Apagou todos os backups do banco",
        "backup_restore" => "Pediu a restauração de um backup",
        outro => outro,
    }
}

/// GET /coffee/audit
pub async fn audit_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    let rows = admin_audit_log::Model::latest(&ctx.db, SHOWN).await?;
    let ids: Vec<i64> = rows.iter().map(|r| r.admin_id).collect();
    let nomes: HashMap<i64, String> = if ids.is_empty() {
        HashMap::new()
    } else {
        users::Entity::find()
            .filter(users::Column::Id.is_in(ids))
            .all(&ctx.db)
            .await?
            .into_iter()
            .map(|u| (u.id, u.name))
            .collect()
    };
    let br = chrono::FixedOffset::west_opt(3 * 3600).expect("UTC-3 válido");
    let linhas: Vec<AuditRow> = rows
        .into_iter()
        .map(|r| AuditRow {
            when: r.created_at.with_timezone(&br).format("%d/%m/%Y %H:%M:%S").to_string(),
            admin: nomes.get(&r.admin_id).cloned().unwrap_or_else(|| format!("admin #{}", r.admin_id)),
            action: label(&r.action).to_string(),
            target: r.target.unwrap_or_else(|| "—".to_string()),
            detail: r.detail.unwrap_or_else(|| "—".to_string()),
        })
        .collect();
    let base = layout_context(&ctx, &admin, "auditoria").await?;
    format::render().view(&v, "admin/audit.html", merge(base, serde_json::json!({ "rows": linhas, "shown": SHOWN })))
}
