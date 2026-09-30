use crate::models::users::Session;
use crate::{
    mailers::auth::AuthMailer,
    models::{
        _entities::{
            batch_traces, buyers, costs, farms, harvesters, harvests, plots, sales, users,
        },
        refresh_tokens,
        users::{LoginParams, RegisterParams},
    },
    views::auth::{CurrentResponse, LoginResponse, RefreshResponse, TermsRequiredResponse},
};
use sha2::{Digest, Sha256};
use axum::http::{HeaderMap, StatusCode};
use loco_rs::{controller::ErrorDetail, environment::Environment, prelude::*};
use sea_orm::PaginatorTrait;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::OnceLock, time::Instant};

// Rate limiter em memória por IP (Janela deslizante de 1 minuto: máx 10 tentativas de login por IP)
static LOGIN_RATE_LIMITER: OnceLock<Mutex<HashMap<String, (u32, Instant)>>> = OnceLock::new();
static REGISTER_RATE_LIMITER: OnceLock<Mutex<HashMap<String, (u32, Instant)>>> = OnceLock::new();

fn check_rate_limit(
    limiter: &OnceLock<Mutex<HashMap<String, (u32, Instant)>>>,
    ip: &str,
    max_attempts: u32,
    window_secs: u64,
) -> bool {
    let limiter = limiter.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = limiter.lock();
    let now = Instant::now();

    // Evita crescimento ilimitado do HashMap: remove entradas ja fora da
    // janela a cada chamada (o mapa fica de novo com dezenas de IPs, nao
    // milhares acumulados desde o boot do processo).
    map.retain(|_, (_, last_seen)| now.duration_since(*last_seen).as_secs() <= window_secs);

    let entry = map.entry(ip.to_string()).or_insert((0, now));
    if now.duration_since(entry.1).as_secs() > window_secs {
        *entry = (1, now);
        true
    } else {
        entry.0 += 1;
        entry.0 <= max_attempts
    }
}

// O Caddy (unico ponto de entrada, app nao e exposto diretamente) grava em
// X-Forwarded-For o IP real do visitante (`header_up X-Forwarded-For {client_ip}`,
// com trusted_proxies = ranges da Cloudflare + CF-Connecting-IP). Antes disso o
// valor era o IP da Cloudflare, nao o do visitante. O ultimo valor e o confiavel;
// usar o primeiro permitiria spoofing (rate limit burlado com um XFF novo a cada request).
fn extract_client_ip(headers: &HeaderMap) -> String {
    if let Some(forwarded) = headers.get("x-forwarded-for") {
        if let Ok(val) = forwarded.to_str() {
            if let Some(last_ip) = val.split(',').next_back() {
                return last_ip.trim().to_string();
            }
        }
    }
    if let Some(real_ip) = headers.get("x-real-ip") {
        if let Ok(val) = real_ip.to_str() {
            return val.trim().to_string();
        }
    }
    "127.0.0.1".to_string()
}

#[derive(Debug, Deserialize, Serialize)]
pub struct RefreshParams {
    pub refresh_token: String,
}

/// Register function creates a new user with the given parameters, sends a
/// welcome email to the user, and notifies the admin that a new registration
/// is awaiting approval
#[debug_handler]
async fn register(
    headers: HeaderMap,
    State(ctx): State<AppContext>,
    Json(params): Json<RegisterParams>,
) -> Result<Response> {
    let client_ip = extract_client_ip(&headers);
    if ctx.environment != Environment::Test
        && !check_rate_limit(&REGISTER_RATE_LIMITER, &client_ip, 5, 15 * 60)
    {
        tracing::warn!(ip = client_ip, "Rate limit excedido no endpoint de cadastro");
        return Ok((
            StatusCode::TOO_MANY_REQUESTS,
            [("Retry-After", "900")],
            Json(serde_json::json!({
                "error": "too_many_requests",
                "description": "Muitas tentativas de cadastro. Aguarde 15 minutos."
            })),
        )
            .into_response());
    }
    let res = users::Model::create_with_password(&ctx.db, &params).await;

    let user = match res {
        Ok(user) => user,
        Err(err) => {
            tracing::info!(
                message = err.to_string(),
                user_email = &params.email,
                "could not register user",
            );
            return format::json(());
        }
    };

    AuthMailer::send_new_registration_notice(&ctx, &user).await?;

    format::json(())
}

