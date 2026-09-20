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

pub fn routes() -> Routes {
    Routes::new()
        .add("/login", get(login_view))
        .add("/register", get(register_view))
}
