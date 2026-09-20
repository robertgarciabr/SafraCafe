use sea_orm::prelude::DateTimeWithTimeZone;
use ts_rs::TS;

// ── PriceQuote ────────────────────────────────────────────────────────────────

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct PriceQuoteDto {
    #[ts(type = "number")]
    pub id: i64,
    pub coffee_type: String,
    pub price_per_bag: f32,
    pub date: String,
    pub source: String,
    #[ts(type = "number")]
    pub buyer_id: i64,
    #[ts(type = "string")]
    pub created_at: DateTimeWithTimeZone,
}

impl From<crate::models::_entities::price_quotes::Model> for PriceQuoteDto {
    fn from(m: crate::models::_entities::price_quotes::Model) -> Self {
        Self {
            id: m.id,
            coffee_type: m.coffee_type,
            price_per_bag: m.price_per_bag,
            date: m.date.to_string(),
            source: m.source,
            buyer_id: m.buyer_id,
            created_at: m.created_at,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct CreatePriceQuote {
    pub coffee_type: String,
    pub price_per_bag: f32,
    pub date: String,
    pub source: String,
    pub buyer_id: i64,
}

#[derive(serde::Serialize, serde::Deserialize, TS, Clone, Debug)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct QuoteHistoryPoint {
    pub date: String,
    pub conilon_price: Option<f32>,
    pub arabica_price: Option<f32>,
}

#[derive(serde::Serialize, serde::Deserialize, TS, Clone, Debug)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct QuoteMarketStats {
    pub min_price: f32,
    pub max_price: f32,
    pub avg_price: f32,
    pub variation_pct: f32,
}

#[derive(serde::Serialize, serde::Deserialize, TS, Clone, Debug)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct QuoteHistoryResponse {
    pub period_days: u32,
    pub history: Vec<QuoteHistoryPoint>,
    pub conilon_stats: Option<QuoteMarketStats>,
    pub arabica_stats: Option<QuoteMarketStats>,
    pub break_even: Option<f32>,
}


// ── Sale ──────────────────────────────────────────────────────────────────────

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct SaleDto {
    #[ts(type = "number")]
    pub id: i64,
    pub bags_sold: i64,
    pub price: f32,
    pub total: f32,
    pub date: String,
    #[ts(type = "number")]
    pub harvest_id: i64,
    #[ts(type = "number")]
    pub buyer_id: i64,
    pub buyer_name: Option<String>,
    #[ts(type = "string")]
    pub created_at: DateTimeWithTimeZone,
}

impl SaleDto {
    pub fn from_model(
        m: crate::models::_entities::sales::Model,
        buyer_name: Option<String>,
    ) -> Self {
        let total = m.bags_sold as f32 * m.price;
        Self {
            id: m.id,
            bags_sold: m.bags_sold,
            price: m.price,
            total,
            date: m.date.to_string(),
            harvest_id: m.harvest_id,
            buyer_id: m.buyer_id,
            buyer_name,
            created_at: m.created_at,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct CreateSale {
    pub bags_sold: i64,
    pub price: f32,
    pub date: String,
    pub harvest_id: i64,
    pub buyer_id: i64,
}

// ── Resumo da tela de Comercialização ─────────────────────────────────────────

#[derive(serde::Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../frontend/src/bindings/")]
pub struct SalesSummaryDto {
    pub latest_quote_price: f32,
    pub latest_quote_date: String,
    pub conilon_price: f32,
    pub conilon_date: String,
    pub arabica_price: f32,
    pub arabica_date: String,
    pub available_bags: i64,
    pub total_revenue: f32,
}
