use crate::models::users::Session;
use axum::http::StatusCode;
use loco_rs::prelude::*;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter, QueryOrder,
    Set, SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use serde::Deserialize;

use crate::{
    dtos::{
        common::{ApiError, Page},
        sales::{
            CreatePriceQuote, CreateSale, PriceQuoteDto, QuoteHistoryPoint, QuoteHistoryResponse,
            QuoteMarketStats, SaleDto, SalesSummaryDto,
        },
    },
    models::_entities::{
        buyers, harvests,
        price_quotes::{self, Column as PqCol, Entity as PqEntity},
        sales::{self, Column as SaleCol, Entity as SaleEntity},
    },
};
use crate::workers::fetch_quotes::ARABICA_ES_TYPE;

/// 404 padronizado
fn not_found(message: &str) -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(ApiError {
            code: "not_found".into(),
            message: message.into(),
            details: None,
        }),
    )
        .into_response()
}

async fn get_user(
    ctx: &AppContext,
    auth: &Session,
) -> Result<crate::models::_entities::users::Model> {
    let user =
        crate::models::_entities::users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    Ok(user)
}

async fn market_buyer_ids(ctx: &AppContext) -> Result<Vec<i64>> {
    Ok(buyers::Entity::find()
        .filter(buyers::Column::UserId.is_null())
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(|buyer| buyer.id)
        .collect())
}

// ─── Resumo ──────────────────────────────────────────────────────────────────

/// GET /api/sales/summary
/// Retorna: última cotação, sacas disponíveis e total faturado do produtor autenticado.
#[debug_handler]
async fn summary(auth: Session, State(ctx): State<AppContext>) -> Result<Json<SalesSummaryDto>> {
    let user = get_user(&ctx, &auth).await?;
    let user_harvest_ids = user.get_harvest_ids(&ctx.db).await?;
    let market_ids = market_buyer_ids(&ctx).await?;

    // Busca as cotações mais recentes de cada tipo no banco
    let conilon_quote = PqEntity::find()
        .filter(PqCol::BuyerId.is_in(market_ids.clone()))
        .filter(price_quotes::Column::CoffeeType.eq("Conilon Tipo 7/8 (Espírito Santo)"))
        .order_by_desc(PqCol::Date)
        .one(&ctx.db)
        .await?;

    let arabica_quote = PqEntity::find()
        .filter(PqCol::BuyerId.is_in(market_ids.clone()))
        .filter(price_quotes::Column::CoffeeType.eq(ARABICA_ES_TYPE))
        .order_by_desc(PqCol::Date)
        .one(&ctx.db)
        .await?;

    // Se nenhuma existir, tenta acionar a busca em tempo real
    if conilon_quote.is_none() && arabica_quote.is_none() {
        let _ = crate::workers::fetch_quotes::Worker::execute_fetch_and_store(&ctx).await;
    }

    let market_ids = market_buyer_ids(&ctx).await?;

    let conilon_quote = PqEntity::find()
        .filter(PqCol::BuyerId.is_in(market_ids.clone()))
        .filter(price_quotes::Column::CoffeeType.eq("Conilon Tipo 7/8 (Espírito Santo)"))
        .order_by_desc(PqCol::Date)
        .one(&ctx.db)
        .await?;

    let arabica_quote = PqEntity::find()
        .filter(PqCol::BuyerId.is_in(market_ids))
        .filter(price_quotes::Column::CoffeeType.eq(ARABICA_ES_TYPE))
        .order_by_desc(PqCol::Date)
        .one(&ctx.db)
        .await?;

    let (conilon_price, conilon_date) = conilon_quote
        .map(|q| (q.price_per_bag, q.date.to_string()))
        .unwrap_or((0.0, "-".into()));

    let (arabica_price, arabica_date) = arabica_quote
        .map(|q| (q.price_per_bag, q.date.to_string()))
        .unwrap_or((0.0, "-".into()));

    let latest_price = if conilon_price > 0.0 {
        conilon_price
    } else {
        arabica_price
    };
    let latest_date = if !conilon_date.is_empty() && conilon_date != "-" {
        conilon_date.clone()
    } else {
        arabica_date.clone()
    };

    use sea_orm::{ColumnTrait, QueryFilter};

    // Sacas colhidas apenas das colheitas do usuário
    let total_harvested: i64 = harvests::Entity::find()
        .filter(harvests::Column::Id.is_in(user_harvest_ids.clone()))
        .all(&ctx.db)
        .await?
        .iter()
        .map(|h| h.bags_harvested.unwrap_or(0))
        .sum();

    let user_sales = SaleEntity::find()
        .filter(SaleCol::HarvestId.is_in(user_harvest_ids))
        .all(&ctx.db)
        .await?;

    let total_sold: i64 = user_sales.iter().map(|s| s.bags_sold).sum();
    let available_bags = (total_harvested - total_sold).max(0);

    // Receita total do usuário (sacas × preço por venda)
    let total_revenue: f32 = user_sales
        .iter()
        .map(|s| s.bags_sold as f32 * s.price)
        .sum();

    Ok(Json(SalesSummaryDto {
        latest_quote_price: latest_price,
        latest_quote_date: latest_date,
        conilon_price,
        conilon_date,
        arabica_price,
        arabica_date,
        available_bags,
        total_revenue,
    }))
}

