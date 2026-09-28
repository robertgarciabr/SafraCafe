use axum::{
    extract::{Form, State},
    http::header,
    response::{IntoResponse, Redirect, Response},
};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, QueryFilter};
use serde::Deserialize;
use totp_rs::{Algorithm, Builder, Secret};
use crate::models::{
    _entities::{admin_totp_secrets, users},
    users::ROLE_MASTER,
};

use super::{
    get_pending_admin_pid, ADMIN_2FA_CHALLENGE_TIMEOUT, ADMIN_SESSION_ABSOLUTE_LIFETIME, COFFEE_COOKIE, COFFEE_PENDING_COOKIE,
};

#[derive(Debug, Deserialize)]
pub struct AdminLoginParams {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct TotpVerifyParams {
    pub code: String,
}

fn authenticated_claims(user: &users::Model) -> serde_json::Map<String, serde_json::Value> {
    let mut claims = serde_json::Map::new();
    claims.insert("step".into(), "admin_authenticated".into());
    claims.insert("role".into(), ROLE_MASTER.into());
    claims.insert("token_version".into(), user.token_version.into());
    claims
}

/// GET /coffee (tela de login)
pub async fn login_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(_ctx): State<AppContext>,
) -> Result<Response> {
    format::render().view(&v, "admin/login.html", serde_json::json!({}))
}

/// GET /coffee/login (caminho antigo): redireciona para /coffee
pub async fn login_legacy() -> Result<Response> {
    Ok(Redirect::to("/coffee").into_response())
}

/// POST /coffee
pub async fn login_action(
    State(ctx): State<AppContext>,
    Form(params): Form<AdminLoginParams>,
) -> Result<Response> {
    let Ok(user) = users::Model::find_by_email(&ctx.db, &params.email).await else {
        return Ok(Redirect::to("/coffee?error=Credenciais+invalidas").into_response());
    };

    if !user.is_master() {
        tracing::warn!(
            email = user.email,
            "Tentativa não autorizada em rota restrita /coffee"
        );
        return Ok(Redirect::to("/coffee?error=Acesso+negado").into_response());
    }

    if user.is_locked() {
        return Ok(Redirect::to("/coffee?error=Conta+bloqueada+temporariamente").into_response());
    }

    if !user.verify_password(&params.password) {
        let active = user.into_active_model();
        let _ = active.record_failed_login(&ctx.db).await;
        return Ok(Redirect::to("/coffee?error=Credenciais+invalidas").into_response());
    }

    let active = user.into_active_model();
    let user = active.record_successful_login(&ctx.db).await?;

    // Verifica se o admin já possui TOTP configurado
    let totp_record = admin_totp_secrets::Entity::find()
        .filter(admin_totp_secrets::Column::UserId.eq(user.id))
        .one(&ctx.db)
        .await?;

    let jwt_config = ctx.config.get_jwt_config()?;

    // Se ainda não tem 2FA configurado, cria token temporário para setup
    if totp_record.as_ref().map(|t| t.is_verified).unwrap_or(false) {
        // OWASP: Desafio TOTP restrito a 2 minutos (120s)
        let mut claims = serde_json::Map::new();
        claims.insert("step".into(), "totp_challenge".into());
        let pending_token = loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
            .generate_token(ADMIN_2FA_CHALLENGE_TIMEOUT, user.pid.to_string(), claims)
            .map_err(|e| ModelError::Any(e.into()))?;

        let cookie = format!(
            "{}={}; Path=/coffee; HttpOnly; SameSite=Strict; Secure; Max-Age={}",
            COFFEE_PENDING_COOKIE, pending_token, ADMIN_2FA_CHALLENGE_TIMEOUT
        );

        let mut res = Redirect::to("/coffee/verify-2fa").into_response();
        res.headers_mut().insert(
            header::SET_COOKIE,
            cookie.parse().map_err(|e| {
                ModelError::Any(Box::new(std::io::Error::other(
                    format!("{:?}", e),
                )))
            })?,
        );
        Ok(res)
    } else {
        // Redireciona para setup do primeiro 2FA (5 minutos)
        let mut claims = serde_json::Map::new();
        claims.insert("step".into(), "totp_setup".into());
        let setup_token = loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
            .generate_token(300, user.pid.to_string(), claims)
            .map_err(|e| ModelError::Any(e.into()))?;

        let cookie = format!(
            "{}={}; Path=/coffee; HttpOnly; SameSite=Strict; Secure; Max-Age=300",
            COFFEE_PENDING_COOKIE, setup_token
        );

        let mut res = Redirect::to("/coffee/setup-2fa").into_response();
        res.headers_mut().insert(
            header::SET_COOKIE,
            cookie.parse().map_err(|e| {
                ModelError::Any(Box::new(std::io::Error::other(
                    format!("{:?}", e),
                )))
            })?,
        );
        Ok(res)
    }
}

