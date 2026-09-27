//! Trilha de auditoria do painel: quem (admin) fez o quê, sobre qual alvo e quando, com filtro por data
//! (única ou intervalo), usuário (nome/e-mail do admin ou do alvo) e tipo de ação, tudo aplicado no
//! backend (a consulta ao banco), não só escondido na tela.

use std::collections::HashMap;

use axum::{
    extract::{Query, State},
    response::{IntoResponse, Redirect, Response},
};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use serde::{Deserialize, Serialize};

use super::{get_authenticated_admin, layout_context, merge};
use crate::models::{_entities::users, admin_audit_log};

/// Máximo de linhas trazidas do banco antes do filtro por usuário (cruza com nome/e-mail de outra
/// tabela, então é feito em memória). Alto o bastante para não esconder resultados em uso normal.
const MAX_ROWS: u64 = 5000;
/// Quantas linhas aparecem na tela por vez.
const PAGE_SIZE: usize = 100;

/// (código gravado, texto mostrado) — também alimenta o filtro de tipo de ocorrência.
const ACTIONS: [(&str, &str); 12] = [
    ("approve", "Aprovou ou reativou o acesso"),
    ("reject", "Recusou o usuário (suspenso)"),
    ("reject_pending", "Recusou e apagou um cadastro pendente"),
    ("suspend", "Suspendeu o acesso"),
    ("unlock", "Desbloqueou a conta"),
    ("plan", "Trocou o plano"),
    ("password_reset", "Redefiniu a senha"),
    ("delete_user", "Excluiu o usuário e os dados"),
    ("honeypot_clear", "Limpou o log do honeypot"),
    ("backup_create", "Criou um backup do banco"),
    ("backup_delete", "Apagou um backup do banco"),
    ("backup_delete_all", "Apagou todos os backups do banco"),
];

fn label(action: &str) -> &str {
    ACTIONS.iter().find(|(codigo, _)| *codigo == action).map_or(action, |(_, texto)| *texto)
}

#[derive(Serialize)]
struct AuditRow {
    when: String,
    admin: String,
    action: String,
    target: String,
    detail: String,
}

#[derive(Serialize)]
struct ActionOption {
    code: String,
    label: String,
}

/// Filtros da página (todos opcionais; vêm da query string). Todos os que forem informados valem em
/// conjunto (E lógico), nunca OU.
#[derive(Debug, Default, Deserialize)]
pub struct AuditFilter {
    /// Data única (`AAAA-MM-DD`); se informada, vale como intervalo de 1 dia (ignora `date_from`/`date_to`).
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub date_from: String,
    #[serde(default)]
    pub date_to: String,
    /// Código de ação (um dos valores em `ACTIONS`), ou vazio para todas.
    #[serde(default)]
    pub action: String,
    /// Nome ou e-mail: procurado no admin que agiu e no usuário alvo.
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub page: usize,
}

/// Início do dia (00:00 em Brasília) convertido para UTC, para comparar com `created_at`.
fn day_start_utc(br: &chrono::FixedOffset, date: &str) -> Option<DateTime<Utc>> {
    let d = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let local = br.from_local_datetime(&d.and_hms_opt(0, 0, 0)?).single()?;
    Some(local.with_timezone(&Utc))
}

