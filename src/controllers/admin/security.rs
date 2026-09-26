use axum::{
    extract::{Form, State},
    response::{IntoResponse, Redirect, Response},
};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::EntityTrait;
use serde::Serialize;

use super::{get_authenticated_admin, layout_context, merge, ConfirmParams};
use crate::models::_entities::users;
use crate::models::admin_access_attempts::{self as attempts, looks_automated};
use crate::models::admin_audit_log;

#[derive(Serialize)]
pub struct SecurityIncidentView {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub failed_attempts: i64,
    pub is_locked: bool,
    pub locked_until: String,
}

#[derive(Serialize)]
pub struct HoneypotAttemptView {
    pub when: String,
    pub ip: String,
    pub ip_source: String,
    pub country: String,
    pub method: String,
    pub path: String,
    pub query: String,
    pub user_agent: String,
    pub automated: bool,
    pub referer: String,
    pub accept_language: String,
    pub cf_ray: String,
    pub host: String,
    pub forwarded_for: String,
}

#[derive(Serialize)]
pub struct HoneypotIpView {
    pub ip: String,
    pub country: String,
    pub total: usize,
    pub first_seen: String,
    pub last_seen: String,
    pub distinct_paths: usize,
    pub methods: String,
    pub user_agent: String,
    pub automated: bool,
}

pub(super) const HONEYPOT_TOP_IPS: usize = 15;
pub(super) const HONEYPOT_RECENT: usize = 100;

/// Monta os dados da seção "Tentativas em /admin" (horário de Brasília, UTC-3).
/// `rows` vem da mais nova para a mais antiga.
pub(super) fn honeypot_context(rows: &[attempts::Model]) -> serde_json::Value {
    use std::collections::{BTreeSet, HashMap, HashSet};

    let br = chrono::FixedOffset::west_opt(3 * 3600).expect("offset UTC-3 válido");
    let fmt = |d: &sea_orm::prelude::DateTimeWithTimeZone| {
        d.with_timezone(&br).format("%d/%m/%Y %H:%M:%S").to_string()
    };
    let dash = |o: &Option<String>| o.clone().unwrap_or_else(|| "—".to_string());
    let now = chrono::Utc::now();
    let last_24h = rows
        .iter()
        .filter(|r| now.signed_duration_since(r.created_at).num_hours() < 24)
        .count();

    struct Acc<'a> {
        total: usize,
        newest: sea_orm::prelude::DateTimeWithTimeZone,
        first_seen: String,
        last_seen: String,
        country: Option<String>,
        user_agent: Option<String>,
        paths: HashSet<&'a str>,
        methods: BTreeSet<&'a str>,
    }
    let mut by_ip: HashMap<&str, Acc> = HashMap::new();
    for r in rows {
        let acc = by_ip.entry(r.ip.as_str()).or_insert_with(|| Acc {
            total: 0,
            newest: r.created_at,
            first_seen: String::new(),
            last_seen: fmt(&r.created_at),
            country: r.country.clone(),
            user_agent: r.user_agent.clone(),
            paths: HashSet::new(),
            methods: BTreeSet::new(),
        });
        acc.total += 1;
        acc.first_seen = fmt(&r.created_at); // percorre do mais novo ao mais antigo: o último vale
        acc.paths.insert(r.path.as_str());
        acc.methods.insert(r.method.as_str());
    }

    let mut ips: Vec<(&str, Acc)> = by_ip.into_iter().collect();
    ips.sort_by(|a, b| b.1.total.cmp(&a.1.total).then(b.1.newest.cmp(&a.1.newest)));
    let distinct_ips = ips.len();
    let top_ips: Vec<HoneypotIpView> = ips
        .into_iter()
        .take(HONEYPOT_TOP_IPS)
        .map(|(ip, a)| HoneypotIpView {
            ip: ip.to_string(),
            country: dash(&a.country),
            total: a.total,
            first_seen: a.first_seen,
            last_seen: a.last_seen,
            distinct_paths: a.paths.len(),
            methods: a.methods.into_iter().collect::<Vec<_>>().join(", "),
            automated: looks_automated(a.user_agent.as_deref()),
            user_agent: dash(&a.user_agent),
        })
        .collect();

    let recent: Vec<HoneypotAttemptView> = rows
        .iter()
        .take(HONEYPOT_RECENT)
        .map(|r| HoneypotAttemptView {
            when: fmt(&r.created_at),
            ip: r.ip.clone(),
            ip_source: r.ip_source.clone(),
            country: dash(&r.country),
            method: r.method.clone(),
            path: r.path.clone(),
            query: dash(&r.query),
            automated: looks_automated(r.user_agent.as_deref()),
            user_agent: dash(&r.user_agent),
            referer: dash(&r.referer),
            accept_language: dash(&r.accept_language),
            cf_ray: dash(&r.cf_ray),
            host: dash(&r.host),
            forwarded_for: dash(&r.forwarded_for),
        })
        .collect();

    serde_json::json!({
        "total": rows.len(),
        "distinct_ips": distinct_ips,
        "last_24h": last_24h,
        "top_ips": top_ips,
        "recent": recent,
    })
}

/// POST /coffee/honeypot/clear
/// Apaga TODO o log de tentativas de acesso a /admin (a armadilha).
pub async fn clear_honeypot(
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    Form(params): Form<ConfirmParams>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if params.confirmation.trim() != "LIMPAR" {
        return Ok(Redirect::to("/coffee/security").into_response());
    }
    let res = crate::models::_entities::admin_access_attempts::Entity::delete_many()
        .exec(&ctx.db)
        .await?;
    tracing::warn!(operator = admin.id, apagadas = res.rows_affected, "Log do honeypot /admin apagado pelo admin");
    admin_audit_log::Model::record(
        &ctx.db,
        admin.id,
        "honeypot_clear",
        None,
        Some(format!("{} registro(s) apagado(s)", res.rows_affected)),
    )
    .await;
    Ok(Redirect::to("/coffee/security").into_response())
}

/// GET /coffee/security: contas bloqueadas ou com tentativas de senha falhas, e o log do honeypot.
pub async fn security_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    let now = chrono::Utc::now();
    let incidents: Vec<SecurityIncidentView> = users::Entity::find()
        .all(&ctx.db)
        .await?
        .into_iter()
        .filter_map(|u| {
            let is_locked = u.locked_until.map(|l| l > now).unwrap_or(false);
            (u.failed_login_attempts > 0 || is_locked).then(|| SecurityIncidentView {
                id: u.id,
                name: u.name,
                email: u.email,
                failed_attempts: u.failed_login_attempts,
                is_locked,
                locked_until: u
                    .locked_until
                    .map(|l| l.format("%d/%m/%Y %H:%M").to_string())
                    .unwrap_or_else(|| "-".into()),
            })
        })
        .collect();
    let rows = attempts::Model::all_newest_first(&ctx.db).await?;
    let base = layout_context(&ctx, &admin, "seguranca").await?;
    format::render().view(
        &v,
        "admin/security.html",
        merge(
            base,
            serde_json::json!({
                "security_incidents": incidents,
                "honeypot": honeypot_context(&rows),
            }),
        ),
    )
}
