use crate::{
    mailers::auth::AuthMailer,
    models::{
        _entities::users,
        refresh_tokens,
        users::{LoginParams, RegisterParams},
    },
    views::auth::{CurrentResponse, LoginResponse, RefreshResponse},
};
use axum::http::HeaderMap;
use loco_rs::{environment::Environment, prelude::*};
use parking_lot::Mutex;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::OnceLock,
    time::Instant,
};

pub static EMAIL_DOMAIN_RE: OnceLock<Regex> = OnceLock::new();

fn get_allow_email_domain_re() -> &'static Regex {
    EMAIL_DOMAIN_RE.get_or_init(|| {
        Regex::new(r"@example\.com$|@gmail\.com$").expect("Failed to compile regex")
    })
}

// Rate limiter em memória por IP (Janela deslizante de 1 minuto: máx 10 tentativas de login por IP)
static LOGIN_RATE_LIMITER: OnceLock<Mutex<HashMap<String, (u32, Instant)>>> = OnceLock::new();

fn check_rate_limit(ip: &str, max_attempts: u32, window_secs: u64) -> bool {
    let limiter = LOGIN_RATE_LIMITER.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = limiter.lock();
    let now = Instant::now();

    let entry = map.entry(ip.to_string()).or_insert((0, now));
    if now.duration_since(entry.1).as_secs() > window_secs {
        *entry = (1, now);
        true
    } else {
        entry.0 += 1;
        entry.0 <= max_attempts
    }
}