/// GET /coffee/audit
pub async fn audit_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    Query(f): Query<AuditFilter>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    let br = chrono::FixedOffset::west_opt(3 * 3600).expect("UTC-3 válido");

    let (de, ate) = if !f.date.trim().is_empty() { (f.date.trim(), f.date.trim()) } else { (f.date_from.trim(), f.date_to.trim()) };
    let inicio = (!de.is_empty()).then(|| day_start_utc(&br, de)).flatten();
    let fim = (!ate.is_empty()).then(|| day_start_utc(&br, ate).map(|d| d + chrono::Duration::days(1))).flatten();

    let mut query = admin_audit_log::Entity::find();
    if let Some(i) = inicio {
        query = query.filter(admin_audit_log::Column::CreatedAt.gte(i));
    }
    if let Some(fi) = fim {
        query = query.filter(admin_audit_log::Column::CreatedAt.lt(fi));
    }
    if !f.action.trim().is_empty() {
        query = query.filter(admin_audit_log::Column::Action.eq(f.action.trim()));
    }
    let rows = query.order_by_desc(admin_audit_log::Column::Id).limit(MAX_ROWS).all(&ctx.db).await?;

    // Nomes/e-mails de todo mundo que pode ser citado (quem agiu ou o alvo), para exibir e para buscar por usuário.
    let mut ids: Vec<i64> = rows.iter().map(|r| r.admin_id).collect();
    ids.extend(rows.iter().filter_map(|r| r.target.as_deref().and_then(|t| t.rsplit('#').next()).and_then(|n| n.parse::<i64>().ok())));
    ids.sort_unstable();
    ids.dedup();
    let pessoas: HashMap<i64, (String, String)> = if ids.is_empty() {
        HashMap::new()
    } else {
        users::Entity::find()
            .filter(users::Column::Id.is_in(ids))
            .all(&ctx.db)
            .await?
            .into_iter()
            .map(|u| (u.id, (u.name, u.email)))
            .collect()
    };
    let nome_de = |id: i64| pessoas.get(&id).map(|(n, _)| n.clone());
    let bate_usuario = |id: i64, termo: &str| pessoas.get(&id).is_some_and(|(n, e)| n.to_lowercase().contains(termo) || e.to_lowercase().contains(termo));

    let termo = f.user.trim().to_lowercase();
    let filtradas: Vec<_> = rows
        .into_iter()
        .filter(|r| {
            if termo.is_empty() {
                return true;
            }
            let alvo_id = r.target.as_deref().and_then(|t| t.rsplit('#').next()).and_then(|n| n.parse::<i64>().ok());
            bate_usuario(r.admin_id, &termo) || alvo_id.is_some_and(|id| bate_usuario(id, &termo))
        })
        .collect();

    let total = filtradas.len();
    let pagina = f.page.max(1);
    let paginas = total.div_ceil(PAGE_SIZE).max(1);
    let inicio_pg = (pagina - 1) * PAGE_SIZE;

    let linhas: Vec<AuditRow> = filtradas
        .into_iter()
        .skip(inicio_pg)
        .take(PAGE_SIZE)
        .map(|r| {
            let alvo_id = r.target.as_deref().and_then(|t| t.rsplit('#').next()).and_then(|n| n.parse::<i64>().ok());
            let target = match (alvo_id, r.target.clone()) {
                (Some(id), Some(bruto)) => nome_de(id).map_or(bruto.clone(), |nome| format!("{bruto} ({nome})")),
                (_, Some(bruto)) => bruto,
                (_, None) => "—".to_string(),
            };
            AuditRow {
                when: r.created_at.with_timezone(&br).format("%d/%m/%Y %H:%M:%S").to_string(),
                admin: nome_de(r.admin_id).unwrap_or_else(|| format!("admin #{}", r.admin_id)),
                action: label(&r.action).to_string(),
                target,
                detail: r.detail.unwrap_or_else(|| "—".to_string()),
            }
        })
        .collect();

    let acoes: Vec<ActionOption> = ACTIONS.iter().map(|(c, l)| ActionOption { code: (*c).to_string(), label: (*l).to_string() }).collect();
    let base = layout_context(&ctx, &admin, "auditoria").await?;
    format::render().view(
        &v,
        "admin/audit.html",
        merge(
            base,
            serde_json::json!({
                "rows": linhas,
                "total": total,
                "page": pagina,
                "pages": paginas,
                "actions": acoes,
                "f_date": f.date,
                "f_date_from": f.date_from,
                "f_date_to": f.date_to,
                "f_action": f.action,
                "f_user": f.user,
            }),
        ),
    )
}
