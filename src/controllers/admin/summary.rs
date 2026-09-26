//! Resumo do painel: números do SaaS, fila de homologação (cadastros pendentes) e indicadores da região.

use axum::{
    extract::State,
    response::{IntoResponse, Redirect, Response},
};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::Serialize;

use super::accounts::build_views;
use super::{get_authenticated_admin, layout_context, merge};
use crate::models::_entities::{farms, harvests, price_quotes, sales};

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

    let (pending, others): (Vec<_>, Vec<_>) = build_views(&ctx)
        .await?
        .into_iter()
        .partition(|u| u.status == "pending");
    let counts = serde_json::json!({
        "total": pending.len() + others.len(),
        "pending": pending.len(),
        "approved": others.iter().filter(|u| u.status == "approved").count(),
        "suspended": others.iter().filter(|u| u.status == "suspended").count(),
    });

    // Agregações macroeconômicas do SaaS
    let all_farms = farms::Entity::find().all(&ctx.db).await?;
    let all_harvests = harvests::Entity::find().all(&ctx.db).await?;
    let all_sales = sales::Entity::find().all(&ctx.db).await?;
    let total_bags_sold: i64 = all_sales.iter().map(|s| s.bags_sold).sum();
    let total_revenue_brl: f32 = all_sales.iter().map(|s| s.bags_sold as f32 * s.price).sum();

    // Cotações mais recentes
    let last_quote = |tipo: &'static str| {
        let db = ctx.db.clone();
        async move {
            price_quotes::Entity::find()
                .filter(price_quotes::Column::CoffeeType.eq(tipo))
                .order_by_desc(price_quotes::Column::Date)
                .one(&db)
                .await
                .map(|q| q.map(|q| q.price_per_bag).unwrap_or(0.0))
        }
    };
    let metrics = MacroMetrics {
        total_farms_area: all_farms.iter().map(|f| f.total_area).sum(),
        total_bags_harvested: all_harvests.iter().filter_map(|h| h.bags_harvested).sum(),
        total_bags_sold,
        total_revenue_brl,
        average_sale_price: if total_bags_sold > 0 {
            total_revenue_brl / (total_bags_sold as f32)
        } else {
            0.0
        },
        conilon_quote: last_quote("Conilon").await?,
        arabica_quote: last_quote("Arabica").await?,
    };

    let base = layout_context(&ctx, &admin, "resumo").await?;
    format::render().view(
        &v,
        "admin/summary.html",
        merge(
            base,
            serde_json::json!({
                "pending_users": pending,
                "counts": counts,
                "metrics": metrics,
            }),
        ),
    )
}
