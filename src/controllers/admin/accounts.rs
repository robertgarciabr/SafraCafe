//! Usuários do painel: lista com busca e filtro, e todas as ações sobre um usuário (aprovar, recusar, suspender,
//! reativar, desbloquear, trocar plano, redefinir senha e excluir), cada uma registrada na trilha de auditoria.

use std::collections::HashMap;

use axum::{
    extract::{Form, Path, Query, State},
    response::{IntoResponse, Redirect, Response},
};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, ActiveValue, EntityTrait, QueryOrder};
use serde::{Deserialize, Serialize};

use super::{get_authenticated_admin, layout_context, merge, ConfirmParams, Volta};
use crate::models::{
    _entities::{farms, users},
    admin_audit_log, refresh_tokens,
    users::{LEGAL_VERSION, ROLE_MASTER, STATUS_APPROVED, STATUS_PENDING, STATUS_REJECTED},
};

/// Planos aceitos pelo painel (qualquer outro valor é recusado no backend).
const PLANS: [&str; 3] = ["free_tier", "safra_pro", "safra_enterprise"];
const MIN_PASSWORD: usize = 8;
const MAX_PASSWORD: usize = 128;

fn plan_label(code: &str) -> &'static str {
    match code {
        "safra_pro" => "Safra Pro",
        "safra_enterprise" => "Cooperativa / Enterprise",
        _ => "Trial gratuito",
    }
}

#[derive(Serialize)]
pub struct AdminUserView {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub is_master: bool,
    pub role: String,
    /// `pending`, `approved` ou `suspended`
    pub status: String,
    pub status_label: String,
    pub plan: String,
    pub plan_label: String,
    pub is_locked: bool,
    pub failed_login_attempts: i64,
    pub created_at: String,
    pub last_activity: String,
    pub terms: String,
    pub farms_summary: String,
    pub total_area_ha: f32,
}

/// Monta a lista de usuários (mais novos primeiro) com o resumo das propriedades de cada um.
pub async fn build_views(ctx: &AppContext) -> Result<Vec<AdminUserView>> {
    let all_users = users::Entity::find()
        .order_by_desc(users::Column::CreatedAt)
        .all(&ctx.db)
        .await?;
    let all_farms = farms::Entity::find().all(&ctx.db).await?;
    let mut farms_by_user: HashMap<i64, Vec<&farms::Model>> = HashMap::new();
    for farm in &all_farms {
        farms_by_user.entry(farm.user_id).or_default().push(farm);
    }
    let now = chrono::Utc::now();
    let br = chrono::FixedOffset::west_opt(3 * 3600).expect("UTC-3 válido");
    let fmt = |d: &sea_orm::prelude::DateTimeWithTimeZone| d.with_timezone(&br).format("%d/%m/%Y %H:%M").to_string();

    Ok(all_users
        .into_iter()
        .map(|u| {
            let is_master = u.role == ROLE_MASTER;
            let (status, status_label) = if u.approval_status == STATUS_APPROVED {
                ("approved", "Ativo")
            } else if u.approval_status == STATUS_PENDING {
                ("pending", "Pendente")
            } else {
                ("suspended", "Suspenso")
            };
            let mine = farms_by_user.get(&u.id).map(Vec::as_slice).unwrap_or(&[]);
            let farms_summary = if mine.is_empty() {
                "Sem fazenda".to_string()
            } else {
                mine.iter()
                    .map(|f| format!("{} ({})", f.name, f.municipality))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let terms = if is_master {
                "isento".to_string()
            } else if u.terms_version.as_deref() == Some(LEGAL_VERSION) {
                match u.terms_accepted_at {
                    Some(d) => format!("aceito em {}", d.with_timezone(&br).format("%d/%m/%Y")),
                    None => "aceito".to_string(),
                }
            } else if u.terms_version.is_some() {
                "versão antiga".to_string()
            } else {
                "pendente".to_string()
            };
            AdminUserView {
                id: u.id,
                name: u.name.clone(),
                email: u.email.clone(),
                is_master,
                role: if is_master { "Administrador" } else { "Produtor" }.to_string(),
                status: status.to_string(),
                status_label: status_label.to_string(),
                plan: u.subscription_plan.clone(),
                plan_label: plan_label(&u.subscription_plan).to_string(),
                is_locked: u.locked_until.map(|l| l > now).unwrap_or(false),
                failed_login_attempts: u.failed_login_attempts,
                created_at: fmt(&u.created_at),
                last_activity: u.last_activity_at.map(|d| fmt(&d)).unwrap_or_else(|| "—".to_string()),
                terms,
                farms_summary,
                total_area_ha: mine.iter().map(|f| f.total_area).sum(),
            }
        })
        .collect())
}

#[derive(Debug, Default, Deserialize)]
pub struct UsersFilter {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub q: String,
}

async fn render_users(
    v: &TeraView,
    ctx: &AppContext,
    admin: &users::Model,
    f: &UsersFilter,
    flash: Option<serde_json::Value>,
) -> Result<Response> {
    let all = build_views(ctx).await?;
    let total = all.len();
    let q = f.q.trim().to_lowercase();
    let shown: Vec<AdminUserView> = all
        .into_iter()
        .filter(|u| match f.status.as_str() {
            "pending" | "approved" | "suspended" => u.status == f.status,
            _ => true,
        })
        .filter(|u| q.is_empty() || u.name.to_lowercase().contains(&q) || u.email.to_lowercase().contains(&q))
        .collect();
    let base = layout_context(ctx, admin, "usuarios").await?;
    format::render().view(
        v,
        "admin/accounts.html",
        merge(
            base,
            serde_json::json!({
                "users": shown,
                "total": total,
                "filter_status": f.status,
                "filter_q": f.q,
                "flash": flash,
            }),
        ),
    )
}

/// GET /coffee/users
pub async fn users_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    Query(f): Query<UsersFilter>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    render_users(&v, &ctx, &admin, &f, None).await
}

