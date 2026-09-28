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

const MARKET_BUYER_NAME: &str = "Mercado Regional ES (Cooabriel / CCCV)";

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

    /// 1ª Fonte: Notícias Agrícolas / Mercado Físico Espírito Santo (Conilon Tipo 7/8 Cooabriel / CCCV)
    pub async fn fetch_physical_market() -> std::result::Result<FetchedQuote, String> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(8))
            .build()
            .map_err(|e| e.to_string())?;

        let res = client
            .get("https://www.noticiasagricolas.com.br/cotacoes/cafe")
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

        // 1. Tenta buscar Conilon Disponível Espírito Santo (Cooabriel / CCCV)
        if let Some(pos) = html.find("Café Conilon - Disponível (Espírito Santo)") {
            let slice = &html[pos..html.len().min(pos + 3000)];
            if let Some(tbody_pos) = slice.find("<tbody") {
                let tbody = &slice[tbody_pos..];
                let regex_price =
                    regex::Regex::new(r"<td>\s*([0-9]{1,3}(?:\.[0-9]{3})*,[0-9]{2})\s*</td>")
                        .map_err(|e| e.to_string())?;
                if let Some(caps) = regex_price.captures(tbody) {
                    if let Some(val_str) = caps.get(1) {
                        let clean_val = val_str.as_str().replace('.', "").replace(',', ".");
                        if let Ok(price) = clean_val.parse::<f32>() {
                            let today = Local::now().date_naive();
                            return Ok(FetchedQuote {
                                coffee_type: "Conilon Tipo 7/8 (Espírito Santo)".to_string(),
                                price_per_bag: price,
                                date: today,
                                source: "Espírito Santo (CCCV / Cooabriel)".to_string(),
                            });
                        }
                    }
                }
            }
        }

        // 2. Fallback regional: Cafe Conilon Tipo 7/8 Vitoria-ES (Safras & Mercado)
        if let Some(pos) = html.find("Cafe Conilon Tipo 7/8 Vitoria-Es") {
            let slice = &html[pos..html.len().min(pos + 800)];
            let regex_price =
                regex::Regex::new(r"<span>\s*([0-9]{1,3}(?:\.[0-9]{3})*,[0-9]{2})\s*</span>")
                    .map_err(|e| e.to_string())?;
            if let Some(caps) = regex_price.captures(slice) {
                if let Some(val_str) = caps.get(1) {
                    let clean_val = val_str.as_str().replace('.', "").replace(',', ".");
                    if let Ok(price) = clean_val.parse::<f32>() {
                        let today = Local::now().date_naive();
                        return Ok(FetchedQuote {
                            coffee_type: "Conilon Tipo 7/8 (Espírito Santo)".to_string(),
                            price_per_bag: price,
                            date: today,
                            source: "Mercado Físico ES (Safras & Mercado)".to_string(),
                        });
                    }
                }
            }
        }

        Err("Cotação do Espírito Santo não localizada na página".to_string())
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

    /// Busca cotação física de Café Arábica (Regional / Caparaó / Tipo 6)
    pub async fn fetch_arabica_market() -> std::result::Result<FetchedQuote, String> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(8))
            .build()
            .map_err(|e| e.to_string())?;

        let res = client
            .get("https://www.noticiasagricolas.com.br/cotacoes/cafe")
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

        if let Some(pos) =
            html.find("Café Arábica-Mercado Físico (Tipo 6 Bebida Dura Bica Corrida)")
        {
            let slice = &html[pos..html.len().min(pos + 4000)];
            if let Some(tbody_pos) = slice.find("<tbody") {
                let tbody = &slice[tbody_pos..];
                let regex_price =
                    regex::Regex::new(r"<td>\s*([0-9]{1,3}(?:\.[0-9]{3})*,[0-9]{2})\s*</td>")
                        .map_err(|e| e.to_string())?;
                if let Some(caps) = regex_price.captures(tbody) {
                    if let Some(val_str) = caps.get(1) {
                        let clean_val = val_str.as_str().replace('.', "").replace(',', ".");
                        if let Ok(price) = clean_val.parse::<f32>() {
                            let today = Local::now().date_naive();
                            return Ok(FetchedQuote {
                                coffee_type: "Arábica Tipo 6 (Caparaó / Regional)".to_string(),
                                price_per_bag: price,
                                date: today,
                                source: "Mercado Regional / Notícias Agrícolas".to_string(),
                            });
                        }
                    }
                }
            }
        }

        Err("Cotação de Arábica não localizada".to_string())
    }

    /// Executa o pipeline de busca para ambas as cotações: Conilon ES e Arábica Regional
    pub async fn execute_fetch_and_store(ctx: &AppContext) -> Result<FetchedQuote> {
        // 1. Busca Conilon ES
        let conilon_res = match Self::fetch_physical_market().await {
            Ok(quote) => {
                Self::save_quote(ctx, quote.clone()).await?;
                Some(quote)
            }
            Err(e) => {
                tracing::warn!("Falha ao obter Conilon ES: {e}");
                None
            }
        };

        // 2. Busca Arábica Regional (ou fallback ICE se falhar)
        let arabica_res = match Self::fetch_arabica_market().await {
            Ok(quote) => {
                Self::save_quote(ctx, quote.clone()).await?;
                Some(quote)
            }
            Err(e) => {
                tracing::warn!(
                    target: "market_telemetry",
                    error = %e,
                    "Falha ao obter cotação física de Arábica. Acionando fallback ICE NY (KC=F)..."
                );
                match Self::fetch_ice_future_fallback().await {
                    Ok(fb) => {
                        tracing::warn!(
                            target: "market_telemetry",
                            source = %fb.source,
                            price = fb.price_per_bag,
                            "Fallback ICE acionado e cotação calculada com sucesso."
                        );
                        Self::save_quote(ctx, fb.clone()).await?;
                        Some(fb)
                    }
                    Err(err_fb) => {
                        tracing::error!(
                            target: "market_telemetry",
                            fallback_error = %err_fb,
                            "Falha crítica no fallback ICE."
                        );
                        None
                    }
                }
            }
        };

        if let Some(q) = conilon_res {
            Ok(q)
        } else if let Some(q) = arabica_res {
            Ok(q)
        } else {
            Err(Error::string("Não foi possível obter cotações no momento"))
        }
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
