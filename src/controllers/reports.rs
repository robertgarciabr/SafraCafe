use crate::models::users::Session;
use axum::http::header;
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

use crate::models::_entities::{costs, farms, harvests, plots, sales, users};

fn csv_text(value: &str) -> String {
    let risky = value
        .trim_start_matches(char::is_whitespace)
        .chars()
        .next()
        .is_some_and(|c| matches!(c, '=' | '+' | '-' | '@' | '＝' | '＋' | '－' | '＠'))
        || value.starts_with(['\t', '\r', '\n']);
    let prefix = if risky { "'" } else { "" };
    format!("\"{}{}\"", prefix, value.replace('"', "\"\""))
}

async fn get_user_id(ctx: &AppContext, auth: &Session) -> Result<i64> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    Ok(user.id)
}

/// Página visual do centro de relatórios com filtros e exportações
pub async fn reports_view(
    ViewEngine(v): ViewEngine<TeraView>,
    auth: Session,
    State(ctx): State<AppContext>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
    let farm_ids: Vec<i64> = user_farms.iter().map(|f| f.id).collect();

    let user_plots = plots::Entity::find()
        .filter(plots::Column::FarmId.is_in(farm_ids.clone()))
        .all(&ctx.db)
        .await?;

    let user_harvests = harvests::Entity::find()
        .filter(harvests::Column::PlotId.is_in(user_plots.iter().map(|p| p.id).collect::<Vec<_>>()))
        .all(&ctx.db)
        .await?;

    let user_costs = costs::Entity::find()
        .filter(costs::Column::FarmId.is_in(farm_ids))
        .all(&ctx.db)
        .await?;

    let total_costs: f32 = user_costs.iter().map(|c| c.amount).sum();
    let total_bags: i64 = user_harvests.iter().filter_map(|h| h.bags_harvested).sum();

    let context = serde_json::json!({
        "farms_count": user_farms.len(),
        "plots_count": user_plots.len(),
        "total_bags": total_bags,
        "total_costs": total_costs,
    });

    format::render().view(&v, "reports/index.html", context)
}

/// Exportação CSV de Lançamentos de Custos (com validação estrita de IDOR)
pub async fn export_costs_csv(auth: Session, State(ctx): State<AppContext>) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
    let farm_ids: Vec<i64> = user_farms.iter().map(|f| f.id).collect();

    let user_costs = costs::Entity::find()
        .filter(costs::Column::FarmId.is_in(farm_ids))
        .all(&ctx.db)
        .await?;

    let mut csv_content = String::from(
        "id,data,safra,etapa_ciclo,tipo_custo,categoria,valor,fazenda_id,talhao_id,descricao\n",
    );
    for c in user_costs {
        let desc = c.description.unwrap_or_default();
        let plot_str = c
            .plot_id
            .map(|p| p.to_string())
            .unwrap_or_else(|| "Geral".to_string());
        csv_content.push_str(&format!(
            "{},{},{},{},{},{},{:.2},{},{},{}\n",
            c.id,
            c.date,
            csv_text(&c.crop_year),
            csv_text(&c.crop_stage),
            csv_text(&c.cost_type),
            csv_text(&c.category),
            c.amount,
            c.farm_id,
            plot_str,
            csv_text(&desc)
        ));
    }

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        "text/csv; charset=utf-8".parse().unwrap(),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        "attachment; filename=\"safracafe_custos.csv\""
            .parse()
            .unwrap(),
    );

    Ok((headers, csv_content).into_response())
}

/// Exportação CSV de Histórico de Vendas (com validação estrita de IDOR)
pub async fn export_sales_csv(auth: Session, State(ctx): State<AppContext>) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
    let farm_ids: Vec<i64> = user_farms.iter().map(|f| f.id).collect();

    let user_plots = plots::Entity::find()
        .filter(plots::Column::FarmId.is_in(farm_ids))
        .all(&ctx.db)
        .await?;
    let plot_ids: Vec<i64> = user_plots.iter().map(|p| p.id).collect();

    let user_harvests = harvests::Entity::find()
        .filter(harvests::Column::PlotId.is_in(plot_ids))
        .all(&ctx.db)
        .await?;
    let harvest_ids: Vec<i64> = user_harvests.iter().map(|h| h.id).collect();

    let user_sales = sales::Entity::find()
        .filter(sales::Column::HarvestId.is_in(harvest_ids))
        .all(&ctx.db)
        .await?;

    let mut csv_content = String::from(
        "id,data,colheita_id,comprador_id,sacas_vendidas,preco_unitario,valor_total\n",
    );
    for s in user_sales {
        let total = (s.bags_sold as f32) * s.price;
        csv_content.push_str(&format!(
            "{},{},{},{},{},{:.2},{:.2}\n",
            s.id, s.date, s.harvest_id, s.buyer_id, s.bags_sold, s.price, total
        ));
    }

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        "text/csv; charset=utf-8".parse().unwrap(),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        "attachment; filename=\"safracafe_vendas.csv\""
            .parse()
            .unwrap(),
    );

    Ok((headers, csv_content).into_response())
}