/// Creates a user login and returns access token + refresh token
#[debug_handler]
async fn login(
    headers: HeaderMap,
    State(ctx): State<AppContext>,
    Json(params): Json<LoginParams>,
) -> Result<Response> {
    let client_ip = extract_client_ip(&headers);

    // 1. Rate limiting por IP: Máximo 10 requisições de login por minuto (apenas fora do ambiente de teste)
    if ctx.environment != Environment::Test
        && !check_rate_limit(&LOGIN_RATE_LIMITER, &client_ip, 10, 60)
    {
        tracing::warn!(ip = client_ip, "Rate limit excedido no endpoint de login");
        return bad_request("Muitas tentativas a partir deste IP. Aguarde 1 minuto.");
    }

    let Ok(user) = users::Model::find_by_email(&ctx.db, &params.email).await else {
        tracing::debug!(
            email = params.email,
            "login attempt with non-existent email"
        );
        return unauthorized("Credenciais inválidas!");
    };

    // 2. Proteção contra Brute Force: Verifica se a conta está bloqueada
    if user.is_locked() {
        tracing::warn!(
            email = user.email,
            "Tentativa de login em conta bloqueada por força bruta"
        );
        return bad_request("Conta bloqueada temporariamente devido a múltiplas tentativas. Tente novamente em 15 minutos.");
    }

    // 2.1 Backend Authority: Bloqueia usuários pendentes de aprovação no Beta Fechado
    if !user.is_master() && !user.is_approved() {
        tracing::warn!(
            email = user.email,
            status = user.approval_status,
            "Tentativa de login em conta com aprovação pendente no Beta Fechado"
        );
        if user.is_pending() {
            return bad_request("Sua solicitação de acesso está em análise para o Beta Fechado do SafraCafé. Você será notificado assim que o administrador liberar seu acesso.");
        } else {
            return unauthorized("Acesso não autorizado para esta conta.");
        }
    }

    let valid = user.verify_password(&params.password);

    if !valid {
        // Registra falha e bloqueia após 5 tentativas
        let user_active = user.into_active_model();
        let _ = user_active.record_failed_login(&ctx.db).await;
        return unauthorized("Credenciais inválidas!");
    }

    // 3. Login bem-sucedido: zera falhas e atualiza última atividade
    let user_active = user.into_active_model();
    let user = user_active.record_successful_login(&ctx.db).await?;

    // 3.1 Produtor que ainda não aceitou a versão atual da Política e dos Termos: NÃO recebe JWT,
    // só um token de aceite (curto, chave própria) para aceitar ou recusar. O admin mestre é isento.
    if user.needs_terms() {
        let jwt_secret = ctx.config.get_jwt_config()?;
        let consent_token = consent_jwt(&jwt_secret.secret, &user)?;
        return Ok((
            axum::http::StatusCode::PRECONDITION_REQUIRED,
            Json(TermsRequiredResponse {
                terms_required: true,
                consent_token,
                legal_version: crate::models::users::LEGAL_VERSION.to_string(),
            }),
        )
            .into_response());
    }

    issue_session(&ctx, &user).await
}

/// Emite o JWT de acesso e o refresh token (usado no login e depois do aceite dos termos).
async fn issue_session(ctx: &AppContext, user: &users::Model) -> Result<Response> {
    let jwt_secret = ctx.config.get_jwt_config()?;

    let token = user
        .generate_jwt(&jwt_secret.secret, jwt_secret.expiration)
        .map_err(|err| {
            tracing::error!(error = ?err, "Falha ao gerar JWT no login");
            Error::Unauthorized("unauthorized!".to_string())
        })?;

    // 4. Cria Refresh Token seguro com rotação
    let (_model, refresh_token) = refresh_tokens::Model::create_for_user(&ctx.db, user.id).await?;

    format::json(LoginResponse::with_refresh(
        user,
        &token,
        &refresh_token,
        jwt_secret.expiration,
    ))
}

const CONSENT_TTL_SECS: u64 = 600;

/// Chave própria do token de aceite: derivada do segredo do JWT, mas DIFERENTE dele, para que esse token
/// nunca seja aceito como token de acesso pelo extrator `Session`.
fn consent_secret(jwt_secret: &str) -> String {
    format!("{:x}", Sha256::digest(format!("{jwt_secret}|terms").as_bytes()))
}

fn consent_jwt(jwt_secret: &str, user: &users::Model) -> Result<String> {
    loco_rs::auth::jwt::JWT::new(&consent_secret(jwt_secret))
        .generate_token(CONSENT_TTL_SECS, user.pid.to_string(), serde_json::Map::new())
        .map_err(|e| Error::Any(Box::new(e)))
}

