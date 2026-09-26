use axum::{
    extract::{Form, Path, State},
    http::header,
    response::{IntoResponse, Redirect, Response},
};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::{Deserialize, Serialize};
use totp_rs::{Algorithm, Builder, Secret};

use crate::models::admin_access_attempts::{self as attempts, looks_automated};
use crate::models::{
    _entities::{admin_totp_secrets, farms, harvests, price_quotes, sales, users},
    users::{ROLE_MASTER, STATUS_APPROVED, STATUS_PENDING, STATUS_REJECTED},
};

const COFFEE_COOKIE: &str = "coffee_auth_session";
const COFFEE_PENDING_COOKIE: &str = "coffee_2fa_pending";

/// Padrões Estritos OWASP / NIST para Interfaces Administrativas:
/// - Absolute Lifetime: 2 horas (7200s)
/// - Idle Inactivity Timeout: 30 minutos (1800s)
/// - 2FA Challenge Window: 2 minutos (120s)
const ADMIN_SESSION_ABSOLUTE_LIFETIME: u64 = 7200; // 2 horas
const ADMIN_IDLE_TIMEOUT_SECONDS: i64 = 1800; // 30 minutos de inatividade
const ADMIN_2FA_CHALLENGE_TIMEOUT: u64 = 120; // 2 minutos para desafio TOTP

#[derive(Debug, Deserialize)]
pub struct AdminLoginParams {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct TotpVerifyParams {
    pub code: String,
}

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

