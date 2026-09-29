//! Endpoints de QA para `scripts/validation/*.sh`: sem eles a validação precisaria de `docker exec`
//! (root na VM, proibido — ver AGENTS.md "ACESSO ROOT NUNCA"). Cada um faz só uma coisa estreita e
//! auditável (contar, envelhecer, apagar por prefixo exato). Protegidos por token fixo (`QA_TOKEN`,
//! `.agent-secrets.local`) no header `X-Qa-Token`; alvos alteráveis usam só o prefixo de teste.

use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter};
use serde::{Deserialize, Serialize};

use crate::models::_entities::{admin_access_attempts, users};

/// Sem checagem de "environment": este projeto roda `LOCO_ENV=production` (nome do Loco), mas o
/// ambiente inteiro é de testes/homologação (AGENTS.md). A única barreira é o token — sem ele, 401.
fn autorizado(_ctx: &AppContext, headers: &axum::http::HeaderMap) -> bool {
    let Ok(esperado) = std::env::var("QA_TOKEN") else { return false };
    if esperado.is_empty() {
        return false;
    }
    headers.get("x-qa-token").and_then(|v| v.to_str().ok()) == Some(esperado.as_str())
}

fn autorizado_infra(headers: &axum::http::HeaderMap) -> bool {
    let Ok(esperado) = std::env::var("QA_INFRA_TOKEN") else { return false };
    if esperado.is_empty() || std::env::var("QA_TOKEN").ok().as_deref() == Some(esperado.as_str()) {
        return false;
    }
    headers.get("x-qa-infra-token").and_then(|v| v.to_str().ok()) == Some(esperado.as_str())
}

fn email_de_teste(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else { return false };
    local.starts_with("test+zz-teste-")
        && local.len() > "test+zz-teste-".len()
        && domain.eq_ignore_ascii_case("ronaldohomeserver.com")
}

fn prefixo_de_teste(prefix: &str) -> bool {
    prefix.starts_with("zz-teste-")
}

fn exigir_email_de_teste(email: &str) -> Result<()> {
    if email_de_teste(email) { Ok(()) } else { Err(Error::BadRequest("e-mail fora do escopo de teste".into())) }
}

fn exigir_prefixo_de_teste(prefix: &str) -> Result<()> {
    if prefixo_de_teste(prefix) { Ok(()) } else { Err(Error::BadRequest("prefixo fora do escopo de teste".into())) }
}

#[derive(Deserialize)]
pub struct EmailParam {
    pub email: String,
}

/// GET /qa/users/count?email=...
pub async fn users_count(
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    axum::extract::Query(p): axum::extract::Query<EmailParam>,
) -> Result<Response> {
    if !autorizado(&ctx, &headers) {
        return unauthorized("qa");
    }
    exigir_email_de_teste(&p.email)?;
    let n = users::Entity::find().filter(users::Column::Email.eq(p.email)).count(&ctx.db).await?;
    format::json(serde_json::json!({"count": n}))
}

#[derive(Deserialize)]
pub struct AgeParam {
    pub email: String,
    pub days: i64,
}

/// POST /qa/users/age — envelhece `created_at` de um e-mail exato (só teste: envelhecer pra testar purga).
pub async fn users_age(
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    axum::extract::Json(p): axum::extract::Json<AgeParam>,
) -> Result<Response> {
    if !autorizado(&ctx, &headers) {
        return unauthorized("qa");
    }
    exigir_email_de_teste(&p.email)?;
    if !(1..=365).contains(&p.days) {
        return Err(Error::BadRequest("dias fora do intervalo de teste".into()));
    }
    let Some(u) = users::Entity::find().filter(users::Column::Email.eq(p.email)).one(&ctx.db).await? else {
        return format::json(serde_json::json!({"ok": false, "erro": "não encontrado"}));
    };
    if u.approval_status != crate::models::users::STATUS_PENDING {
        return Err(Error::BadRequest("só cadastros pendentes podem ser envelhecidos".into()));
    }
    let nova_data = chrono::Utc::now() - chrono::Duration::days(p.days);
    let mut am: users::ActiveModel = u.into();
    am.created_at = ActiveValue::Set(nova_data.into());
    am.update(&ctx.db).await?;
    format::json(serde_json::json!({"ok": true}))
}

/// POST /qa/users/approve — aprova um cadastro por e-mail exato (mesma lógica do botão "Aprovar" do
/// painel, `users::Model::approve`; approver_id=0 marca "aprovado pelo QA", nunca um admin real).
pub async fn users_approve(
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    axum::extract::Json(p): axum::extract::Json<EmailParam>,
) -> Result<Response> {
    if !autorizado(&ctx, &headers) {
        return unauthorized("qa");
    }
    exigir_email_de_teste(&p.email)?;
    let Some(u) = users::Entity::find().filter(users::Column::Email.eq(p.email)).one(&ctx.db).await? else {
        return format::json(serde_json::json!({"ok": false, "erro": "não encontrado"}));
    };
    u.into_active_model().approve(&ctx.db, 0).await?;
    format::json(serde_json::json!({"ok": true}))
}