/// Encerra TODAS as sessões do usuário: revoga os refresh tokens e invalida os JWT já emitidos.
async fn encerra_sessoes(ctx: &AppContext, user: users::Model) -> Result<()> {
    refresh_tokens::Model::revoke_all_for_user(&ctx.db, user.id).await?;
    user.into_active_model().invalidate_sessions(&ctx.db).await?;
    Ok(())
}

fn target(id: i64) -> Option<String> {
    Some(format!("usuário #{id}"))
}

/// POST /coffee/users/{id}/approve  (também reativa um usuário suspenso)
pub async fn approve_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    Query(volta): Query<Volta>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if let Some(user) = users::Entity::find_by_id(id).one(&ctx.db).await? {
        user.into_active_model().approve(&ctx.db, admin.id).await?;
        tracing::info!(user_id = id, approver = admin.id, "Produtor aprovado com sucesso");
        admin_audit_log::Model::record(&ctx.db, admin.id, "approve", target(id), None).await;
    }
    Ok(Redirect::to(volta.destino()).into_response())
}

/// POST /coffee/users/{id}/reject
/// Cadastro pendente recusado = conta apagada (LGPD: sem dado guardado de quem não entrou); quem já foi aprovado
/// vira "recusado" (suspenso) e perde as sessões.
pub async fn reject_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    Query(volta): Query<Volta>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if users::Model::delete_if_pending(&ctx.db, id).await? {
        tracing::info!(user_id = id, approver = admin.id, "Cadastro pendente recusado e apagado pelo admin");
        admin_audit_log::Model::record(&ctx.db, admin.id, "reject_pending", target(id), Some("cadastro apagado".into())).await;
    } else if let Some(user) = users::Entity::find_by_id(id).one(&ctx.db).await? {
        let user = user.into_active_model().reject(&ctx.db, admin.id).await?;
        encerra_sessoes(&ctx, user).await?;
        tracing::info!(user_id = id, approver = admin.id, "Produtor rejeitado pelo admin");
        admin_audit_log::Model::record(&ctx.db, admin.id, "reject", target(id), None).await;
    }
    Ok(Redirect::to(volta.destino()).into_response())
}

/// POST /coffee/users/{id}/suspend: o acesso é cortado na hora (status + refresh tokens revogados).
pub async fn suspend_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    Query(volta): Query<Volta>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if let Some(user) = users::Entity::find_by_id(id).one(&ctx.db).await? {
        if user.role == ROLE_MASTER {
            tracing::warn!(user_id = id, operator = admin.id, "Tentativa de suspender a conta mestre: recusada");
        } else {
            let mut active = user.into_active_model();
            active.approval_status = ActiveValue::set(STATUS_REJECTED.to_string());
            let user = active.update(&ctx.db).await?;
            encerra_sessoes(&ctx, user).await?;
            tracing::warn!(user_id = id, operator = admin.id, "Acesso do produtor suspenso");
            admin_audit_log::Model::record(&ctx.db, admin.id, "suspend", target(id), None).await;
        }
    }
    Ok(Redirect::to(volta.destino()).into_response())
}

/// POST /coffee/users/{id}/unlock
pub async fn unlock_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    Query(volta): Query<Volta>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if let Some(user) = users::Entity::find_by_id(id).one(&ctx.db).await? {
        let mut active = user.into_active_model();
        active.failed_login_attempts = ActiveValue::set(0);
        active.locked_until = ActiveValue::set(None);
        active.update(&ctx.db).await?;
        tracing::info!(user_id = id, operator = admin.id, "Conta do produtor desbloqueada manualmente");
        admin_audit_log::Model::record(&ctx.db, admin.id, "unlock", target(id), None).await;
    }
    Ok(Redirect::to(volta.destino()).into_response())
}