// ─── Vendas (Sales) ──────────────────────────────────────────────────────────

/// GET /api/sales
#[debug_handler]
async fn list_sales(
    auth: Session,
    State(ctx): State<AppContext>,
    Query(pagination): Query<query::PaginationQuery>,
) -> Result<Json<Page<SaleDto>>> {
    use sea_orm::{ColumnTrait, QueryFilter};
    let user = get_user(&ctx, &auth).await?;
    let user_harvest_ids = user.get_harvest_ids(&ctx.db).await?;

    let res = query::paginate(
        &ctx.db,
        SaleEntity::find()
            .filter(SaleCol::HarvestId.is_in(user_harvest_ids))
            .order_by_desc(SaleCol::Date),
        None,
        &pagination,
    )
    .await?;

    // Enriquece cada venda com o nome do comprador
    let mut items: Vec<SaleDto> = Vec::with_capacity(res.page.len());
    for sale in res.page {
        let buyer_name = buyers::Entity::find_by_id(sale.buyer_id)
            .one(&ctx.db)
            .await?
            .map(|b| b.name);
        items.push(SaleDto::from_model(sale, buyer_name));
    }

    Ok(Json(Page {
        items,
        total_pages: res.meta.total_pages,
        page: res.meta.page,
        page_size: res.meta.page_size,
        total_items: res.meta.total_items,
    }))
}

/// GET /api/sales/:id
#[debug_handler]
async fn get_one_sale(
    auth: Session,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let user = get_user(&ctx, &auth).await?;
    let user_harvest_ids = user.get_harvest_ids(&ctx.db).await?;

    let Some(sale) = SaleEntity::find_by_id(id).one(&ctx.db).await? else {
        return Ok(not_found("venda não encontrada"));
    };

    if !user_harvest_ids.contains(&sale.harvest_id) {
        return Ok(not_found("venda não encontrada"));
    }

    let buyer_name = buyers::Entity::find_by_id(sale.buyer_id)
        .one(&ctx.db)
        .await?
        .map(|b| b.name);
    Ok(Json(SaleDto::from_model(sale, buyer_name)).into_response())
}

/// POST /api/sales
#[debug_handler]
async fn create_sale(
    auth: Session,
    State(ctx): State<AppContext>,
    Json(params): Json<CreateSale>,
) -> Result<Response> {
    let user = get_user(&ctx, &auth).await?;
    let user_harvest_ids = user.get_harvest_ids(&ctx.db).await?;

    // Valida que a colheita existe
    if harvests::Entity::find_by_id(params.harvest_id)
        .one(&ctx.db)
        .await?
        .is_none()
    {
        return Ok(not_found("colheita não encontrada"));
    }

    // Valida ownership da colheita (IDOR protection)
    if !user_harvest_ids.contains(&params.harvest_id) {
        return Err(Error::Unauthorized(
            "Acesso negado à colheita informada".to_string(),
        ));
    }

    // Valida que o comprador existe E pertence ao produtor autenticado
    // (buyers agora e isolado por user_id - antes dessa checagem, um
    // produtor podia registrar uma venda referenciando o comprador de
    // outro, um IDOR leve via ausencia de posse na tabela buyers). Checado
    // depois do ownership da colheita para que o erro mais especifico
    // (colheita de outro produtor) continue tendo prioridade.
    match buyers::Entity::find_by_id(params.buyer_id)
        .one(&ctx.db)
        .await?
    {
        Some(b) if b.user_id == Some(user.id) => {}
        _ => return Ok(not_found("comprador não encontrado")),
    }

    if params.bags_sold <= 0 {
        return Err(Error::BadRequest(
            "A quantidade de sacas vendidas deve ser maior que zero".to_string(),
        ));
    }

    if !params.price.is_finite() || params.price <= 0.0 {
        return Err(Error::BadRequest(
            "O preço por saca deve ser maior que zero".to_string(),
        ));
    }

    let date = params
        .date
        .parse::<sea_orm::prelude::Date>()
        .map_err(|_| Error::BadRequest("data inválida (use YYYY-MM-DD)".into()))?;

    // BEGIN IMMEDIATE serializa a leitura do saldo e a inserção entre conexões SQLite.
    let transaction = ctx.db.begin_with_options(TransactionOptions {
        sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
        ..Default::default()
    }).await?;
    let harvest = harvests::Entity::find_by_id(params.harvest_id)
        .one(&transaction)
        .await?
        .ok_or_else(|| Error::NotFound)?;

    let total_harvested = harvest.bags_harvested.unwrap_or(0);
    use sea_orm::{ColumnTrait, QueryFilter};
    let previous_sales = SaleEntity::find()
        .filter(SaleCol::HarvestId.eq(params.harvest_id))
        .all(&transaction)
        .await?;
    let already_sold: i64 = previous_sales.iter().map(|s| s.bags_sold).sum();
    let remaining_bags = total_harvested - already_sold;

    if params.bags_sold > remaining_bags {
        transaction.rollback().await?;
        return Err(Error::BadRequest(format!(
            "Saldo insuficiente na colheita. Disponível para venda: {} sacas, solicitado: {} sacas.",
            remaining_bags.max(0),
            params.bags_sold
        )));
    }

    let item = sales::ActiveModel {
        bags_sold: Set(params.bags_sold),
        price: Set(params.price),
        date: Set(date),
        harvest_id: Set(params.harvest_id),
        buyer_id: Set(params.buyer_id),
        ..Default::default()
    };
    let saved = item.insert(&transaction).await?;
    transaction.commit().await?;
    let buyer_name = buyers::Entity::find_by_id(saved.buyer_id)
        .one(&ctx.db)
        .await?
        .map(|b| b.name);
    Ok((
        StatusCode::CREATED,
        Json(SaleDto::from_model(saved, buyer_name)),
    )
        .into_response())
}