#[derive(Deserialize)]
pub struct PurgeParam {
    pub email: String,
    pub days: i64,
}

/// POST /qa/tasks/purge-pending — mesma lógica de `users::Model::purge_pending_older_than` (já
/// roda sozinha via `spawn_purge_scheduler`; aqui só pra testar sob demanda).
pub async fn purge_pending(
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    axum::extract::Json(p): axum::extract::Json<PurgeParam>,
) -> Result<Response> {
    if !autorizado(&ctx, &headers) {
        return unauthorized("qa");
    }
    exigir_email_de_teste(&p.email)?;
    if !(1..=365).contains(&p.days) {
        return Err(Error::BadRequest("dias fora do intervalo de teste".into()));
    }
    let limit: chrono::DateTime<chrono::FixedOffset> =
        (chrono::Local::now() - chrono::Duration::days(p.days)).into();
    let n = users::Entity::delete_many()
        .filter(users::Column::Email.eq(p.email))
        .filter(users::Column::ApprovalStatus.eq(crate::models::users::STATUS_PENDING))
        .filter(users::Column::CreatedAt.lt(limit))
        .exec(&ctx.db)
        .await?
        .rows_affected;
    format::json(serde_json::json!({"apagados": n}))
}

/// POST /qa/tasks/reapply-deletions
pub async fn reapply_deletions(State(ctx): State<AppContext>, headers: axum::http::HeaderMap) -> Result<Response> {
    if !autorizado_infra(&headers) {
        return unauthorized("qa");
    }
    let (removidos, podados) = crate::models::deleted_accounts::reapply_all(&ctx.db).await?;
    format::json(serde_json::json!({"removidos": removidos, "podados": podados}))
}

/// GET /qa/deleted-pids/tail — última linha e nº de linhas do arquivo anônimo de contas apagadas.
pub async fn deleted_pids_tail(State(ctx): State<AppContext>, headers: axum::http::HeaderMap) -> Result<Response> {
    if !autorizado(&ctx, &headers) {
        return unauthorized("qa");
    }
    let path = crate::models::deleted_accounts::default_path();
    let conteudo = std::fs::read_to_string(&path).unwrap_or_default();
    let linhas: Vec<&str> = conteudo.lines().collect();
    format::json(serde_json::json!({
        "total_linhas": linhas.len(),
        "ultima_linha": linhas.last().unwrap_or(&""),
    }))
}

#[derive(Deserialize)]
pub struct PrefixParam {
    pub prefix: String,
}

/// GET /qa/admin-log/count?prefix=...
pub async fn admin_log_count(
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    axum::extract::Query(p): axum::extract::Query<PrefixParam>,
) -> Result<Response> {
    if !autorizado(&ctx, &headers) {
        return unauthorized("qa");
    }
    exigir_prefixo_de_teste(&p.prefix)?;
    let n = admin_access_attempts::Entity::find()
        .filter(admin_access_attempts::Column::UserAgent.starts_with(&p.prefix))
        .count(&ctx.db)
        .await?;
    format::json(serde_json::json!({"count": n}))
}

/// POST /qa/admin-log/clear — apaga só as linhas com o prefixo exato (nunca em lote sem escopo).
pub async fn admin_log_clear(
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    axum::extract::Json(p): axum::extract::Json<PrefixParam>,
) -> Result<Response> {
    if !autorizado(&ctx, &headers) {
        return unauthorized("qa");
    }
    exigir_prefixo_de_teste(&p.prefix)?;
    let res = admin_access_attempts::Entity::delete_many()
        .filter(admin_access_attempts::Column::UserAgent.starts_with(&p.prefix))
        .exec(&ctx.db)
        .await?;
    format::json(serde_json::json!({"apagados": res.rows_affected}))
}

#[derive(Deserialize)]
pub struct NomeParam {
    pub name: String,
}

/// GET /qa/backups/verify?name=... — mesma checagem usada antes de restaurar pelo painel
/// (abre, `integrity_check`, tabela `users`), sem restaurar de fato.
pub async fn backups_verify(
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    axum::extract::Query(p): axum::extract::Query<NomeParam>,
) -> Result<Response> {
    if !autorizado(&ctx, &headers) {
        return unauthorized("qa");
    }
    if !crate::backups::valid_name(&p.name) {
        return format::json(serde_json::json!({"ok": false, "erro": "nome inválido"}));
    }
    let dir = crate::backups::dir();
    let gz = dir.join(&p.name);
    let Some(dados) = crate::backups::db_path_from_uri(&ctx.config.database.uri).and_then(|d| d.parent().map(std::path::Path::to_path_buf)) else {
        return format::json(serde_json::json!({"ok": false, "erro": "sem banco em arquivo"}));
    };
    match crate::backups::check(&gz, &dados).await {
        Ok(usuarios) => format::json(serde_json::json!({"ok": true, "usuarios": usuarios})),
        Err(e) => format::json(serde_json::json!({"ok": false, "erro": e})),
    }
}