/// Produtor aprovado (não mestre) dono de um token de aceite válido.
async fn consent_user(ctx: &AppContext, token: &str) -> Option<users::Model> {
    let jwt = ctx.config.get_jwt_config().ok()?;
    let claims = loco_rs::auth::jwt::JWT::new(&consent_secret(&jwt.secret))
        .validate(token)
        .ok()?;
    let user = users::Model::find_by_pid(&ctx.db, &claims.claims.pid).await.ok()?;
    (!user.is_master() && user.is_approved()).then_some(user)
}

#[derive(Debug, Deserialize)]
pub struct ConsentParams {
    pub consent_token: String,
    #[serde(default)]
    pub confirmation: String,
}

/// POST /api/auth/accept-terms: registra o aceite (data e versão) e emite a sessão normal.
#[debug_handler]
async fn accept_terms(
    State(ctx): State<AppContext>,
    Json(params): Json<ConsentParams>,
) -> Result<Response> {
    let Some(user) = consent_user(&ctx, &params.consent_token).await else {
        return unauthorized("Sessão de aceite inválida ou expirada. Entre novamente.");
    };
    let mut ativo = user.into_active_model();
    ativo.terms_accepted_at = ActiveValue::Set(Some(chrono::Utc::now().into()));
    ativo.terms_version = ActiveValue::Set(Some(crate::models::users::LEGAL_VERSION.to_string()));
    let user = ativo.update(&ctx.db).await?;
    tracing::info!(
        user_id = user.id,
        version = crate::models::users::LEGAL_VERSION,
        "Política de Privacidade e Termos de Uso aceitos"
    );
    issue_session(&ctx, &user).await
}

/// POST /api/auth/decline-terms: quem não aceita não acessa; com a confirmação, o pré-cadastro e todos os
/// dados dele são apagados (mesma exclusão em cascata da conta, com a anotação anônima).
#[debug_handler]
async fn decline_terms(
    State(ctx): State<AppContext>,
    Json(params): Json<ConsentParams>,
) -> Result<Response> {
    let Some(user) = consent_user(&ctx, &params.consent_token).await else {
        return unauthorized("Sessão de aceite inválida ou expirada. Entre novamente.");
    };
    if params.confirmation.trim() != DELETE_CONFIRMATION_WORD {
        return bad_request("Para apagar o pré-cadastro e os dados, confirme a exclusão.");
    }
    let user_id = user.id;
    let pid = user.pid;
    crate::models::deleted_accounts::record_now(&pid).map_err(|err| {
        tracing::error!(user_id, error = %err, "Falha ao registrar pedido de exclusão");
        Error::string("Não foi possível registrar a exclusão; nenhum dado foi apagado.")
    })?;
    user.delete_with_data(&ctx.db).await?;
    tracing::info!(user_id = user_id, "Pré-cadastro apagado: o produtor não aceitou a Política e os Termos");
    format::json(serde_json::json!({
        "status": "success",
        "message": "Pré-cadastro e dados apagados. Sem o aceite não é possível acessar o sistema."
    }))
}

/// Rotação de Refresh Token (Refresh Token Rotation)
#[debug_handler]
async fn refresh(
    State(ctx): State<AppContext>,
    Json(params): Json<RefreshParams>,
) -> Result<Response> {
    let Ok((_model, new_refresh_token, user_id)) =
        refresh_tokens::Model::rotate(&ctx.db, &params.refresh_token).await
    else {
        return unauthorized("Refresh token inválido, expirado ou reutilizado.");
    };

    let Some(user) = users::Entity::find_by_id(user_id).one(&ctx.db).await? else {
        return unauthorized("Usuário não encontrado.");
    };

    // Conta suspensa ou recusada não renova a sessão (só o admin mestre é isento da aprovação).
    if !user.is_master() && !user.is_approved() {
        return unauthorized("Acesso não autorizado para esta conta.");
    }

    // Sem o aceite da versão atual da Política e dos Termos não há sessão: entra de novo pelo login.
    if user.needs_terms() {
        return unauthorized("Aceite a Política de Privacidade e os Termos de Uso para continuar.");
    }

    let jwt_secret = ctx.config.get_jwt_config()?;
    let access_token = user
        .generate_jwt(&jwt_secret.secret, jwt_secret.expiration)
        .or_else(|_| unauthorized("unauthorized!"))?;

    format::json(RefreshResponse {
        token: access_token,
        refresh_token: new_refresh_token,
        expires_in: jwt_secret.expiration,
    })
}