/// GET /coffee/setup-2fa
pub async fn setup_2fa_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(pid) = get_pending_admin_pid(&ctx, &headers, "totp_setup") else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let user = users::Model::find_by_pid(&ctx.db, &pid).await?;
    let existing_secret = admin_totp_secrets::Entity::find()
        .filter(admin_totp_secrets::Column::UserId.eq(user.id))
        .one(&ctx.db)
        .await?;

    let secret_base32 = if let Some(sec) = existing_secret {
        if sec.is_verified {
            return Ok(Redirect::to("/coffee").into_response());
        }
        sec.secret_base32
    } else {
        let secret = Secret::generate();
        let b32 = secret.to_base32();
        let new_model = admin_totp_secrets::ActiveModel {
            user_id: ActiveValue::Set(user.id),
            secret_base32: ActiveValue::Set(b32.clone()),
            is_verified: ActiveValue::Set(false),
            ..Default::default()
        };
        new_model.insert(&ctx.db).await?;
        b32
    };

    let secret = Secret::try_from_base32(&secret_base32).map_err(|e| {
        ModelError::Any(Box::new(std::io::Error::other(
            format!("{:?}", e),
        )))
    })?;

    let totp = Builder::new()
        .with_algorithm(Algorithm::SHA1)
        .with_digits(6)
        .with_skew(1)
        .with_step_duration(30)
        .with_secret(secret)
        .with_issuer(Some("SafraCafe"))
        .with_account_name(user.email.clone())
        .build()
        .map_err(|e| {
            ModelError::Any(Box::new(std::io::Error::other(
                format!("{:?}", e),
            )))
        })?;

    let qr_png_base64 = totp.to_qr_base64().unwrap_or_default();

    format::render().view(
        &v,
        "admin/setup_2fa.html",
        serde_json::json!({
            "email": user.email,
            "secret_base32": secret_base32,
            "qr_code_base64": qr_png_base64,
        }),
    )
}

/// POST /coffee/setup-2fa
pub async fn setup_2fa_confirm(
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    Form(params): Form<TotpVerifyParams>,
) -> Result<Response> {
    let Some(pid) = get_pending_admin_pid(&ctx, &headers, "totp_setup") else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let user = users::Model::find_by_pid(&ctx.db, &pid).await?;
    let Some(totp_record) = admin_totp_secrets::Entity::find()
        .filter(admin_totp_secrets::Column::UserId.eq(user.id))
        .one(&ctx.db)
        .await?
    else {
        return Ok(Redirect::to("/coffee/setup-2fa?error=Chave+nao+encontrada").into_response());
    };
    if totp_record.is_verified {
        return Ok(Redirect::to("/coffee").into_response());
    }

    let secret = Secret::try_from_base32(&totp_record.secret_base32).map_err(|e| {
        ModelError::Any(Box::new(std::io::Error::other(
            format!("{:?}", e),
        )))
    })?;

    let totp = Builder::new()
        .with_algorithm(Algorithm::SHA1)
        .with_digits(6)
        .with_skew(1)
        .with_step_duration(30)
        .with_secret(secret)
        .with_issuer(Some("SafraCafe"))
        .with_account_name(user.email.clone())
        .build()
        .map_err(|e| {
            ModelError::Any(Box::new(std::io::Error::other(
                format!("{:?}", e),
            )))
        })?;

    let code_clean = params.code.trim();
    if totp.check_current(code_clean).is_none() {
        return Ok(Redirect::to(
            "/coffee/setup-2fa?error=Codigo+invalido.+Verifique+o+horario+do+celular",
        )
        .into_response());
    }

    let mut active = totp_record.into_active_model();
    active.is_verified = ActiveValue::Set(true);
    active.update(&ctx.db).await?;

    // Emite sessão final somente após confirmar o primeiro TOTP.
    let jwt_config = ctx.config.get_jwt_config()?;
    let session_jwt = loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
        .generate_token(ADMIN_SESSION_ABSOLUTE_LIFETIME, user.pid.to_string(), authenticated_claims(&user))
        .map_err(|e| ModelError::Any(e.into()))?;

    let mut active_user = user.into_active_model();
    active_user.last_activity_at = ActiveValue::set(Some(chrono::Utc::now().into()));
    active_user.update(&ctx.db).await?;

    let session_cookie = format!(
        "{}={}; Path=/coffee; HttpOnly; SameSite=Strict; Secure; Max-Age={}",
        COFFEE_COOKIE, session_jwt, ADMIN_SESSION_ABSOLUTE_LIFETIME
    );
    let clear_pending = format!(
        "{}=; Path=/coffee; HttpOnly; SameSite=Strict; Secure; Max-Age=0",
        COFFEE_PENDING_COOKIE
    );

    let mut res = Redirect::to("/coffee/dashboard").into_response();
    res.headers_mut()
        .append(header::SET_COOKIE, session_cookie.parse().unwrap());
    res.headers_mut()
        .append(header::SET_COOKIE, clear_pending.parse().unwrap());
    Ok(res)
}