/// POST /qa/backups/create — mesma rotina do botão "Criar backup agora" do painel, sem sessão admin.
pub async fn backups_create(State(ctx): State<AppContext>, headers: axum::http::HeaderMap) -> Result<Response> {
    if !autorizado_infra(&headers) {
        return unauthorized("qa");
    }
    match crate::backups::create(&ctx.db, &crate::backups::dir(), "").await {
        Ok(nome) => format::json(serde_json::json!({"ok": true, "nome": nome})),
        Err(e) => format::json(serde_json::json!({"ok": false, "erro": e})),
    }
}

/// GET /qa/backups/list — nomes e datas, mais novo primeiro (mesma lista do painel).
pub async fn backups_list(State(ctx): State<AppContext>, headers: axum::http::HeaderMap) -> Result<Response> {
    if !autorizado(&ctx, &headers) {
        return unauthorized("qa");
    }
    let lista = crate::backups::list(&crate::backups::dir()).unwrap_or_default();
    format::json(serde_json::json!({"backups": lista}))
}

/// POST /qa/backups/restore — mesma lógica do painel (`admin/backups.rs::restore_backup`): valida,
/// guarda cópia de segurança, marca e reinicia o app (REINICIA O CONTAINER `safracafe`, via
/// `restart: always` do compose — nunca a VM, nunca `docker restart` manual).
pub async fn backups_restore(
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    axum::extract::Json(p): axum::extract::Json<NomeParam>,
) -> Result<Response> {
    if !autorizado_infra(&headers) {
        return unauthorized("qa");
    }
    if !crate::backups::valid_name(&p.name) {
        return format::json(serde_json::json!({"ok": false, "erro": "nome inválido"}));
    }
    let dir = crate::backups::dir();
    let gz = dir.join(&p.name);
    let Some(dados) = crate::backups::db_path_from_uri(&ctx.config.database.uri).and_then(|d| d.parent().map(std::path::Path::to_path_buf)) else {
        return format::json(serde_json::json!({"ok": false, "erro": "sem banco em arquivo"}));
    };
    let usuarios = match crate::backups::check(&gz, &dados).await {
        Ok(n) => n,
        Err(e) => return format::json(serde_json::json!({"ok": false, "erro": e})),
    };
    let seguranca = match crate::backups::create(&ctx.db, &dir, "_pre-restore").await {
        Ok(n) => n,
        Err(e) => return format::json(serde_json::json!({"ok": false, "erro": e})),
    };
    if let Err(e) = crate::backups::stage(&dados, &p.name) {
        return format::json(serde_json::json!({"ok": false, "erro": e.to_string()}));
    }
    if ctx.environment != loco_rs::environment::Environment::Test {
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            std::process::exit(0);
        });
    }
    format::json(serde_json::json!({"ok": true, "usuarios": usuarios, "seguranca": seguranca}))
}

/// GET /qa/status — versão mínima de "healthcheck com detalhe" (substitui `docker ps`/`docker inspect`
/// pra saber se o app está de pé e há quanto tempo, sem root).
#[derive(Serialize)]
struct StatusResp {
    ok: bool,
    uptime_segundos: u64,
}
pub async fn status(State(ctx): State<AppContext>, headers: axum::http::HeaderMap) -> Result<Response> {
    if !autorizado(&ctx, &headers) {
        return unauthorized("qa");
    }
    format::json(StatusResp { ok: true, uptime_segundos: crate::controllers::qa::uptime() })
}

static INICIO: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
pub fn marcar_inicio() {
    let _ = INICIO.get_or_init(std::time::Instant::now);
}
fn uptime() -> u64 {
    INICIO.get_or_init(std::time::Instant::now).elapsed().as_secs()
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/qa")
        .add("/users/count", get(users_count))
        .add("/users/age", post(users_age))
        .add("/users/approve", post(users_approve))
        .add("/tasks/purge-pending", post(purge_pending))
        .add("/tasks/reapply-deletions", post(reapply_deletions))
        .add("/deleted-pids/tail", get(deleted_pids_tail))
        .add("/admin-log/count", get(admin_log_count))
        .add("/admin-log/clear", post(admin_log_clear))
        .add("/backups/verify", get(backups_verify))
        .add("/backups/create", post(backups_create))
        .add("/backups/list", get(backups_list))
        .add("/backups/restore", post(backups_restore))
        .add("/status", get(status))
}