fn extract_client_ip(headers: &HeaderMap) -> String {
    if let Some(forwarded) = headers.get("x-forwarded-for") {
        if let Ok(val) = forwarded.to_str() {
            if let Some(first_ip) = val.split(',').next() {
                return first_ip.trim().to_string();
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

#[derive(Debug, Deserialize, Serialize)]
pub struct ForgotParams {
    pub email: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ResetParams {
    pub token: String,
    pub password: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct MagicLinkParams {
    pub email: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ResendVerificationParams {
    pub email: String,
}

/// Register function creates a new user with the given parameters and sends a
/// welcome email to the user
#[debug_handler]
async fn register(
    State(ctx): State<AppContext>,
    Json(params): Json<RegisterParams>,
) -> Result<Response> {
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

    let user = user
        .into_active_model()
        .set_email_verification_sent(&ctx.db)
        .await?;

    AuthMailer::send_welcome(&ctx, &user).await?;

    format::json(())
}

/// Verify register user. if the user not verified his email, he can't login to
/// the system.
#[debug_handler]
async fn verify(State(ctx): State<AppContext>, Path(token): Path<String>) -> Result<Response> {
    let Ok(user) = users::Model::find_by_verification_token(&ctx.db, &token).await else {
        return unauthorized("invalid token");
    };

    if user.email_verified_at.is_some() {
        tracing::info!(pid = user.pid.to_string(), "user already verified");
    } else {
        let active_model = user.into_active_model();
        let user = active_model.verified(&ctx.db).await?;
        tracing::info!(pid = user.pid.to_string(), "user verified");
    }

    format::json(())
}

/// In case the user forgot his password  this endpoints generate a forgot token
/// and send email to the user. In case the email not found in our DB, we are
/// returning a valid request for security reasons (not exposing users DB
/// list).
#[debug_handler]
async fn forgot(
    State(ctx): State<AppContext>,
    Json(params): Json<ForgotParams>,
) -> Result<Response> {
    let Ok(user) = users::Model::find_by_email(&ctx.db, &params.email).await else {
        // we don't want to expose our users email. if the email is invalid we still
        // returning success to the caller
        return format::json(());
    };

    let user = user
        .into_active_model()
        .set_forgot_password_sent(&ctx.db)
        .await?;

    AuthMailer::forgot_password(&ctx, &user).await?;

    format::json(())
}

/// reset user password by the given parameters
#[debug_handler]
async fn reset(State(ctx): State<AppContext>, Json(params): Json<ResetParams>) -> Result<Response> {
    let Ok(user) = users::Model::find_by_reset_token(&ctx.db, &params.token).await else {
        // we don't want to expose our users email. if the email is invalid we still
        // returning success to the caller
        tracing::info!("reset token not found");

        return format::json(());
    };
    user.into_active_model()
        .reset_password(&ctx.db, &params.password)
        .await?;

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
    if ctx.environment != Environment::Test && !check_rate_limit(&client_ip, 10, 60) {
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
        &user,
        &token,
        &refresh_token,
        jwt_secret.expiration,
    ))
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
async fn logout(auth: auth::JWT, State(ctx): State<AppContext>) -> Result<Response> {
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
async fn current(auth: auth::JWT, State(ctx): State<AppContext>) -> Result<Response> {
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

/// Magic link authentication provides a secure and passwordless way to log in to the application.
///
/// # Flow
/// 1. **Request a Magic Link**:
///    A registered user sends a POST request to `/magic-link` with their email.
///    If the email exists, a short-lived, one-time-use token is generated and sent to the user's email.
///    For security and to avoid exposing whether an email exists, the response always returns 200, even if the email is invalid.
///
/// 2. **Click the Magic Link**:
///    The user clicks the link (/magic-link/{token}), which validates the token and its expiration.
///    If valid, the server generates a JWT and responds with a [`LoginResponse`].
///    If invalid or expired, an unauthorized response is returned.
///
/// This flow enhances security by avoiding traditional passwords and providing a seamless login experience.
async fn magic_link(
    State(ctx): State<AppContext>,
    Json(params): Json<MagicLinkParams>,
) -> Result<Response> {
    let email_regex = get_allow_email_domain_re();
    if !email_regex.is_match(&params.email) {
        tracing::debug!(
            email = params.email,
            "The provided email is invalid or does not match the allowed domains"
        );
        return bad_request("invalid request");
    }

    let Ok(user) = users::Model::find_by_email(&ctx.db, &params.email).await else {
        // we don't want to expose our users email. if the email is invalid we still
        // returning success to the caller
        tracing::debug!(email = params.email, "user not found by email");
        return format::empty_json();
    };

    let user = user.into_active_model().create_magic_link(&ctx.db).await?;
    AuthMailer::send_magic_link(&ctx, &user).await?;

    format::empty_json()
}

/// Verifies a magic link token and authenticates the user.
async fn magic_link_verify(
    Path(token): Path<String>,
    State(ctx): State<AppContext>,
) -> Result<Response> {
    let Ok(user) = users::Model::find_by_magic_token(&ctx.db, &token).await else {
        // we don't want to expose our users email. if the email is invalid we still
        // returning success to the caller
        return unauthorized("unauthorized!");
    };

    let user = user.into_active_model().clear_magic_link(&ctx.db).await?;

    let jwt_secret = ctx.config.get_jwt_config()?;

    let token = user
        .generate_jwt(&jwt_secret.secret, jwt_secret.expiration)
        .or_else(|_| unauthorized("unauthorized!"))?;

    format::json(LoginResponse::new(&user, &token))
}

#[debug_handler]
async fn resend_verification_email(
    State(ctx): State<AppContext>,
    Json(params): Json<ResendVerificationParams>,
) -> Result<Response> {
    let Ok(user) = users::Model::find_by_email(&ctx.db, &params.email).await else {
        tracing::info!(
            email = params.email,
            "User not found for resend verification"
        );
        return format::json(());
    };

    if user.email_verified_at.is_some() {
        tracing::info!(
            pid = user.pid.to_string(),
            "User already verified, skipping resend"
        );
        return format::json(());
    }

    let user = user
        .into_active_model()
        .set_email_verification_sent(&ctx.db)
        .await?;

    AuthMailer::send_welcome(&ctx, &user).await?;
    tracing::info!(pid = user.pid.to_string(), "Verification email re-sent");

    format::json(())
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api/auth")
        .add("/register", post(register))
        .add("/verify/{token}", get(verify))
        .add("/login", post(login))
        .add("/refresh", post(refresh))
        .add("/logout", post(logout))
        .add("/forgot", post(forgot))
        .add("/reset", post(reset))
        .add("/current", get(current))
        .add("/magic-link", post(magic_link))
        .add("/magic-link/{token}", get(magic_link_verify))
        .add("/resend-verification-mail", post(resend_verification_email))
}
