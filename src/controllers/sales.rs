use loco_rs::prelude::*;
use loco_rs::controller::views::engine::TeraView;
use serde::{Deserialize, Serialize};

pub async fn index(ViewEngine(v): ViewEngine<TeraView>, State(_ctx): State<AppContext>) -> Result<Response> {
    let context = serde_json::json!({});
    format::render().view(&v, "sales/index.html", context)
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("sales")
        .add("/", get(index))
}
