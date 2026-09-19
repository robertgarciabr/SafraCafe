use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug)]
pub struct DashboardData {
    pub farms: Vec<String>, // Mock de farms
    pub avg_cost: String,
    pub current_price: String,
    pub total_production: String,
    pub chart_labels: String,
    pub chart_data: String,
}

pub async fn home(
    ViewEngine(v): ViewEngine<TeraView>,
    State(_ctx): State<AppContext>,
) -> Result<Response> {
    // Buscar fazendas do usuário e calcular os dados depois.
    // Por enquanto (MVP placeholder), passaremos mocks ou dados vazios baseados nas tabelas.
    let data = DashboardData {
        farms: vec![],
        avg_cost: "120,50".to_string(),
        current_price: "980,00".to_string(),
        total_production: "150".to_string(),
        chart_labels: "['2022', '2023', '2024']".to_string(),
        chart_data: "[45, 60, 52]".to_string(),
    };
    format::render().view(&v, "home/index.html", data)
}

pub fn routes() -> Routes {
    Routes::new().prefix("/").add("/", get(home))
}
