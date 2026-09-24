use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;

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

/// Honeypot de segurança: qualquer crawler, scanner ou invasor curioso que buscar por /admin
/// cai diretamente no Rick Roll ("Never Gonna Give You Up") no YouTube.
pub async fn admin_honeypot() -> Result<Response> {
    tracing::warn!(
        "🚨 Honeypot /admin acionado por scanner ou invasor! Redirecionando para Rick Astley."
    );
    Ok(
        axum::response::Redirect::temporary("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
            .into_response(),
    )
}

pub fn routes() -> Routes {
    Routes::new()
        .add("/login", get(login_view))
        .add("/register", get(register_view))
        .add("/privacidade", get(privacy_view))
        .add("/termos", get(terms_view))
        .add("/admin", get(admin_honeypot))
        .add("/admin/{*path}", get(admin_honeypot))
}