    let user = users::Model::find_by_pid(&ctx.db, &claims.claims.pid)
        .await
        .ok()?;
    if !user.is_master() {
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
fn get_pending_admin_pid(ctx: &AppContext, headers: &axum::http::HeaderMap) -> Option<String> {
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

    Some(claims.claims.pid)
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
    let Some(pid) = get_pending_admin_pid(&ctx, &headers) else {
        return Ok(Redirect::to("/coffee").into_response());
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
    let Some(pid) = get_pending_admin_pid(&ctx, &headers) else {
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
    let Some(pid) = get_pending_admin_pid(&ctx, &headers) else {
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
    let Some(pid) = get_pending_admin_pid(&ctx, &headers) else {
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
    let mut claims = serde_json::Map::new();
    claims.insert("role".into(), ROLE_MASTER.into());
    let session_jwt = loco_rs::auth::jwt::JWT::new(&jwt_config.secret)
        .generate_token(
            ADMIN_SESSION_ABSOLUTE_LIFETIME,
            user.pid.to_string(),
            claims,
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

#[derive(Serialize)]
pub struct AdminUserView {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub role: String,
    pub approval_status: String,
    pub subscription_plan: String,
    pub subscription_status: String,
    pub failed_login_attempts: i64,
    pub is_locked: bool,
    pub created_at: String,
    pub farms_summary: String,
    pub total_area_ha: f32,
}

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

const HONEYPOT_TOP_IPS: usize = 15;
const HONEYPOT_RECENT: usize = 100;

/// Monta os dados da seção "Tentativas em /admin" (horário de Brasília, UTC-3).
/// `rows` vem da mais nova para a mais antiga.
fn honeypot_context(rows: &[attempts::Model]) -> serde_json::Value {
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

#[derive(Serialize)]
pub struct MacroMetrics {
    pub total_farms_area: f32,
    pub total_bags_harvested: i64,
    pub total_bags_sold: i64,
    pub total_revenue_brl: f32,
    pub average_sale_price: f32,
    pub conilon_quote: f32,
    pub arabica_quote: f32,
}

/// GET /coffee/dashboard
pub async fn dashboard_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let all_users = users::Entity::find()
        .order_by_desc(users::Column::CreatedAt)
        .all(&ctx.db)
        .await?;

    let honeypot_rows = attempts::Model::all_newest_first(&ctx.db).await?;
    let honeypot = honeypot_context(&honeypot_rows);

    let all_farms = farms::Entity::find().all(&ctx.db).await?;
    let all_harvests = harvests::Entity::find().all(&ctx.db).await?;
    let all_sales = sales::Entity::find().all(&ctx.db).await?;

    // Agregações Macroeconômicas do SaaS
    let total_farms_area: f32 = all_farms.iter().map(|f| f.total_area).sum();
    let total_bags_harvested: i64 = all_harvests.iter().filter_map(|h| h.bags_harvested).sum();
    let total_bags_sold: i64 = all_sales.iter().map(|s| s.bags_sold).sum();
    let total_revenue_brl: f32 = all_sales.iter().map(|s| s.bags_sold as f32 * s.price).sum();
    let average_sale_price: f32 = if total_bags_sold > 0 {
        total_revenue_brl / (total_bags_sold as f32)
    } else {
        0.0
    };

    // Cotações Mais Recentes
    let conilon_quote = price_quotes::Entity::find()
        .filter(price_quotes::Column::CoffeeType.eq("Conilon"))
        .order_by_desc(price_quotes::Column::Date)
        .one(&ctx.db)
        .await?
        .map(|q| q.price_per_bag)
        .unwrap_or(0.0);

    let arabica_quote = price_quotes::Entity::find()
        .filter(price_quotes::Column::CoffeeType.eq("Arabica"))
        .order_by_desc(price_quotes::Column::Date)
        .one(&ctx.db)
        .await?
        .map(|q| q.price_per_bag)
        .unwrap_or(0.0);

    let metrics = MacroMetrics {
        total_farms_area,
        total_bags_harvested,
        total_bags_sold,
        total_revenue_brl,
        average_sale_price,
        conilon_quote,
        arabica_quote,
    };

    let mut pending_users = Vec::new();
    let mut approved_users = Vec::new();
    let mut security_incidents = Vec::new();

    let now = chrono::Utc::now();

    for u in all_users {
        let is_admin_user = u.role == ROLE_MASTER;
        let is_locked = u.locked_until.map(|lu| lu > now).unwrap_or(false);

        // Fazendas vinculadas a este produtor
        let user_farms: Vec<_> = all_farms.iter().filter(|f| f.user_id == u.id).collect();
        let user_area: f32 = user_farms.iter().map(|f| f.total_area).sum();
        let farms_summary = if user_farms.is_empty() {
            "Sem fazenda vinculada".to_string()
        } else {
            user_farms
                .iter()
                .map(|f| format!("{} ({})", f.name, f.municipality))
                .collect::<Vec<_>>()
                .join(", ")
        };

        let uv = AdminUserView {
            id: u.id,
            name: u.name.clone(),
            email: u.email.clone(),
            role: if is_admin_user {
                "Administrador Mestre".into()
            } else {
                "Produtor Rural".into()
            },
            approval_status: if u.approval_status == STATUS_APPROVED {
                "Aprovado".into()
            } else if u.approval_status == STATUS_REJECTED {
                "Rejeitado".into()
            } else {
                "Pendente".into()
            },
            subscription_plan: match u.subscription_plan.as_str() {
                "safra_pro" => "Safra Pro".into(),
                "safra_enterprise" => "Cooperativa / Enterprise".into(),
                _ => "Plano Gratuito (Trial)".into(),
            },
            subscription_status: match u.subscription_status.as_str() {
                "active" => "Ativa".into(),
                "past_due" => "Atrasada".into(),
                "canceled" => "Cancelada".into(),
                _ => "Ativa".into(),
            },
            failed_login_attempts: u.failed_login_attempts,
            is_locked,
            created_at: u.created_at.format("%d/%m/%Y %H:%M").to_string(),
            farms_summary,
            total_area_ha: user_area,
        };

        if u.failed_login_attempts > 0 || is_locked {
            security_incidents.push(SecurityIncidentView {
                id: u.id,
                name: u.name,
                email: u.email,
                failed_attempts: u.failed_login_attempts,
                is_locked,
                locked_until: u
                    .locked_until
                    .map(|lu| lu.format("%d/%m/%Y %H:%M").to_string())
                    .unwrap_or_else(|| "-".into()),
            });
        }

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
            "security_incidents": security_incidents,
            "pending_count": pending_users.len(),
            "approved_count": approved_users.len(),
            "metrics": metrics,
            "honeypot": honeypot,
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
        return Ok(Redirect::to("/coffee").into_response());
    };

    let user = users::Entity::find_by_id(id).one(&ctx.db).await?;
    if let Some(user) = user {
        let active = user.into_active_model();
        active.approve(&ctx.db, admin.id).await?;
        tracing::info!(
            user_id = id,
            approver = admin.id,
            "Produtor aprovado com sucesso"
        );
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
        return Ok(Redirect::to("/coffee").into_response());
    };

    // Cadastro pendente recusado = conta apagada (LGPD: sem dado guardado de quem não entrou).
    // Quem já foi aprovado não é apagado por aqui: segue o caminho antigo (marca como recusado).
    if users::Model::delete_if_pending(&ctx.db, id).await? {
        tracing::info!(
            user_id = id,
            approver = admin.id,
            "Cadastro pendente recusado e apagado pelo admin"
        );
    } else if let Some(user) = users::Entity::find_by_id(id).one(&ctx.db).await? {
        let active = user.into_active_model();
        active.reject(&ctx.db, admin.id).await?;
        tracing::info!(
            user_id = id,
            approver = admin.id,
            "Produtor rejeitado pelo admin"
        );
    }

    Ok(Redirect::to("/coffee/dashboard").into_response())
}

/// POST /coffee/users/{id}/suspend
pub async fn suspend_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let user = users::Entity::find_by_id(id).one(&ctx.db).await?;
    if let Some(user) = user {
        let mut active = user.into_active_model();
        active.approval_status = ActiveValue::set(STATUS_REJECTED.to_string());
        active.update(&ctx.db).await?;
        tracing::warn!(
            user_id = id,
            operator = admin.id,
            "Acesso do produtor suspenso"
        );
    }

    Ok(Redirect::to("/coffee/dashboard").into_response())
}

/// POST /coffee/users/{id}/unlock
pub async fn unlock_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let user = users::Entity::find_by_id(id).one(&ctx.db).await?;
    if let Some(user) = user {
        let mut active = user.into_active_model();
        active.failed_login_attempts = ActiveValue::set(0);
        active.locked_until = ActiveValue::set(None);
        active.update(&ctx.db).await?;
        tracing::info!(
            user_id = id,
            operator = admin.id,
            "Conta do produtor desbloqueada manualmente"
        );
    }

    Ok(Redirect::to("/coffee/dashboard").into_response())
}

/// Corpo das ações destrutivas do painel: a palavra de confirmação (o backend a exige, não só a tela).
#[derive(Deserialize)]
pub struct ConfirmParams {
    #[serde(default)]
    pub confirmation: String,
}

/// POST /coffee/users/{id}/delete
/// Exclui de vez o usuário (aprovado, suspenso ou recusado) e todos os dados dele, com a anotação anônima
/// de conta apagada (uma restauração de backup não a traz de volta). A conta mestre nunca é excluída.
pub async fn delete_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
    Form(params): Form<ConfirmParams>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if params.confirmation.trim() != "EXCLUIR" {
        return Ok(Redirect::to("/coffee/dashboard").into_response());
    }
    if let Some(user) = users::Entity::find_by_id(id).one(&ctx.db).await? {
        if user.is_master() {
            tracing::warn!(user_id = id, operator = admin.id, "Tentativa de excluir a conta mestre pelo painel: recusada");
        } else {
            let pid = user.pid;
            user.delete_with_data(&ctx.db).await?;
            crate::models::deleted_accounts::record_now(&pid);
            tracing::warn!(user_id = id, operator = admin.id, "Usuário excluído pelo admin, com todos os dados");
        }
    }
    Ok(Redirect::to("/coffee/dashboard").into_response())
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
        return Ok(Redirect::to("/coffee/dashboard").into_response());
    }
    let res = crate::models::_entities::admin_access_attempts::Entity::delete_many()
        .exec(&ctx.db)
        .await?;
    tracing::warn!(operator = admin.id, apagadas = res.rows_affected, "Log do honeypot /admin apagado pelo admin");
    Ok(Redirect::to("/coffee/dashboard").into_response())
}

/// POST /coffee/users/{id}/plan
#[derive(Deserialize)]
pub struct PlanUpdateParams {
    pub plan: String,
}

pub async fn update_user_plan(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
    Form(params): Form<PlanUpdateParams>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let user = users::Entity::find_by_id(id).one(&ctx.db).await?;
    if let Some(user) = user {
        let mut active = user.into_active_model();
        active.subscription_plan = ActiveValue::set(params.plan.clone());
        active.update(&ctx.db).await?;
        tracing::info!(
            user_id = id,
            operator = admin.id,
            plan = params.plan,
            "Plano de assinatura do produtor atualizado"
        );
    }

    Ok(Redirect::to("/coffee/dashboard").into_response())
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

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/coffee")
        .add("/", get(login_view))
        .add("/", post(login_action))
        .add("/login", get(login_legacy))
        .add("/setup-2fa", get(setup_2fa_view))
        .add("/setup-2fa", post(setup_2fa_confirm))
        .add("/verify-2fa", get(verify_2fa_view))
        .add("/verify-2fa", post(verify_2fa_action))
        .add("/dashboard", get(dashboard_view))
        .add("/users/{id}/approve", post(approve_user))
        .add("/users/{id}/reject", post(reject_user))
        .add("/users/{id}/suspend", post(suspend_user))
        .add("/users/{id}/unlock", post(unlock_user))
        .add("/users/{id}/plan", post(update_user_plan))
        .add("/users/{id}/delete", post(delete_user))
        .add("/honeypot/clear", post(clear_honeypot))
        .add("/logout", get(logout))
}