/// DELETE /api/sales/:id
#[debug_handler]
async fn remove_sale(
    auth: Session,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let user = get_user(&ctx, &auth).await?;
    let user_harvest_ids = user.get_harvest_ids(&ctx.db).await?;

    let Some(model) = SaleEntity::find_by_id(id).one(&ctx.db).await? else {
        return Ok(not_found("venda não encontrada"));
    };

    if !user_harvest_ids.contains(&model.harvest_id) {
        return Err(Error::Unauthorized(
            "Acesso negado para excluir esta venda".to_string(),
        ));
    }

    model.into_active_model().delete(&ctx.db).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// ─── Cotações de Preço (Price Quotes) ────────────────────────────────────────

/// GET /api/price-quotes
#[debug_handler]
async fn list_price_quotes(
    _auth: Session,
    State(ctx): State<AppContext>,
    Query(pagination): Query<query::PaginationQuery>,
) -> Result<Json<Page<PriceQuoteDto>>> {
    let res = query::paginate(
        &ctx.db,
        PqEntity::find().order_by_desc(PqCol::Date),
        None,
        &pagination,
    )
    .await?;

    Ok(Json(Page::from_query(res)))
}

/// POST /api/price-quotes
#[debug_handler]
async fn create_price_quote(
    auth: Session,
    State(ctx): State<AppContext>,
    Json(params): Json<CreatePriceQuote>,
) -> Result<Response> {
    let Some(buyer) = buyers::Entity::find_by_id(params.buyer_id)
        .one(&ctx.db)
        .await?
    else {
        return Ok(not_found("comprador não encontrado"));
    };
    if buyer.user_id != Some(auth.user.id) {
        return Ok(not_found("comprador não encontrado"));
    }

    if params.price_per_bag <= 0.0 {
        return Err(Error::BadRequest(
            "O preço por saca deve ser maior que zero".to_string(),
        ));
    }

    if params.coffee_type.trim().is_empty() {
        return Err(Error::BadRequest(
            "O tipo de café é obrigatório".to_string(),
        ));
    }

    let date = params
        .date
        .parse::<sea_orm::prelude::Date>()
        .map_err(|_| Error::BadRequest("data inválida (use YYYY-MM-DD)".into()))?;

    let item = price_quotes::ActiveModel {
        coffee_type: Set(params.coffee_type),
        price_per_bag: Set(params.price_per_bag),
        date: Set(date),
        source: Set(params.source),
        buyer_id: Set(params.buyer_id),
        ..Default::default()
    };
    let saved = item.insert(&ctx.db).await?;
    Ok((StatusCode::CREATED, Json(PriceQuoteDto::from(saved))).into_response())
}

/// POST /api/price-quotes/refresh
#[debug_handler]
async fn refresh_quotes(_auth: Session, State(ctx): State<AppContext>) -> Result<Response> {
    let quote = crate::workers::fetch_quotes::Worker::execute_fetch_and_store(&ctx).await?;
    Ok((
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "success",
            "coffee_type": quote.coffee_type,
            "price_per_bag": quote.price_per_bag,
            "date": quote.date.to_string(),
            "source": quote.source
        })),
    )
        .into_response())
}

