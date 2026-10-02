//! Resumo do painel: números do SaaS, fila de homologação (cadastros pendentes) e indicadores da região.

use axum::{
    extract::State,
    response::{IntoResponse, Redirect, Response},
};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, ConnectionTrait, DbBackend, EntityTrait, QueryFilter, QueryOrder, Statement};
use serde::Serialize;

use super::accounts::build_views;
use super::{get_authenticated_admin, layout_context, merge};
use crate::models::_entities::{buyers, price_quotes};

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

    // O painel só precisa dos totais; cada tabela é agregada uma vez no SQLite.
    let totals = ctx.db.query_one_raw(Statement::from_string(
        DbBackend::Sqlite,
        "SELECT f.area, h.bags, s.sold, s.revenue
         FROM (SELECT COALESCE(SUM(total_area), 0.0) AS area FROM farms) f
         CROSS JOIN (SELECT COALESCE(SUM(bags_harvested), 0) AS bags FROM harvests) h
         CROSS JOIN (SELECT COALESCE(SUM(bags_sold), 0) AS sold,
                            COALESCE(SUM(bags_sold * price), 0.0) AS revenue FROM sales) s",
    )).await?.ok_or_else(|| Error::string("Não foi possível calcular os indicadores."))?;
    let total_farms_area = totals.try_get_by_index::<f64>(0)? as f32;
    let total_bags_harvested = totals.try_get_by_index::<i64>(1)?;
    let total_bags_sold = totals.try_get_by_index::<i64>(2)?;
    let total_revenue_brl = totals.try_get_by_index::<f64>(3)? as f32;

    // Os preços exibidos vêm somente das séries físicas globais, nunca de um comprador particular.
    let market_ids: Vec<i64> = buyers::Entity::find()
        .filter(buyers::Column::UserId.is_null())
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|buyer| buyer.id)
        .collect();
    let last_quote = |tipo: &'static str| {
        let db = ctx.db.clone();
        let ids = market_ids.clone();
        async move {
            price_quotes::Entity::find()
                .filter(price_quotes::Column::BuyerId.is_in(ids))
                .filter(price_quotes::Column::CoffeeType.eq(tipo))
                .order_by_desc(price_quotes::Column::Date)
                .one(&db)
                .await
                .map(|q| q.map(|q| q.price_per_bag).unwrap_or(0.0))
        }
    };
    let metrics = MacroMetrics {
        total_farms_area,
        total_bags_harvested,
        total_bags_sold,
        total_revenue_brl,
        average_sale_price: if total_bags_sold > 0 {
            total_revenue_brl / (total_bags_sold as f32)
        } else {
            0.0
        },
        conilon_quote: last_quote("Conilon Tipo 7/8 (Espírito Santo)").await?,
        arabica_quote: last_quote(crate::workers::fetch_quotes::ARABICA_ES_TYPE).await?,
    };

    // Sistema: tamanho do banco, backups e tempo no ar
    let db_size = crate::backups::db_path_from_uri(&ctx.config.database.uri)
        .and_then(|p| std::fs::metadata(p).ok())
        .map_or_else(|| "—".to_string(), |m| crate::backups::human_size(m.len()));
    let lista = crate::backups::list(&crate::backups::dir()).unwrap_or_default();
    let br = chrono::FixedOffset::west_opt(3 * 3600).expect("UTC-3 válido");
    let last_backup = lista.iter().find(|b| !b.pre_restore).map_or_else(
        || "nenhum encontrado".to_string(),
        |b| b.modified.with_timezone(&br).format("%d/%m/%Y %H:%M").to_string(),
    );
    let sistema = serde_json::json!({
        "db_size": db_size,
        "backups": lista.len(),
        "last_backup": last_backup,
        "uptime": super::uptime_text(),
    });

    let base = layout_context(&ctx, &admin, "resumo").await?;
    format::render().view(
        &v,
        "admin/summary.html",
        merge(
            base,
            serde_json::json!({
                "pending_users": pending,
                "counts": counts,
                "sistema": sistema,
                "metrics": metrics,
            }),
        ),
    )
}

/// POST /coffee/price-quotes/refresh
/// O botão "Sincronizar Mercado" fica no painel admin, mas `/api/price-quotes/refresh`
/// exige o login de produtor (`auth_token`); o admin só tem `coffee_auth_session`, então
/// dava sempre 401. Esta rota reusa o mesmo worker, protegida pelo login do admin.
/// Redireciona com âncora (#sincronizar-mercado) pro navegador rolar de volta até o botão
/// (o form usa navegação nativa via hx-disable, que senão jogaria a página pro topo).
pub async fn refresh_market(
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    if get_authenticated_admin(&ctx, &headers).await.is_none() {
        return Ok(Redirect::to("/coffee").into_response());
    }
    crate::workers::fetch_quotes::Worker::execute_fetch_and_store(&ctx).await?;
    Ok(Redirect::to("/coffee/dashboard#sincronizar-mercado").into_response())
}
