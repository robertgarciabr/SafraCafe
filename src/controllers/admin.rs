use axum::{
    extract::{Form, Path, State},
    http::header,
    response::{IntoResponse, Redirect, Response},
};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::{Deserialize, Serialize};
use totp_rs::{Algorithm, Secret, Totp};

use crate::models::{
    _entities::{admin_totp_secrets, users},
    users::{ROLE_MASTER, STATUS_APPROVED, STATUS_PENDING, STATUS_REJECTED},
};

const COFFEE_COOKIE: &str = "coffee_auth_session";
const COFFEE_PENDING_COOKIE: &str = "coffee_2fa_pending";

#[derive(Debug, Deserialize)]
pub struct AdminLoginParams {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct TotpVerifyParams {
    pub code: String,
}

/// Helper para obter o usuário admin autenticado a partir do cookie assinado ou PID
async fn get_authenticated_admin(ctx: &AppContext, headers: &axum::http::HeaderMap) -> Option<users::Model> {
    let cookie_header = headers.get(header::COOKIE)?.to_str().ok()?;
    let token = cookie_header
        .split(';')
        .find_map(|cookie| {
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

    let user = users::Model::find_by_pid(&ctx.db, &claims.claims.pid).await.ok()?;
    if user.is_master() {
        Some(user)
    } else {
        None
    }
}

/// Helper para pegar ID do admin durante o desafio de 2FA
fn get_pending_admin_pid(ctx: &AppContext, headers: &axum::http::HeaderMap) -> Option<String> {
    let cookie_header = headers.get(header::COOKIE)?.to_str().ok()?;
    let token = cookie_header
        .split(';')
        .find_map(|cookie| {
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

    Some(claims.claims.pid)
}

/// GET /coffee/login
pub async fn login_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(_ctx): State<AppContext>,
) -> Result<Response> {
    format::render().view(&v, "admin/login.html", serde_json::json!({}))
}

/// POST /coffee/login
pub async fn login_action(
    State(ctx): State<AppContext>,
    Form(params): Form<AdminLoginParams>,
) -> Result<Response> {
    let Ok(user) = users::Model::find_by_email(&ctx.db, &params.email).await else {
        return Ok(Redirect::to("/coffee/login?error=Credenciais+invalidas").into_response());
    };

    if !user.is_master() {
        tracing::warn!(email = user.email, "Tentativa não autorizada em rota restrita /coffee");
        return Ok(Redirect::to("/coffee/login?error=Acesso+negado").into_response());
    }

    if user.is_locked() {
        return Ok(Redirect::to("/coffee/login?error=Conta+bloqueada+temporariamente").into_response());
    }

    if !user.verify_password(&params.password) {
        let active = user.into_active_model();
        let _ = active.record_failed_login(&ctx.db).await;
        return Ok(Redirect::to("/coffee/login?error=Credenciais+invalidas").into_response());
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
        // Gera token temporário de 5 minutos para o desafio 2FA
        let mut claims = serde_json::Map::new();
        claims.insert("step".into(), "totp_challenge".into());
        let pending_token = loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
            .generate_token(300, user.pid.to_string(), claims)
            .map_err(|e| ModelError::Any(e.into()))?;

        let cookie = format!(
            "{}={}; Path=/coffee; HttpOnly; SameSite=Lax; Max-Age=300",
            COFFEE_PENDING_COOKIE, pending_token
        );

        let mut res = Redirect::to("/coffee/verify-2fa").into_response();
        res.headers_mut().insert(
            header::SET_COOKIE,
            cookie.parse().map_err(|e| ModelError::Any(Box::new(std::io::Error::new(std::io::ErrorKind::Other, format!("{:?}", e)))))?,
        );
        Ok(res)
    } else {
        // Redireciona para setup do primeiro 2FA
        let mut claims = serde_json::Map::new();
        claims.insert("step".into(), "totp_setup".into());
        let setup_token = loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
            .generate_token(600, user.pid.to_string(), claims)
            .map_err(|e| ModelError::Any(e.into()))?;

        let cookie = format!(
            "{}={}; Path=/coffee; HttpOnly; SameSite=Lax; Max-Age=600",
            COFFEE_PENDING_COOKIE, setup_token
        );

        let mut res = Redirect::to("/coffee/setup-2fa").into_response();
        res.headers_mut().insert(
            header::SET_COOKIE,
            cookie.parse().map_err(|e| ModelError::Any(Box::new(std::io::Error::new(std::io::ErrorKind::Other, format!("{:?}", e)))))?,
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
    let Some(pid) = get_pending_admin_pid(&ctx, &headers) else {
        return Ok(Redirect::to("/coffee/login").into_response());
    };

    let user = users::Model::find_by_pid(&ctx.db, &pid).await?;
    let existing_secret = admin_totp_secrets::Entity::find()
        .filter(admin_totp_secrets::Column::UserId.eq(user.id))
        .one(&ctx.db)
        .await?;

    let secret_base32 = if let Some(sec) = existing_secret {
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

    let secret = Secret::try_from_base32(&secret_base32)
        .map_err(|e| ModelError::Any(Box::new(std::io::Error::new(std::io::ErrorKind::Other, format!("{:?}", e)))))?;

    let totp = Totp::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        secret.to_bytes().map_err(|e| ModelError::Any(Box::new(std::io::Error::new(std::io::ErrorKind::Other, format!("{:?}", e)))))?,
        Some("SafraCafe".to_string()),
        user.email.clone(),
    ).map_err(|e| ModelError::Any(Box::new(std::io::Error::new(std::io::ErrorKind::Other, format!("{:?}", e)))))?;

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
    let Some(pid) = get_pending_admin_pid(&ctx, &headers) else {
        return Ok(Redirect::to("/coffee/login").into_response());
    };

    let user = users::Model::find_by_pid(&ctx.db, &pid).await?;
    let Some(totp_record) = admin_totp_secrets::Entity::find()
        .filter(admin_totp_secrets::Column::UserId.eq(user.id))
        .one(&ctx.db)
        .await?
    else {
        return Ok(Redirect::to("/coffee/setup-2fa?error=Chave+nao+encontrada").into_response());
    };

    let secret = Secret::try_from_base32(&totp_record.secret_base32)
        .map_err(|e| ModelError::Any(Box::new(std::io::Error::new(std::io::ErrorKind::Other, format!("{:?}", e)))))?;

    let totp = Totp::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        secret.to_bytes().map_err(|e| ModelError::Any(Box::new(std::io::Error::new(std::io::ErrorKind::Other, format!("{:?}", e)))))?,
        Some("SafraCafe".to_string()),
        user.email.clone(),
    ).map_err(|e| ModelError::Any(Box::new(std::io::Error::new(std::io::ErrorKind::Other, format!("{:?}", e)))))?;

    let code_clean = params.code.trim();
    if totp.check_current(code_clean).is_none() {
        return Ok(Redirect::to("/coffee/setup-2fa?error=Codigo+invalido.+Verifique+o+horario+do+celular").into_response());
    }

    let mut active = totp_record.into_active_model();
    active.is_verified = ActiveValue::Set(true);
    active.update(&ctx.db).await?;

    // Emite sessão final autenticada de 24h
    let jwt_config = ctx.config.get_jwt_config()?;
    let mut claims = serde_json::Map::new();
    claims.insert("role".into(), ROLE_MASTER.into());
    let session_jwt = loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
        .generate_token(86400, user.pid.to_string(), claims)
        .map_err(|e| ModelError::Any(e.into()))?;

    let session_cookie = format!(
        "{}={}; Path=/coffee; HttpOnly; SameSite=Lax; Max-Age=86400",
        COFFEE_COOKIE, session_jwt
    );
    let clear_pending = format!(
        "{}=; Path=/coffee; HttpOnly; SameSite=Lax; Max-Age=0",
        COFFEE_PENDING_COOKIE
    );

    let mut res = Redirect::to("/coffee/dashboard").into_response();
    res.headers_mut().append(header::SET_COOKIE, session_cookie.parse().unwrap());
    res.headers_mut().append(header::SET_COOKIE, clear_pending.parse().unwrap());
    Ok(res)
}

/// GET /coffee/verify-2fa
pub async fn verify_2fa_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(pid) = get_pending_admin_pid(&ctx, &headers) else {
        return Ok(Redirect::to("/coffee/login").into_response());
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
    let Some(pid) = get_pending_admin_pid(&ctx, &headers) else {
        return Ok(Redirect::to("/coffee/login").into_response());
    };

    let user = users::Model::find_by_pid(&ctx.db, &pid).await?;
    let Some(totp_record) = admin_totp_secrets::Entity::find()
        .filter(admin_totp_secrets::Column::UserId.eq(user.id))
        .one(&ctx.db)
        .await?
    else {
        return Ok(Redirect::to("/coffee/login").into_response());
    };

    let secret = Secret::try_from_base32(&totp_record.secret_base32)
        .map_err(|e| ModelError::Any(Box::new(std::io::Error::new(std::io::ErrorKind::Other, format!("{:?}", e)))))?;

    let totp = Totp::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        secret.to_bytes().map_err(|e| ModelError::Any(Box::new(std::io::Error::new(std::io::ErrorKind::Other, format!("{:?}", e)))))?,
        Some("SafraCafe".to_string()),
        user.email.clone(),
    ).map_err(|e| ModelError::Any(Box::new(std::io::Error::new(std::io::ErrorKind::Other, format!("{:?}", e)))))?;

    let code_clean = params.code.trim();
    if totp.check_current(code_clean).is_none() {
        return Ok(Redirect::to("/coffee/verify-2fa?error=Codigo+incorreto+ou+expirado").into_response());
    }

    // Código validado com sucesso! Emite cookie de sessão final
    let jwt_config = ctx.config.get_jwt_config()?;
    let mut claims = serde_json::Map::new();
    claims.insert("role".into(), ROLE_MASTER.into());
    let session_jwt = loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
        .generate_token(86400, user.pid.to_string(), claims)
        .map_err(|e| ModelError::Any(e.into()))?;

    let session_cookie = format!(
        "{}={}; Path=/coffee; HttpOnly; SameSite=Lax; Max-Age=86400",
        COFFEE_COOKIE, session_jwt
    );
    let clear_pending = format!(
        "{}=; Path=/coffee; HttpOnly; SameSite=Lax; Max-Age=0",
        COFFEE_PENDING_COOKIE
    );

    let mut res = Redirect::to("/coffee/dashboard").into_response();
    res.headers_mut().append(header::SET_COOKIE, session_cookie.parse().unwrap());
    res.headers_mut().append(header::SET_COOKIE, clear_pending.parse().unwrap());
    Ok(res)
}

#[derive(Serialize)]
pub struct AdminUserView {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub role: String,
    pub approval_status: String,
    pub created_at: String,
}

/// GET /coffee/dashboard
pub async fn dashboard_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee/login").into_response());
    };

    let all_users = users::Entity::find()
        .order_by_desc(users::Column::CreatedAt)
        .all(&ctx.db)
        .await?;

    let mut pending_users = Vec::new();
    let mut approved_users = Vec::new();

    for u in all_users {
        let is_admin_user = u.role == ROLE_MASTER;
        let uv = AdminUserView {
            id: u.id,
            name: u.name,
            email: u.email,
            role: if is_admin_user { "Administrador Mestre".into() } else { "Produtor Rural".into() },
            approval_status: if u.approval_status == STATUS_APPROVED {
                "Aprovado".into()
            } else if u.approval_status == STATUS_REJECTED {
                "Rejeitado".into()
            } else {
                "Pendente".into()
            },
            created_at: u.created_at.to_string(),
        };

        if u.approval_status == STATUS_PENDING {
            pending_users.push(uv);
        } else {
            approved_users.push(uv);
        }
    }

    format::render().view(
        &v,
        "admin/dashboard.html",
        serde_json::json!({
            "admin_name": admin.name,
            "admin_email": admin.email,
            "pending_users": pending_users,
            "approved_users": approved_users,
            "pending_count": pending_users.len(),
            "approved_count": approved_users.len(),
        }),
    )
}

/// POST /coffee/users/{id}/approve
pub async fn approve_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee/login").into_response());
    };

