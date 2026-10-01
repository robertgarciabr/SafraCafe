use chrono::{Datelike, Local, NaiveDate};
use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};
use serde::{Deserialize, Serialize};

use crate::models::_entities::{
    buyers::{self, Entity as BuyerEntity},
    price_quotes::{self, Entity as PqEntity},
};

pub struct Worker {
    pub ctx: AppContext,
}

const MARKET_BUYER_NAME: &str = "Mercado Regional ES (Cooabriel / CCCV)";
const MARKET_URL: &str = "https://www.noticiasagricolas.com.br/cotacoes/cafe";
const CONILON_TITLE: &str = "Café Conilon - Disponível (Espírito Santo)";
const ARABICA_TITLE: &str = "Café Arábica-Mercado Físico (Tipo 6 Bebida Dura Bica Corrida)";

#[derive(Deserialize, Debug, Serialize)]
pub struct WorkerArgs {}

/// Estrutura para retorno da coleta de cotação
#[derive(Debug, Clone)]
pub struct FetchedQuote {
    pub coffee_type: String,
    pub price_per_bag: f32,
    pub date: NaiveDate,
    pub source: String,
}

impl Worker {
    /// Obtém ou cadastra o comprador de referência de mercado (ex: Mercado Físico / CEPEA)
    pub async fn get_or_create_market_buyer(ctx: &AppContext) -> Result<i64> {
        if let Some(buyer) = BuyerEntity::find()
            .filter(buyers::Column::UserId.is_null())
            .filter(buyers::Column::Name.eq(MARKET_BUYER_NAME))
            .one(&ctx.db)
            .await?
        {
            return Ok(buyer.id);
        }

        let new_buyer = buyers::ActiveModel {
            user_id: Set(None),
            name: Set(MARKET_BUYER_NAME.to_string()),
            buyer_type: Set("Mercado Físico ES".to_string()),
            contact: Set(Some("Cachoeiro de Itapemirim e Região ES".to_string())),
            municipality: Set(Some("Cachoeiro de Itapemirim / ES".to_string())),
            ..Default::default()
        };
        let saved = new_buyer.insert(&ctx.db).await?;
        Ok(saved.id)
    }

    /// Lê as duas séries da mesma edição, sempre com a data publicada pela fonte.
    pub async fn fetch_market_quotes_for_date(
        requested_date: Option<NaiveDate>,
    ) -> std::result::Result<Vec<FetchedQuote>, String> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        let url = requested_date
            .map(|date| format!("{MARKET_URL}/{date}"))
            .unwrap_or_else(|| MARKET_URL.to_string());
        let res = client
            .get(url)
            .header(
                "User-Agent",
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36",
            )
            .send()
            .await
            .map_err(|e| format!("Falha na conexão: {e}"))?;

        if !res.status().is_success() {
            return Err(format!("Status HTTP inválido: {}", res.status()));
        }

        let html = res
            .text()
            .await
            .map_err(|e| format!("Falha ao ler corpo: {e}"))?;