/// Logout seguro no backend: revoga todos os refresh tokens e incrementa token_version do usuário
#[debug_handler]
async fn logout(auth: Session, State(ctx): State<AppContext>) -> Result<Response> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    let user_id = user.id;

    // 1. Revoga todos os refresh tokens do usuário no banco
    refresh_tokens::Model::revoke_all_for_user(&ctx.db, user_id).await?;

    // 2. Incrementa token_version no banco (invalida todos os Access Tokens JWT imediatamente)
    user.into_active_model()
        .invalidate_sessions(&ctx.db)
        .await?;

    tracing::info!(
        user_id = user_id,
        "Logout server-side executado com sucesso"
    );
    format::json(serde_json::json!({
        "status": "success",
        "message": "Sessão encerrada com sucesso no servidor."
    }))
}

#[debug_handler]
async fn current(auth: Session, State(ctx): State<AppContext>) -> Result<Response> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;

    // Validação de token_version (Invalidação server-side de tokens pós-logout)
    if let Some(token_ver_val) = auth.claims.claims.get("token_version") {
        if let Some(token_ver) = token_ver_val.as_i64() {
            if token_ver != user.token_version {
                return unauthorized("Sessão revogada no servidor. Faça login novamente.");
            }
        }
    }

    // Atualiza atividade no servidor
    let _ = user
        .clone()
        .into_active_model()
        .touch_activity(&ctx.db)
        .await;

    format::json(CurrentResponse::new(&user))
}

/// Corpo de `POST /api/auth/export-data`: a senha atual do titular.
#[derive(Debug, Deserialize)]
pub struct ExportDataParams {
    pub password: String,
}

/// Portabilidade de dados (LGPD art. 18, V): exporta todos os dados pessoais
/// e de negócio do produtor autenticado em JSON. Exige a senha atual.
///
/// # Errors
///
/// When the user or their data cannot be loaded, or the password is wrong
#[debug_handler]
async fn export_data(
    auth: Session,
    State(ctx): State<AppContext>,
    Json(params): Json<ExportDataParams>,
) -> Result<Response> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;

    // Como na exclusão de conta: exige a senha atual, para que uma sessão aberta e esquecida não
    // baste para levar todos os dados. Senha errada conta como tentativa falha (bloqueio de 5).
    if user.is_locked() {
        return bad_request(
            "Conta bloqueada temporariamente devido a múltiplas tentativas. Tente novamente em 15 minutos.",
        );
    }
    if !user.verify_password(&params.password) {
        tracing::warn!(user_id = user.id, "Senha incorreta ao tentar baixar os dados");
        let ativo = user.into_active_model();
        let _ = ativo.record_failed_login(&ctx.db).await;
        return unauthorized("Senha incorreta.");
    }

    let farm_ids = user.get_farm_ids(&ctx.db).await?;
    let plot_ids = user.get_plot_ids(&ctx.db).await?;
    let harvest_ids = user.get_harvest_ids(&ctx.db).await?;

    let farms_data = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user.id))
        .all(&ctx.db)
        .await?;
    let plots_data = plots::Entity::find()
        .filter(plots::Column::FarmId.is_in(farm_ids.clone()))
        .all(&ctx.db)
        .await?;
    let harvests_data = harvests::Entity::find()
        .filter(harvests::Column::PlotId.is_in(plot_ids.clone()))
        .all(&ctx.db)
        .await?;
    let costs_data = costs::Entity::find()
        .filter(costs::Column::FarmId.is_in(farm_ids.clone()))
        .all(&ctx.db)
        .await?;
    let sales_data = sales::Entity::find()
        .filter(sales::Column::HarvestId.is_in(harvest_ids.clone()))
        .all(&ctx.db)
        .await?;
    let harvesters_data = harvesters::Entity::find()
        .filter(harvesters::Column::UserId.eq(user.id))
        .all(&ctx.db)
        .await?;
    let buyers_data = buyers::Entity::find()
        .filter(buyers::Column::UserId.eq(user.id))
        .all(&ctx.db)
        .await?;

    format::json(serde_json::json!({
        "exportado_em": chrono::Utc::now(),
        "usuario": {
            "nome": user.name,
            "email": user.email,
            "criado_em": user.created_at,
        },
        "fazendas": farms_data,
        "talhoes": plots_data,
        "safras": harvests_data,
        "custos": costs_data,
        "vendas": sales_data,
        "colhedores": harvesters_data,
        "compradores": buyers_data,
    }))
}

/// Palavra que o titular precisa digitar para confirmar a exclusão da conta.
pub const DELETE_CONFIRMATION_WORD: &str = "EXCLUIR";

#[derive(Debug, Deserialize)]
pub struct DeleteAccountParams {
    pub password: String,
    pub confirmation: String,
}