    let user = users::Entity::find_by_id(id).one(&ctx.db).await?;
    if let Some(user) = user {
        let active = user.into_active_model();
        active.approve(&ctx.db, admin.id).await?;
        tracing::info!(user_id = id, approver = admin.id, "Produtor aprovado com sucesso");
    }

    Ok(Redirect::to("/coffee/dashboard").into_response())
}

/// POST /coffee/users/{id}/reject
pub async fn reject_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee/login").into_response());
    };

    let user = users::Entity::find_by_id(id).one(&ctx.db).await?;
    if let Some(user) = user {
        let active = user.into_active_model();
        active.reject(&ctx.db, admin.id).await?;
        tracing::info!(user_id = id, approver = admin.id, "Produtor rejeitado pelo admin");
    }

    Ok(Redirect::to("/coffee/dashboard").into_response())
}

/// GET /coffee/logout
pub async fn logout(_headers: axum::http::HeaderMap) -> Result<Response> {
    let clear_session = format!(
        "{}=; Path=/coffee; HttpOnly; SameSite=Lax; Max-Age=0",
        COFFEE_COOKIE
    );
    let mut res = Redirect::to("/coffee/login").into_response();
    res.headers_mut().insert(header::SET_COOKIE, clear_session.parse().unwrap());
    Ok(res)
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/coffee")
        .add("/login", get(login_view))
        .add("/login", post(login_action))
        .add("/setup-2fa", get(setup_2fa_view))
        .add("/setup-2fa", post(setup_2fa_confirm))
        .add("/verify-2fa", get(verify_2fa_view))
        .add("/verify-2fa", post(verify_2fa_action))
        .add("/dashboard", get(dashboard_view))
        .add("/users/{id}/approve", post(approve_user))
        .add("/users/{id}/reject", post(reject_user))
        .add("/logout", get(logout))
}