        Ok(Self::parse_market_quotes(&html)
            .into_iter()
            .filter(|q| {
                q.date <= Local::now().date_naive()
                    && requested_date.map_or(true, |date| q.date == date)
            })
            .collect())
    }

    fn parse_market_quotes(html: &str) -> Vec<FetchedQuote> {
        let mut quotes = Vec::new();
        for (title, row, coffee_type, source) in [
            (
                CONILON_TITLE,
                "Tipo 7/8 (com até 13% de umidade e até 5% de broca)",
                "Conilon Tipo 7/8 (Espírito Santo)",
                "CCCV / Cooabriel via Notícias Agrícolas",
            ),
            (
                ARABICA_TITLE,
                "Guaxupé/MG (Cooxupé)",
                "Arábica Tipo 6 (Guaxupé/MG)",
                "Cooxupé via Notícias Agrícolas",
            ),
        ] {
            let Some(start) = html.find(title) else { continue };
            let section = &html[start..];
            let Some(table_start) = section.find("<table") else { continue };
            let Some(table_end) = section[table_start..].find("</table>") else { continue };
            let table = &section[table_start..table_start + table_end];
            let row_pattern = format!(
                r"(?is)<tr[^>]*>\s*<td[^>]*>\s*{}\s*</td>\s*<td[^>]*>\s*([0-9]{{1,3}}(?:\.[0-9]{{3}})*,[0-9]{{2}})\s*</td>",
                regex::escape(row)
            );
            let Ok(price_pattern) = regex::Regex::new(&row_pattern) else { continue };
            let Some(price_text) = price_pattern
                .captures(table)
                .and_then(|caps| caps.get(1).map(|value| value.as_str()))
            else { continue };
            let Ok(price) = price_text.replace('.', "").replace(',', ".").parse::<f32>() else { continue };
            let date_pattern = regex::Regex::new(r"Atualizado em:\s*(\d{2}/\d{2}/\d{4})").expect("valid date regex");
            let Some(date_text) = date_pattern
                .captures(&section[..section.len().min(12_000)])
                .and_then(|caps| caps.get(1).map(|value| value.as_str()))
            else { continue };
            let Ok(date) = NaiveDate::parse_from_str(date_text, "%d/%m/%Y") else { continue };
            quotes.push(FetchedQuote {
                coffee_type: coffee_type.to_string(),
                price_per_bag: price,
                date,
                source: source.to_string(),
            });
        }
        quotes
    }

    /// 2ª Fonte (Fallback): Yahoo Finance (ICE Coffee C KC=F) + AwesomeAPI (USD/BRL)
    pub async fn fetch_ice_future_fallback() -> std::result::Result<FetchedQuote, String> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(8))
            .build()
            .map_err(|e| e.to_string())?;

        // 1. Cotação ICE KC=F em cents/lb
        let yf_res = client
            .get("https://query1.finance.yahoo.com/v8/finance/chart/KC=F")
            .header("User-Agent", "Mozilla/5.0")
            .send()
            .await
            .map_err(|e| format!("Erro Yahoo Finance: {e}"))?;

        let yf_json: serde_json::Value = yf_res
            .json()
            .await
            .map_err(|e| format!("Erro parse JSON Yahoo Finance: {e}"))?;

        let price_cents = yf_json["chart"]["result"][0]["meta"]["regularMarketPrice"]
            .as_f64()
            .ok_or_else(|| "regularMarketPrice não encontrado".to_string())?;

        // 2. Cotação USD/BRL
        let usd_res = client
            .get("https://economia.awesomeapi.com.br/json/last/USD-BRL")
            .send()
            .await
            .map_err(|e| format!("Erro AwesomeAPI: {e}"))?;

        let usd_json: serde_json::Value = usd_res
            .json()
            .await
            .map_err(|e| format!("Erro parse JSON USD-BRL: {e}"))?;

        let usd_rate_str = usd_json["USDBRL"]["bid"]
            .as_str()
            .ok_or_else(|| "bid USD-BRL não encontrado".to_string())?;

        let usd_rate = usd_rate_str
            .parse::<f64>()
            .map_err(|e| format!("Erro parse taxa USD: {e}"))?;

        // Cálculo: 1 saca de 60kg = 132.277 libras-peso (lbs)
        // KC=F é cotado em cents de dólar por libra.
        let price_per_bag = ((price_cents / 100.0) * 132.277357 * usd_rate) as f32;
        let today = Local::now().date_naive();

        Ok(FetchedQuote {
            coffee_type: "Arábica (ICE Nova York KC=F)".to_string(),
            price_per_bag: (price_per_bag * 100.0).round() / 100.0,
            date: today,
            source: "ICE Futures / Yahoo Finance (KC=F)".to_string(),
        })
    }

    /// Salva a cotação coletada no banco de dados se for nova para o dia
    pub async fn save_quote(ctx: &AppContext, quote: FetchedQuote) -> Result<bool> {
        let buyer_id = Self::get_or_create_market_buyer(ctx).await?;

        // Verifica se já existe cotação para o mesmo dia e tipo
        let existing = PqEntity::find()
            .filter(price_quotes::Column::Date.eq(quote.date))
            .filter(price_quotes::Column::CoffeeType.eq(&quote.coffee_type))
            .filter(price_quotes::Column::BuyerId.eq(buyer_id))
            .one(&ctx.db)
            .await?;

        if let Some(item) = existing {
            // Se o valor mudou hoje, atualiza
            if (item.price_per_bag - quote.price_per_bag).abs() > 0.01 {
                let mut active = item.into_active_model();
                active.price_per_bag = Set(quote.price_per_bag);
                active.source = Set(quote.source);
                active.update(&ctx.db).await?;
                tracing::info!("Cotação atualizada no banco de dados.");
                return Ok(true);
            }
            tracing::info!("Cotação de hoje já registrada e atualizada.");
            return Ok(false);
        }

        let new_quote = price_quotes::ActiveModel {
            coffee_type: Set(quote.coffee_type),
            price_per_bag: Set(quote.price_per_bag),
            date: Set(quote.date),
            source: Set(quote.source),
            buyer_id: Set(buyer_id),
            ..Default::default()
        };
        new_quote.insert(&ctx.db).await?;
        tracing::info!("Nova cotação registrada com sucesso no banco de dados.");
        Ok(true)
    }

    /// Atualiza as duas cotações físicas da edição publicada mais recente.
    pub async fn execute_fetch_and_store(ctx: &AppContext) -> Result<FetchedQuote> {
        let quotes = Self::fetch_market_quotes_for_date(None)
            .await
            .map_err(|error| Error::string(&error))?;
        for quote in &quotes {
            Self::save_quote(ctx, quote.clone()).await?;
        }
        quotes.into_iter().next().ok_or_else(|| Error::string("Nenhuma cotação física publicada"))
    }

    /// Reconstitui até um ano de pregões reais; chamada pela tarefa de manutenção.
    pub async fn backfill_history(ctx: &AppContext, days: i64) -> Result<(usize, usize)> {
        let today = Local::now().date_naive();
        let mut scanned = 0;
        let mut saved = 0;
        for offset in (0..=days).rev() {
            let date = today - chrono::Duration::days(offset);
            if matches!(date.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun) {
                continue;
            }
            scanned += 1;
            match Self::fetch_market_quotes_for_date(Some(date)).await {
                Ok(quotes) => {
                    for quote in quotes {
                        if Self::save_quote(ctx, quote).await? {
                            saved += 1;
                        }
                    }
                }
                Err(error) => tracing::warn!(%date, %error, "Falha ao consultar pregão histórico"),
            }
        }
        Ok((scanned, saved))
    }
}