/// Exportação CSV de Colheitas (com validação estrita de IDOR)
pub async fn export_harvests_csv(
    auth: Session,
    State(ctx): State<AppContext>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;

    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
    let farm_ids: Vec<i64> = user_farms.iter().map(|f| f.id).collect();

    let user_plots = plots::Entity::find()
        .filter(plots::Column::FarmId.is_in(farm_ids))
        .all(&ctx.db)
        .await?;
    let plot_ids: Vec<i64> = user_plots.iter().map(|p| p.id).collect();

    let user_harvests = harvests::Entity::find()
        .filter(harvests::Column::PlotId.is_in(plot_ids))
        .all(&ctx.db)
        .await?;

    let mut csv_content =
        String::from("id,ano_safra,talhao_id,sacas_colhidas,tipo_colheita,inicio,fim\n");
    for h in user_harvests {
        let bags = h.bags_harvested.unwrap_or(0);
        let h_type = h.harvest_type.unwrap_or_else(|| "Manual".to_string());
        let start = h
            .start_date
            .map(|d| d.to_string())
            .unwrap_or_else(|| "-".to_string());
        let end = h
            .end_date
            .map(|d| d.to_string())
            .unwrap_or_else(|| "-".to_string());
        csv_content.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            h.id, h.year, h.plot_id, bags, csv_text(&h_type), start, end
        ));
    }

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        "text/csv; charset=utf-8".parse().unwrap(),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        "attachment; filename=\"safracafe_colheitas.csv\""
            .parse()
            .unwrap(),
    );

    Ok((headers, csv_content).into_response())
}

/// Exportação do Livro Caixa Digital do Produtor Rural (LCDPR - Receita Federal)
pub async fn export_lcdpr(auth: Session, State(ctx): State<AppContext>) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;

    let user_farms = farms::Entity::find()
        .filter(farms::Column::UserId.eq(user_id))
        .all(&ctx.db)
        .await?;
    let farm_ids: Vec<i64> = user_farms.iter().map(|f| f.id).collect();

    let user_plots = plots::Entity::find()
        .filter(plots::Column::FarmId.is_in(farm_ids.clone()))
        .all(&ctx.db)
        .await?;
    let plot_ids: Vec<i64> = user_plots.iter().map(|p| p.id).collect();

    let user_harvests = harvests::Entity::find()
        .filter(harvests::Column::PlotId.is_in(plot_ids))
        .all(&ctx.db)
        .await?;
    let harvest_ids: Vec<i64> = user_harvests.iter().map(|h| h.id).collect();

    let user_costs = costs::Entity::find()
        .filter(costs::Column::FarmId.is_in(farm_ids))
        .all(&ctx.db)
        .await?;

    let user_sales = sales::Entity::find()
        .filter(sales::Column::HarvestId.is_in(harvest_ids))
        .all(&ctx.db)
        .await?;

    let mut out = String::new();

    // Registro 0000: Abertura do Arquivo Digital e Identificação da Pessoa Física
    out.push_str(&format!(
        "0000|LCDPR|0013|00000000000|{}|0|01012024|31122024\r\n",
        user.name
    ));

    // Registro 0030: Cadastro dos Imóveis Rurais
    for f in &user_farms {
        out.push_str(&format!(
            "0030|{}|BR|00000000|{}|ES|{:.2}|1\r\n",
            f.id, f.name, f.total_area
        ));
    }

    // Registro Q100: Demonstrativo da Atividade Rural (Entradas e Saídas Cronológicas)
    // 1. Despesas / Custos (Tipo Saída = 2)
    for c in &user_costs {
        let date_str = c.date.to_string().replace('-', "");
        let desc = c.description.as_deref().unwrap_or(&c.category);
        out.push_str(&format!(
            "Q100|{}|{}|{}|{}|{}|2|{:.2}|D\r\n",
            date_str,
            c.farm_id,
            c.plot_id.unwrap_or(0),
            desc,
            c.id,
            c.amount
        ));
    }

    // 2. Receitas / Vendas de Café (Tipo Entrada = 1)
    for s in &user_sales {
        let date_str = s.date.to_string().replace('-', "");
        let total = (s.bags_sold as f32) * s.price;
        out.push_str(&format!(
            "Q100|{}|{}|{}|Venda de Café {} scs|{}|1|{:.2}|C\r\n",
            date_str, s.harvest_id, s.buyer_id, s.bags_sold, s.id, total
        ));
    }

    // Registro 9999: Encerramento do Arquivo Digital
    out.push_str("9999|FIM|SAFRACAFE\r\n");

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        "text/plain; charset=utf-8".parse().unwrap(),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        "attachment; filename=\"safracafe_lcdpr.txt\""
            .parse()
            .unwrap(),
    );

    Ok((headers, out).into_response())
}

pub fn routes() -> Routes {
    Routes::new()
        .add("/reports", get(reports_view))
        .add("/api/reports/costs.csv", get(export_costs_csv))
        .add("/api/reports/sales.csv", get(export_sales_csv))
        .add("/api/reports/harvests.csv", get(export_harvests_csv))
        .add("/api/reports/lcdpr.txt", get(export_lcdpr))
}