/// POST /coffee/users/{id}/delete
/// Exclui de vez o usuário (aprovado, suspenso ou recusado) e todos os dados dele, com a anotação anônima
/// de conta apagada (uma restauração de backup não a traz de volta). A conta mestre nunca é excluída.
pub async fn delete_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    Query(volta): Query<Volta>,
    headers: axum::http::HeaderMap,
    Form(params): Form<ConfirmParams>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if params.confirmation.trim() != "EXCLUIR" {
        return Ok(Redirect::to(volta.destino()).into_response());
    }
    if let Some(user) = users::Entity::find_by_id(id).one(&ctx.db).await? {
        if user.is_master() {
            tracing::warn!(user_id = id, operator = admin.id, "Tentativa de excluir a conta mestre pelo painel: recusada");
        } else {
            let pid = user.pid;
            crate::models::deleted_accounts::record_now(&pid).map_err(|err| {
                tracing::error!(user_id = id, operator = admin.id, error = %err, "Falha ao registrar pedido de exclusão");
                Error::string("Não foi possível registrar a exclusão; nenhum dado foi apagado.")
            })?;
            user.delete_with_data(&ctx.db).await?;
            tracing::warn!(user_id = id, operator = admin.id, "Usuário excluído pelo admin, com todos os dados");
            admin_audit_log::Model::record(&ctx.db, admin.id, "delete_user", target(id), Some("conta e dados apagados".into())).await;
        }
    }
    Ok(Redirect::to(volta.destino()).into_response())
}

#[derive(Deserialize)]
pub struct PlanUpdateParams {
    pub plan: String,
}

/// POST /coffee/users/{id}/plan: só aceita os planos conhecidos.
pub async fn update_user_plan(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    Query(volta): Query<Volta>,
    headers: axum::http::HeaderMap,
    Form(params): Form<PlanUpdateParams>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if !PLANS.contains(&params.plan.as_str()) {
        tracing::warn!(user_id = id, operator = admin.id, plan = params.plan, "Plano desconhecido recusado");
        return Ok(Redirect::to(volta.destino()).into_response());
    }
    if let Some(user) = users::Entity::find_by_id(id).one(&ctx.db).await? {
        let mut active = user.into_active_model();
        active.subscription_plan = ActiveValue::set(params.plan.clone());
        active.update(&ctx.db).await?;
        tracing::info!(user_id = id, operator = admin.id, plan = params.plan, "Plano de assinatura do produtor atualizado");
        admin_audit_log::Model::record(&ctx.db, admin.id, "plan", target(id), Some(params.plan)).await;
    }
    Ok(Redirect::to(volta.destino()).into_response())
}

#[derive(Deserialize)]
pub struct PasswordParams {
    #[serde(default)]
    pub new_password: String,
}

/// Senha provisória aleatória (20 caracteres hexadecimais, ~80 bits).
fn temp_password() -> String {
    let a = uuid::Uuid::new_v4().simple().to_string();
    let b = uuid::Uuid::new_v4().simple().to_string();
    format!("{}{}", &a[..12], &b[..8])
}

/// POST /coffee/users/{id}/password
/// Define uma nova senha para o produtor (a informada, ou uma provisória gerada). Zera o bloqueio e derruba as
/// sessões. A senha aparece UMA vez, só na resposta para o admin, e nunca é gravada em log nem na auditoria.
pub async fn reset_password(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
    Form(params): Form<PasswordParams>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    let filtro = UsersFilter::default();
    let Some(user) = users::Entity::find_by_id(id).one(&ctx.db).await? else {
        return Ok(Redirect::to("/coffee/users").into_response());
    };
    if user.is_master() {
        let flash = serde_json::json!({"kind": "erro", "title": "Conta administradora", "message": "A senha do admin não é redefinida por aqui."});
        return render_users(&v, &ctx, &admin, &filtro, Some(flash)).await;
    }
    let informada = params.new_password.trim().to_string();
    let (nova, gerada) = if informada.is_empty() {
        (temp_password(), true)
    } else if informada.chars().count() < MIN_PASSWORD || informada.chars().count() > MAX_PASSWORD {
        let flash = serde_json::json!({
            "kind": "erro",
            "title": "Senha inválida",
            "message": format!("A senha precisa ter de {MIN_PASSWORD} a {MAX_PASSWORD} caracteres."),
        });
        return render_users(&v, &ctx, &admin, &filtro, Some(flash)).await;
    } else {
        (informada, false)
    };

    let hash = loco_rs::hash::hash_password(&nova)?;
    let nome = user.name.clone();
    let mut active = user.into_active_model();
    active.password = ActiveValue::set(hash);
    active.failed_login_attempts = ActiveValue::set(0);
    active.locked_until = ActiveValue::set(None);
    let user = active.update(&ctx.db).await?;
    encerra_sessoes(&ctx, user).await?;
    tracing::warn!(user_id = id, operator = admin.id, "Senha do produtor redefinida pelo admin");
    admin_audit_log::Model::record(
        &ctx.db,
        admin.id,
        "password_reset",
        target(id),
        Some(if gerada { "senha provisória gerada" } else { "senha definida pelo admin" }.into()),
    )
    .await;

    let flash = serde_json::json!({
        "kind": "ok",
        "title": format!("Nova senha de {nome}"),
        "message": "Mostrada só agora. Passe ao produtor por um canal seguro; as sessões antigas foram encerradas.",
        "secret": nova,
    });
    render_users(&v, &ctx, &admin, &filtro, Some(flash)).await
}