#[cfg(test)]
mod tests {
    use super::Worker;
    use chrono::NaiveDate;

    #[test]
    fn parses_published_date_and_fixed_market_rows() {
        let html = r#"
            Café Arábica-Mercado Físico (Tipo 6 Bebida Dura Bica Corrida)
            <table><tbody><tr><td>Guaxupé/MG (Cooxupé)</td><td>1.638,00</td></tr>
            <tr><td>Poços de Caldas/MG (CaféPoços)</td><td>1.530,00</td></tr></tbody></table>
            Atualizado em: 25/09/2026
            Café Conilon - Disponível (Espírito Santo)
            <table><tbody><tr><td>Tipo 7/8 (com até 13% de umidade e até 5% de broca)</td><td>908,00</td></tr></tbody></table>
            Atualizado em: 25/09/2026
        "#;
        let quotes = Worker::parse_market_quotes(html);
        assert_eq!(quotes.len(), 2);
        assert_eq!(quotes[0].price_per_bag, 908.0);
        assert_eq!(quotes[1].price_per_bag, 1638.0);
        assert_eq!(quotes[0].date.to_string(), "2026-09-25");
        assert!(quotes[1].coffee_type.contains("Guaxupé/MG"));
    }

    #[test]
    fn skips_unquoted_row_instead_of_switching_municipality() {
        let html = r#"Café Arábica-Mercado Físico (Tipo 6 Bebida Dura Bica Corrida)
            <table><tr><td>Guaxupé/MG (Cooxupé)</td><td>s/ cotação</td></tr>
            <tr><td>Poços de Caldas/MG (CaféPoços)</td><td>1.590,00</td></tr></table>
            Atualizado em: 30/09/2026"#;
        assert!(Worker::parse_market_quotes(html).is_empty());
    }

    #[tokio::test]
    #[ignore = "consulta a fonte externa sob demanda"]
    async fn historical_source_contract() {
        let date = NaiveDate::from_ymd_opt(2026, 9, 25).unwrap();
        let quotes = Worker::fetch_market_quotes_for_date(Some(date)).await.unwrap();
        assert_eq!(quotes.len(), 2);
        assert_eq!(quotes[0].date, date);
        assert_eq!(quotes[0].price_per_bag, 908.0);
        assert_eq!(quotes[1].price_per_bag, 1638.0);
    }
}

#[async_trait]
impl BackgroundWorker<WorkerArgs> for Worker {
    fn build(ctx: &AppContext) -> Self {
        Self { ctx: ctx.clone() }
    }

    fn class_name() -> String {
        "FetchQuotes".to_string()
    }

    fn tags() -> Vec<String> {
        Vec::new()
    }

    async fn perform(&self, _args: WorkerArgs) -> Result<()> {
        tracing::info!("Iniciando execução do BackgroundWorker FetchQuotes...");
        let _ = Self::execute_fetch_and_store(&self.ctx).await?;
        Ok(())
    }
}