/// GET /coffee/verify-2fa
pub async fn verify_2fa_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(pid) = get_pending_admin_pid(&ctx, &headers, "totp_challenge") else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let user = users::Model::find_by_pid(&ctx.db, &pid).await?;
    format::render().view(
        &v,
        "admin/verify_2fa.html",
        serde_json::json!({ "email": user.email }),
    )
}

/// POST /coffee/verify-2fa
pub async fn verify_2fa_action(
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    Form(params): Form<TotpVerifyParams>,
) -> Result<Response> {
    let Some(pid) = get_pending_admin_pid(&ctx, &headers, "totp_challenge") else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let user = users::Model::find_by_pid(&ctx.db, &pid).await?;
    let Some(totp_record) = admin_totp_secrets::Entity::find()
        .filter(admin_totp_secrets::Column::UserId.eq(user.id))
        .one(&ctx.db)
        .await?
    else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if !totp_record.is_verified {
        return Ok(Redirect::to("/coffee").into_response());
    }

    let secret = Secret::try_from_base32(&totp_record.secret_base32).map_err(|e| {
        ModelError::Any(Box::new(std::io::Error::other(
            format!("{:?}", e),
        )))
    })?;

    let totp = Builder::new()
        .with_algorithm(Algorithm::SHA1)
        .with_digits(6)
        .with_skew(1)
        .with_step_duration(30)
        .with_secret(secret)
        .with_issuer(Some("SafraCafe"))
        .with_account_name(user.email.clone())
        .build()
        .map_err(|e| {
            ModelError::Any(Box::new(std::io::Error::other(
                format!("{:?}", e),
            )))
        })?;

    let code_clean = params.code.trim();
    if totp.check_current(code_clean).is_none() {
        return Ok(
            Redirect::to("/coffee/verify-2fa?error=Codigo+incorreto+ou+expirado").into_response(),
        );
    }

    // Código validado com sucesso! Emite cookie de sessão final (OWASP: 2 horas de Absolute Lifetime)
    let jwt_config = ctx.config.get_jwt_config()?;
    let session_jwt = loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
        .generate_token(
            ADMIN_SESSION_ABSOLUTE_LIFETIME,
            user.pid.to_string(),
            authenticated_claims(&user),
        )
        .map_err(|e| ModelError::Any(e.into()))?;

    // Registra início da atividade (marco zero do Idle Timeout)
    let mut active = user.into_active_model();
    active.last_activity_at = ActiveValue::set(Some(chrono::Utc::now().into()));
    let _ = active.update(&ctx.db).await;

    let session_cookie = format!(
        "{}={}; Path=/coffee; HttpOnly; SameSite=Strict; Secure; Max-Age={}",
        COFFEE_COOKIE, session_jwt, ADMIN_SESSION_ABSOLUTE_LIFETIME
    );
    let clear_pending = format!(
        "{}=; Path=/coffee; HttpOnly; SameSite=Strict; Secure; Max-Age=0",
        COFFEE_PENDING_COOKIE
    );

    let mut res = Redirect::to("/coffee/dashboard").into_response();
    res.headers_mut()
        .append(header::SET_COOKIE, session_cookie.parse().unwrap());
    res.headers_mut()
        .append(header::SET_COOKIE, clear_pending.parse().unwrap());
    Ok(res)
}

/// GET /coffee/logout
pub async fn logout(_headers: axum::http::HeaderMap) -> Result<Response> {
    let clear_session = format!(
        "{}=; Path=/coffee; HttpOnly; SameSite=Strict; Secure; Max-Age=0",
        COFFEE_COOKIE
    );
    let mut res = Redirect::to("/coffee").into_response();
    res.headers_mut()
        .insert(header::SET_COOKIE, clear_session.parse().unwrap());
    Ok(res)
}