/// Resumo do que a exclusão da conta vai apagar (mostrado na tela "Minha conta" antes de confirmar).
///
/// # Errors
///
/// When the user is not found or a query fails
#[debug_handler]
async fn account_summary(auth: Session, State(ctx): State<AppContext>) -> Result<Response> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    let farm_ids = user.get_farm_ids(&ctx.db).await?;
    let plot_ids = user.get_plot_ids(&ctx.db).await?;
    let harvest_ids = user.get_harvest_ids(&ctx.db).await?;

    let vendas = sales::Entity::find()
        .filter(sales::Column::HarvestId.is_in(harvest_ids.clone()))
        .count(&ctx.db)
        .await?;
    let custos = costs::Entity::find()
        .filter(costs::Column::FarmId.is_in(farm_ids.clone()))
        .count(&ctx.db)
        .await?;
    let colhedores = harvesters::Entity::find()
        .filter(harvesters::Column::UserId.eq(user.id))
        .count(&ctx.db)
        .await?;
    let compradores = buyers::Entity::find()
        .filter(buyers::Column::UserId.eq(user.id))
        .count(&ctx.db)
        .await?;
    let lotes_publicos = batch_traces::Entity::find()
        .filter(batch_traces::Column::HarvestId.is_in(harvest_ids.clone()))
        .filter(batch_traces::Column::IsPublic.eq(true))
        .count(&ctx.db)
        .await?;

    format::json(serde_json::json!({
        "fazendas": farm_ids.len(),
        "talhoes": plot_ids.len(),
        "safras": harvest_ids.len(),
        "custos": custos,
        "vendas": vendas,
        "colhedores": colhedores,
        "compradores": compradores,
        "lotes_publicos": lotes_publicos,
    }))
}

/// Eliminação de conta (LGPD art. 18, VI): apaga a conta do produtor e todos os dados de negócio
/// vinculados a ela (fazendas, talhões, safras, custos, vendas, colhedores, compradores), na mesma
/// ordem de chaves estrangeiras usada pelo truncate de testes (`App::truncate` em `src/app.rs`).
/// `price_quotes` NÃO é apagado (referência compartilhada).
///
/// Exige, no corpo: a senha atual e a palavra `EXCLUIR`. A senha errada conta como falha de login
/// (mesmo bloqueio de 5 tentativas). A conta mestre não pode ser excluída. Tudo roda numa transação:
/// ou apaga tudo, ou não apaga nada.
///
/// # Errors
///
/// When the user is not found, the confirmation is wrong, or a delete operation fails
#[debug_handler]
async fn delete_account(
    auth: Session,
    State(ctx): State<AppContext>,
    Json(params): Json<DeleteAccountParams>,
) -> Result<Response> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;

    if user.is_master() {
        return Err(Error::CustomError(
            axum::http::StatusCode::FORBIDDEN,
            ErrorDetail::with_reason("A conta administradora não pode ser excluída."),
        ));
    }
    if user.is_locked() {
        return bad_request(
            "Conta bloqueada temporariamente devido a múltiplas tentativas. Tente novamente em 15 minutos.",
        );
    }
    if params.confirmation.trim() != DELETE_CONFIRMATION_WORD {
        return bad_request("Digite EXCLUIR para confirmar a exclusão da conta.");
    }
    if !user.verify_password(&params.password) {
        tracing::warn!(user_id = user.id, "Senha incorreta ao tentar excluir a conta");
        let ativo = user.into_active_model();
        let _ = ativo.record_failed_login(&ctx.db).await;
        return unauthorized("Senha incorreta.");
    }

    let user_id = user.id;
    let pid = user.pid;
    crate::models::deleted_accounts::record_now(&pid).map_err(|err| {
        tracing::error!(user_id, error = %err, "Falha ao registrar pedido de exclusão");
        Error::string("Não foi possível registrar a exclusão; nenhum dado foi apagado.")
    })?;
    user.delete_with_data(&ctx.db).await?;

    tracing::info!(user_id = user_id, "Conta apagada pelo próprio titular (LGPD)");

    format::json(serde_json::json!({
        "status": "success",
        "message": "Conta e todos os dados vinculados foram apagados do sistema."
    }))
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api/auth")
        .add("/register", post(register))
        .add("/login", post(login))
        .add("/refresh", post(refresh))
        .add("/accept-terms", post(accept_terms))
        .add("/decline-terms", post(decline_terms))
        .add("/logout", post(logout))
        .add("/current", get(current))
        .add("/export-data", post(export_data))
        .add("/account", axum::routing::delete(delete_account))
        .add("/account-summary", get(account_summary))
}
