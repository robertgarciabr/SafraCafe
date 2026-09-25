use loco_rs::prelude::*;
use sea_orm::{QueryOrder, Set};

pub use super::_entities::admin_access_attempts::{self, ActiveModel, Column, Entity, Model};

/// Teto de linhas do log: um scanner pode gerar milhares de acessos por minuto,
/// então só as mais recentes ficam (evita encher o disco da VM).
pub const MAX_ROWS: i64 = 5000;

#[async_trait::async_trait]
impl ActiveModelBehavior for ActiveModel {
    async fn before_save<C>(self, _db: &C, insert: bool) -> Result<Self, DbErr>
    where
        C: ConnectionTrait,
    {
        if !insert && self.updated_at.is_unchanged() {
            let mut this = self;
            this.updated_at = sea_orm::ActiveValue::Set(chrono::Utc::now().into());
            Ok(this)
        } else {
            Ok(self)
        }
    }
}

/// Dados de uma tentativa de acesso, como chegaram (antes de aparar o tamanho).
#[derive(Debug, Clone, Default)]
pub struct AttemptInput {
    pub ip: String,
    pub ip_source: String,
    pub forwarded_for: Option<String>,
    pub method: String,
    pub path: String,
    pub query: Option<String>,
    pub user_agent: Option<String>,
    pub referer: Option<String>,
    pub accept_language: Option<String>,
    pub country: Option<String>,
    pub cf_ray: Option<String>,
    pub host: Option<String>,
}

/// Apara por caracteres (não bytes), para nunca cortar um UTF-8 ao meio.
fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn clip_opt(s: Option<String>, max: usize) -> Option<String> {
    s.map(|v| clip(v.trim(), max)).filter(|v| !v.is_empty())
}

/// Ferramentas e bibliotecas típicas de varredura/automação.
const AUTOMATED_MARKERS: [&str; 26] = [
    "curl",
    "wget",
    "python",
    "go-http-client",
    "java/",
    "okhttp",
    "libwww",
    "scrapy",
    "sqlmap",
    "nikto",
    "nmap",
    "masscan",
    "zgrab",
    "gobuster",
    "dirbuster",
    "ffuf",
    "wfuzz",
    "nuclei",
    "httpclient",
    "axios",
    "node-fetch",
    "headless",
    "bot",
    "spider",
    "crawler",
    "scanner",
];

/// `true` quando o User-Agent é vazio ou parece ferramenta/robô (não navegador de pessoa).
pub fn looks_automated(user_agent: Option<&str>) -> bool {
    match user_agent.map(str::trim) {
        None | Some("") => true,
        Some(ua) => {
            let ua = ua.to_lowercase();
            AUTOMATED_MARKERS.iter().any(|m| ua.contains(m))
        }
    }
}

impl Model {
    /// Grava a tentativa (campos aparados) e mantém só as `MAX_ROWS` mais recentes.
    pub async fn record<C>(db: &C, input: AttemptInput) -> Result<Model, DbErr>
    where
        C: ConnectionTrait,
    {
        let row = ActiveModel {
            ip: Set(clip(&input.ip, 64)),
            ip_source: Set(clip(&input.ip_source, 32)),
            forwarded_for: Set(clip_opt(input.forwarded_for, 500)),
            method: Set(clip(&input.method, 16)),
            path: Set(clip(&input.path, 500)),
            query: Set(clip_opt(input.query, 500)),
            user_agent: Set(clip_opt(input.user_agent, 400)),
            referer: Set(clip_opt(input.referer, 400)),
            accept_language: Set(clip_opt(input.accept_language, 100)),
            country: Set(clip_opt(input.country, 8)),
            cf_ray: Set(clip_opt(input.cf_ray, 64)),
            host: Set(clip_opt(input.host, 200)),
            ..Default::default()
        }
        .insert(db)
        .await?;
        Self::prune(db, row.id, MAX_ROWS).await?;
        Ok(row)
    }

    /// Apaga as linhas mais antigas, mantendo `keep` linhas a partir do id `newest_id`.
    pub async fn prune<C>(db: &C, newest_id: i64, keep: i64) -> Result<u64, DbErr>
    where
        C: ConnectionTrait,
    {
        let res = Entity::delete_many()
            .filter(Column::Id.lte(newest_id - keep))
            .exec(db)
            .await?;
        Ok(res.rows_affected)
    }

    /// Todas as tentativas guardadas (no máximo `MAX_ROWS`), da mais nova para a mais antiga.
    pub async fn all_newest_first<C>(db: &C) -> Result<Vec<Model>, DbErr>
    where
        C: ConnectionTrait,
    {
        Entity::find().order_by_desc(Column::Id).all(db).await
    }
}
