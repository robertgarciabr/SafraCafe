use axum::{
    extract::OriginalUri,
    http::{HeaderMap, Method},
    routing::any,
};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;

use crate::models::admin_access_attempts::{self, AttemptInput};

pub async fn login_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(_ctx): State<AppContext>,
) -> Result<Response> {
    format::render().view(&v, "auth/login.html", serde_json::json!({}))
}

pub async fn register_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(_ctx): State<AppContext>,
) -> Result<Response> {
    format::render().view(&v, "auth/register.html", serde_json::json!({}))
}

pub async fn account_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(_ctx): State<AppContext>,
) -> Result<Response> {
    format::render().view(&v, "account/index.html", serde_json::json!({}))
}

pub async fn privacy_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(_ctx): State<AppContext>,
) -> Result<Response> {
    format::render().view(&v, "legal/privacidade.html", serde_json::json!({}))
}

pub async fn terms_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(_ctx): State<AppContext>,
) -> Result<Response> {
    format::render().view(&v, "legal/termos.html", serde_json::json!({}))
}

fn header_text(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
}

/// IP de origem e de onde ele veio, para o log do honeypot.
/// O Caddy grava em `X-Forwarded-For` só o IP real do visitante (`{client_ip}`): usa o
/// `CF-Connecting-IP` apenas quando a conexão vem de um IP da Cloudflare, então o valor não
/// é forjável. Por isso vale o último valor; `CF-Connecting-IP` é ignorado aqui.
fn request_origin(headers: &HeaderMap) -> (String, &'static str) {
    let non_empty = |s: String| Some(s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(xff) = header_text(headers, "x-forwarded-for") {
        if let Some(last) = xff.split(',').next_back().map(str::trim) {
            if !last.is_empty() {
                return (last.to_string(), "x-forwarded-for");
            }
        }
    }
    if let Some(ip) = header_text(headers, "x-real-ip").and_then(non_empty) {
        return (ip, "x-real-ip");
    }
    ("desconhecido".to_string(), "nenhum")
}

/// Honeypot de segurança: qualquer crawler, scanner ou invasor curioso que buscar por /admin
/// cai no Rick Roll ("Never Gonna Give You Up") no YouTube, e cada acesso (qualquer método)
/// fica registrado em `admin_access_attempts` para o painel `/coffee`.
pub async fn admin_honeypot(
    State(ctx): State<AppContext>,
    method: Method,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
) -> Result<Response> {
    let (ip, ip_source) = request_origin(&headers);
    tracing::warn!(
        ip = %ip,
        ip_source,
        method = %method,
        path = %uri.path(),
        "🚨 Honeypot /admin acionado por scanner ou invasor! Redirecionando para Rick Astley."
    );

    let input = AttemptInput {
        ip,
        ip_source: ip_source.to_string(),
        forwarded_for: header_text(&headers, "x-forwarded-for"),
        method: method.to_string(),
        path: uri.path().to_string(),
        query: uri.query().map(str::to_string),
        user_agent: header_text(&headers, "user-agent"),
        referer: header_text(&headers, "referer"),
        accept_language: header_text(&headers, "accept-language"),
        country: header_text(&headers, "cf-ipcountry"),
        cf_ray: header_text(&headers, "cf-ray"),
        host: header_text(&headers, "host"),
    };
    // Falha ao gravar nunca impede o redirecionamento da armadilha.
    if let Err(e) = admin_access_attempts::Model::record(&ctx.db, input).await {
        tracing::error!(error = %e, "falha ao gravar tentativa no honeypot /admin");
    }

    Ok(
        axum::response::Redirect::temporary("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
            .into_response(),
    )
}

pub fn routes() -> Routes {
    Routes::new()
        .add("/login", get(login_view))
        .add("/register", get(register_view))
        .add("/conta", get(account_view))
        .add("/privacidade", get(privacy_view))
        .add("/termos", get(terms_view))
        .add("/admin", any(admin_honeypot))
        .add("/admin/{*path}", any(admin_honeypot))
}
