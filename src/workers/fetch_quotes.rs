use chrono::{Local, NaiveDate};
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

const MARKET_BUYER_NAME: &str = "Mercado físico ES (CCCV)";
const CCCV_URL: &str = "https://www.cccv.org.br/cotacao/";
const CCCV_BULLETIN_URL: &str = "https://www.cccv.org.br/boletim-informativo/";
const SINDICAFE_URL: &str = "https://sindicafe.com.br/";
pub const ARABICA_ES_TYPE: &str = "Arábica Bebida Dura (Espírito Santo)";
pub const CONILON_ES_TYPE: &str = "Conilon Tipo 7/8 (Espírito Santo)";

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
    /// Obtém ou cadastra a referência do mercado físico do ES.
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

    /// Série diária do mercado físico capixaba, publicada pelo CCCV para o mês corrente.
    pub async fn fetch_cccv_quotes() -> std::result::Result<Vec<FetchedQuote>, String> {
        let html = Self::fetch_html(CCCV_URL).await?;
        let quotes = Self::parse_cccv_quotes(&html);
        if quotes.is_empty() {
            return Err("CCCV sem cotação publicada no mês corrente".to_string());
        }
        Ok(quotes)
    }

    /// Publicação independente das mesmas cotações do CCCV, com data explícita.
    pub async fn fetch_sindicafe_quotes() -> std::result::Result<Vec<FetchedQuote>, String> {
        let html = Self::fetch_html(SINDICAFE_URL).await?;
        let quotes = Self::parse_sindicafe_quotes(&html);
        if quotes.is_empty() {
            return Err("Sindicafé sem cotação CCCV válida".to_string());
        }
        Ok(quotes)
    }

    async fn fetch_html(url: &str) -> std::result::Result<String, String> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        Self::fetch_html_with_client(&client, url).await
    }

    async fn fetch_html_with_client(
        client: &reqwest::Client,
        url: &str,
    ) -> std::result::Result<String, String> {
        let response = client
            .get(url)
            .header("User-Agent", "Mozilla/5.0 (compatible; SafraCafe/1.0)")
            .send()
            .await
            .map_err(|e| format!("Falha ao consultar {url}: {e}"))?;
        if !response.status().is_success() {
            return Err(format!("{url} respondeu HTTP {}", response.status()));
        }
        response
            .text()
            .await
            .map_err(|e| format!("Falha ao ler {url}: {e}"))
    }

    fn parse_price(value: &str) -> Option<f32> {
        let price = value
            .trim()
            .replace('.', "")
            .replace(',', ".")
            .parse::<f32>()
            .ok()?;
        (price.is_finite() && price > 0.0).then_some(price)
    }

    fn es_quotes(
        date: NaiveDate,
        arabica: Option<f32>,
        conilon: Option<f32>,
        source: &str,
    ) -> Vec<FetchedQuote> {
        let mut quotes = Vec::new();
        for (coffee_type, price) in [(ARABICA_ES_TYPE, arabica), (CONILON_ES_TYPE, conilon)] {
            if let Some(price_per_bag) = price {
                quotes.push(FetchedQuote {
                    coffee_type: coffee_type.to_string(),
                    price_per_bag,
                    date,
                    source: source.to_string(),
                });
            }
        }
        quotes
    }

    fn parse_cccv_quotes(html: &str) -> Vec<FetchedQuote> {
        let header = regex::Regex::new(
            r"(?i)Cotação do café referente ao mês de\s+([[:alpha:]]+) de (\d{4})",
        )
        .expect("valid CCCV header regex");
        let Some(caps) = header.captures(html) else {
            return Vec::new();
        };
        let month = match caps[1].to_lowercase().as_str() {
            "janeiro" => 1,
            "fevereiro" => 2,
            "março" => 3,
            "abril" => 4,
            "maio" => 5,
            "junho" => 6,
            "julho" => 7,
            "agosto" => 8,
            "setembro" => 9,
            "outubro" => 10,
            "novembro" => 11,
            "dezembro" => 12,
            _ => return Vec::new(),
        };
        let Ok(year) = caps[2].parse::<i32>() else {
            return Vec::new();
        };
        let row = regex::Regex::new(
            r#"(?is)<tr[^>]*>\s*<td[^>]*>\s*(\d{1,2})\s*</td>\s*<td[^>]*>\s*([\d.,]+|-)\s*</td>\s*<td[^>]*>\s*(?:[\d.,]+|-)\s*</td>\s*<td[^>]*>\s*([\d.,]+|-)\s*</td>"#
        ).expect("valid CCCV row regex");
        let today = Local::now().date_naive();
        let mut quotes = Vec::new();
        for capture in row.captures_iter(html) {
            let Ok(day) = capture[1].parse::<u32>() else {
                continue;
            };
            let Some(date) = NaiveDate::from_ymd_opt(year, month, day) else {
                continue;
            };
            if date > today {
                continue;
            }
            quotes.extend(Self::es_quotes(
                date,
                Self::parse_price(&capture[2]),
                Self::parse_price(&capture[3]),
                "CCCV — mercado físico do ES",
            ));
        }
        quotes
    }

    fn parse_sindicafe_quotes(html: &str) -> Vec<FetchedQuote> {
        let date_pattern = regex::Regex::new(r"Data da Cotação:\s*(\d{2}/\d{2}/\d{4})")
            .expect("valid Sindicafé date regex");
        let Some(date) = date_pattern
            .captures(html)
            .and_then(|caps| NaiveDate::parse_from_str(&caps[1], "%d/%m/%Y").ok())
        else {
            return Vec::new();
        };
        if date > Local::now().date_naive()
            || !html.contains("Centro do Comércio de Café de Vitória")
        {
            return Vec::new();
        }
        let table_pattern = regex::Regex::new(r#"(?is)<table\s+class="cotacao"[^>]*>.*?</table>"#)
            .expect("valid Sindicafé table regex");
        let value_pattern =
            regex::Regex::new(r"R\$:\s*([\d.,]+)").expect("valid Sindicafé price regex");
        let mut arabica = None;
        let mut conilon = None;
        for table in table_pattern.find_iter(html).take(2) {
            let text = table.as_str();
            let price = value_pattern
                .captures(text)
                .and_then(|caps| Self::parse_price(&caps[1]));
            if text.contains("Arábica") && text.contains("Bebida") {
                arabica = price;
            }
            if text.contains("Conilon") && text.contains("Bica corrida") {
                conilon = price;
            }
        }
        Self::es_quotes(date, arabica, conilon, "CCCV via Sindicafé")
    }

    /// Uma edição do boletim do CCCV, inclusive quando a safra indicada não foi cotada.
    fn parse_cccv_bulletin(html: &str) -> Option<(NaiveDate, Vec<FetchedQuote>)> {
        let date_pattern =
            regex::Regex::new(r"Cotação do café referente ao dia\s*(\d{2}/\d{2}/\d{4})")
                .expect("valid CCCV bulletin date regex");
        let date = date_pattern
            .captures(html)
            .and_then(|caps| NaiveDate::parse_from_str(&caps[1], "%d/%m/%Y").ok())?;
        if date > Local::now().date_naive() {
            return None;
        }
        let arabica_pattern = regex::Regex::new(
            r#"(?is)Bebida "dura".*?</p></li>\s*<li[^>]*><p[^>]*>\s*R\$\s*([\d.,]+)\s*</p>"#,
        )
        .expect("valid CCCV bulletin arabica regex");
        let conilon_pattern = regex::Regex::new(
            r"(?is)Bica corrida, tipo 7/8.*?</p></li>\s*<li[^>]*><p[^>]*>\s*R\$\s*([\d.,]+)\s*</p>",
        )
        .expect("valid CCCV bulletin conilon regex");
        let arabica = arabica_pattern
            .captures(html)
            .and_then(|caps| Self::parse_price(&caps[1]));
        let conilon = conilon_pattern
            .captures(html)
            .and_then(|caps| Self::parse_price(&caps[1]));
        Some((
            date,
            Self::es_quotes(date, arabica, conilon, "CCCV — boletim diário"),
        ))
    }

    /// Percorre edições datadas até o início do período, sem preencher dias sem cotação.
    pub async fn fetch_cccv_bulletin_history(
        days: i64,
    ) -> std::result::Result<Vec<FetchedQuote>, String> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        let cutoff = Local::now().date_naive() - chrono::Duration::days(days);
        let mut quotes = Vec::new();
        for page in 0..400 {
            let url = format!("{CCCV_BULLETIN_URL}?p={page}");
            let html = Self::fetch_html_with_client(&client, &url).await?;
            let (date, daily) = Self::parse_cccv_bulletin(&html)
                .ok_or_else(|| format!("Boletim CCCV sem data válida: {url}"))?;
            if date < cutoff {
                return Ok(quotes);
            }
            quotes.extend(daily);
        }
        Err("Boletim CCCV excedeu 400 edições sem alcançar o início do período".to_string())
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
            if (item.price_per_bag - quote.price_per_bag).abs() > 0.01
                || item.source != quote.source
            {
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

    /// Consulta a publicação do CCCV e sua republicação, sempre do mesmo mercado.
    pub async fn execute_fetch_and_store(ctx: &AppContext) -> Result<FetchedQuote> {
        let mut by_market_day = std::collections::BTreeMap::new();
        for result in [
            Self::fetch_cccv_quotes().await,
            Self::fetch_sindicafe_quotes().await,
        ] {
            match result {
                Ok(quotes) => {
                    for quote in quotes {
                        by_market_day
                            .entry((quote.date, quote.coffee_type.clone()))
                            .or_insert(quote);
                    }
                }
                Err(error) => tracing::warn!(%error, "Fonte de cotação indisponível"),
            }
        }
        let latest = by_market_day
            .values()
            .filter(|q| q.coffee_type == ARABICA_ES_TYPE)
            .max_by_key(|q| q.date)
            .cloned()
            .or_else(|| by_market_day.values().max_by_key(|q| q.date).cloned())
            .ok_or_else(|| Error::string("Nenhuma cotação física publicada"))?;
        for quote in by_market_day.into_values() {
            Self::save_quote(ctx, quote).await?;
        }
        Ok(latest)
    }

    /// Reprocessa as cotações diárias ainda disponíveis nas publicações do CCCV.
    pub async fn backfill_history(ctx: &AppContext, days: i64) -> Result<(usize, usize)> {
        let mut saved = 0;
        let cutoff = Local::now().date_naive() - chrono::Duration::days(days);
        let mut dates = std::collections::BTreeSet::new();
        let mut by_market_day = std::collections::BTreeMap::new();
        for quote in Self::fetch_cccv_bulletin_history(days)
            .await
            .map_err(|error| Error::string(&error))?
        {
            dates.insert(quote.date);
            by_market_day.insert((quote.date, quote.coffee_type.clone()), quote);
        }
        for result in [
            Self::fetch_cccv_quotes().await,
            Self::fetch_sindicafe_quotes().await,
        ] {
            match result {
                Ok(quotes) => {
                    for quote in quotes.into_iter().filter(|q| q.date >= cutoff) {
                        dates.insert(quote.date);
                        by_market_day
                            .entry((quote.date, quote.coffee_type.clone()))
                            .or_insert(quote);
                    }
                }
                Err(error) => tracing::warn!(%error, "Fonte de cotação indisponível"),
            }
        }
        for quote in by_market_day.into_values() {
            if Self::save_quote(ctx, quote).await? {
                saved += 1;
            }
        }
        Ok((dates.len(), saved))
    }
}

#[cfg(test)]
mod tests {
    use super::Worker;

    #[test]
    fn parses_cccv_daily_rows_without_inventing_unpublished_days() {
        let html = r#"Cotação do café referente ao mês de Outubro de 2026
            <tr class='impar linha'><td class='vlinha'>1</td>
            <td class='vlinha'>1.465,00</td><td class='vlinha'>1.138,00</td>
            <td class='vlinha'>931,00</td></tr>
            <tr class='par linha'><td class='vlinha'>2</td>
            <td class='vlinha'>-</td><td class='vlinha'>-</td><td class='vlinha'>-</td></tr>"#;
        let quotes = Worker::parse_cccv_quotes(html);
        assert_eq!(quotes.len(), 2);
        assert_eq!(quotes[0].coffee_type, super::ARABICA_ES_TYPE);
        assert_eq!(quotes[0].price_per_bag, 1465.0);
        assert_eq!(quotes[1].price_per_bag, 931.0);
        assert_eq!(quotes[0].date.to_string(), "2026-10-01");
    }

    #[test]
    fn parses_sindicafe_same_market_only_with_published_date() {
        let html = r#"<table class="cotacao"><tr><th>Arábica</th></tr>
            <tr><td>Bebida dura</td><td>R$: 1.465,00</td></tr></table>
            <table class="cotacao"><tr><th>Conilon</th></tr>
            <tr><td>Bica corrida</td><td>R$: 931,00</td></tr></table>
            Data da Cotação: 01/10/2026 – Fonte: Centro do Comércio de Café de Vitória"#;
        let quotes = Worker::parse_sindicafe_quotes(html);
        assert_eq!(quotes.len(), 2);
        assert_eq!(quotes[0].coffee_type, super::ARABICA_ES_TYPE);
        assert_eq!(quotes[0].price_per_bag, 1465.0);
        assert_eq!(quotes[1].price_per_bag, 931.0);
    }

    #[test]
    fn parses_bulletin_prices_and_skips_unquoted_values() {
        let quoted = r#"Cotação do café referente ao dia 30/09/2026
            <li><p>Bebida "dura", bica corrida</p></li>
            <li><p style="text-align: center;">R$ 1.494,00</p></li>
            <li><p>Bica corrida, tipo 7/8, com até 13% de umidade</p></li>
            <li><p style="text-align: center;">R$ 940,00</p></li>"#;
        let (date, quotes) = Worker::parse_cccv_bulletin(quoted).unwrap();
        assert_eq!(date.to_string(), "2026-09-30");
        assert_eq!(quotes.len(), 2);
        assert_eq!(quotes[0].price_per_bag, 1494.0);
        assert_eq!(quotes[1].price_per_bag, 940.0);

        let unquoted = r#"Cotação do café referente ao dia 08/12/2025
            <li><p>Bebida "dura", bica corrida</p></li><li><p>*</p></li>
            <li><p>Bica corrida, tipo 7/8</p></li><li><p>*</p></li>"#;
        let (_, quotes) = Worker::parse_cccv_bulletin(unquoted).unwrap();
        assert!(quotes.is_empty());
    }

    #[tokio::test]
    #[ignore = "consulta as fontes externas sob demanda"]
    async fn es_sources_publish_expected_close() {
        let cccv = Worker::fetch_cccv_quotes().await.unwrap();
        assert!(cccv.iter().any(|q| q.date.to_string() == "2026-10-01"
            && q.coffee_type == super::ARABICA_ES_TYPE
            && q.price_per_bag == 1465.0));
        let sindicafe = Worker::fetch_sindicafe_quotes().await.unwrap();
        assert!(
            sindicafe
                .iter()
                .any(|q| q.date.to_string() == "2026-10-01"
                    && q.coffee_type == super::ARABICA_ES_TYPE)
        );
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