/// Query params para histórico de cotações
#[derive(Deserialize, Debug)]
pub struct HistoryQuery {
    pub days: Option<u32>,
}

/// GET /api/price-quotes/history?days=30
#[debug_handler]
async fn get_quote_history(
    auth: Session,
    State(ctx): State<AppContext>,
    Query(query): Query<HistoryQuery>,
) -> Result<Response> {
    let days = query.days.unwrap_or(30).clamp(7, 365);
    let user = get_user(&ctx, &auth).await?;

    // Break-even do produtor para sobreposição no gráfico
    let (break_even_per_bag, _total_cost, total_bags) = user.calculate_breakeven(&ctx.db).await?;
    let break_even = if total_bags > 0 {
        Some(((break_even_per_bag) * 100.0).round() / 100.0)
    } else {
        None
    };

    // Filtra histórico de cotações pelo intervalo de dias
    let start_date = chrono::Local::now().date_naive() - chrono::Duration::days(days as i64);

    let quotes = PqEntity::find()
        .filter(PqCol::BuyerId.is_in(market_buyer_ids(&ctx).await?))
        .filter(
            sea_orm::Condition::any()
                .add(PqCol::CoffeeType.eq("Conilon Tipo 7/8 (Espírito Santo)"))
                .add(PqCol::CoffeeType.eq(ARABICA_ES_TYPE)),
        )
        .filter(price_quotes::Column::Date.gte(start_date))
        .order_by_asc(price_quotes::Column::Date)
        .all(&ctx.db)
        .await?;

    // Agrupa por data
    let mut date_map: std::collections::BTreeMap<String, (Option<f32>, Option<f32>)> =
        std::collections::BTreeMap::new();

    let mut conilon_prices: Vec<f32> = Vec::new();
    let mut arabica_prices: Vec<f32> = Vec::new();

    for q in &quotes {
        let date_str = q.date.to_string();
        let entry = date_map.entry(date_str).or_insert((None, None));
        if q.coffee_type.contains("Conilon") {
            entry.0 = Some(q.price_per_bag);
            conilon_prices.push(q.price_per_bag);
        } else if q.coffee_type == ARABICA_ES_TYPE {
            entry.1 = Some(q.price_per_bag);
            arabica_prices.push(q.price_per_bag);
        }
    }

    let history: Vec<QuoteHistoryPoint> = date_map
        .into_iter()
        .map(|(date, (c_price, a_price))| QuoteHistoryPoint {
            date,
            conilon_price: c_price,
            arabica_price: a_price,
        })
        .collect();

    // Helper para estatísticas
    let calc_stats = |prices: &[f32]| -> Option<QuoteMarketStats> {
        if prices.is_empty() {
            return None;
        }
        let min_price = prices.iter().cloned().fold(f32::INFINITY, f32::min);
        let max_price = prices.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
        let sum: f32 = prices.iter().sum();
        let avg_price = ((sum / prices.len() as f32) * 100.0).round() / 100.0;

        let first = prices.first().unwrap();
        let last = prices.last().unwrap();
        let variation_pct = if *first > 0.0 {
            (((last - first) / first) * 100.0 * 100.0).round() / 100.0
        } else {
            0.0
        };

        Some(QuoteMarketStats {
            min_price,
            max_price,
            avg_price,
            variation_pct,
        })
    };

    let conilon_stats = calc_stats(&conilon_prices);
    let arabica_stats = calc_stats(&arabica_prices);

    let response = QuoteHistoryResponse {
        period_days: days,
        history,
        conilon_stats,
        arabica_stats,
        break_even,
    };

    Ok(Json(response).into_response())
}

// ─── View HTML ───────────────────────────────────────────────────────────────

/// GET /sales  (página Tera)
async fn index(
    ViewEngine(v): ViewEngine<loco_rs::controller::views::engine::TeraView>,
    State(_ctx): State<AppContext>,
) -> Result<Response> {
    format::render().view(&v, "sales/index.html", serde_json::json!({}))
}

// ─── Rotas ───────────────────────────────────────────────────────────────────

pub fn routes() -> Routes {
    Routes::new()
        // Página HTML
        .add("/sales", get(index))
        // API REST montada diretamente nas rotas canônicas
        .add("/api/sales/summary", get(summary))
        .add("/api/sales", get(list_sales))
        .add("/api/sales", post(create_sale))
        .add("/api/sales/{id}", get(get_one_sale))
        .add("/api/sales/{id}", delete(remove_sale))
        .add("/api/price-quotes", get(list_price_quotes))
        .add("/api/price-quotes", post(create_price_quote))
        .add("/api/price-quotes/refresh", post(refresh_quotes))
        .add("/api/price-quotes/history", get(get_quote_history))
}
