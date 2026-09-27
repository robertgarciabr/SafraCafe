//! Configuração de backup automático do SaaS, 100% editável pelo painel admin (`/coffee/backups`):
//! ativo, modo (full/incremental/diferencial), horário fixo OU intervalo em horas, retenção em dias.
//! Linha única (`id=1`); nunca fixo no código (padrão único de backup do projeto, ver AGENTS.md).

pub use super::_entities::backup_settings::{ActiveModel, Entity, Model};
use chrono::{DateTime, NaiveTime, Utc};
use sea_orm::entity::prelude::*;
use sea_orm::{ActiveValue, TransactionTrait};
pub type BackupSettings = Entity;

pub const MODO_FULL: &str = "full";
pub const MODO_INCREMENTAL: &str = "incremental";
pub const MODO_DIFERENCIAL: &str = "diferencial";
const ID_UNICO: i64 = 1;

#[async_trait::async_trait]
impl ActiveModelBehavior for ActiveModel {
    async fn before_save<C>(self, _db: &C, insert: bool) -> std::result::Result<Self, DbErr>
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

impl Model {
    /// Lê a config única (`id=1`); cria com os padrões (desativado, full, 03:00, 14 dias) se ainda não existir.
    pub async fn current(db: &DatabaseConnection) -> Result<Self, DbErr> {
        if let Some(m) = Entity::find_by_id(ID_UNICO).one(db).await? {
            return Ok(m);
        }
        let txn = db.begin().await?;
        // Corrida rara (dois pedidos ao mesmo tempo sem config ainda): quem perder cai no "já existe" e relê.
        let novo = ActiveModel {
            id: ActiveValue::Set(ID_UNICO),
            ativo: ActiveValue::Set(Some(false)),
            modo: ActiveValue::Set(Some(MODO_FULL.to_string())),
            horario: ActiveValue::Set(Some("03:00".to_string())),
            intervalo_horas: ActiveValue::Set(None),
            retencao_dias: ActiveValue::Set(Some(14)),
            last_run_at: ActiveValue::Set(None),
            ..Default::default()
        };
        let resultado = novo.insert(&txn).await;
        txn.commit().await?;
        match resultado {
            Ok(m) => Ok(m),
            Err(_) => Entity::find_by_id(ID_UNICO)
                .one(db)
                .await?
                .ok_or_else(|| DbErr::Custom("backup_settings: falha ao criar config padrão".into())),
        }
    }

    /// Salva a config vinda do formulário do painel (substitui os campos, mantém `last_run_at`).
    pub async fn save_config(
        db: &DatabaseConnection,
        ativo: bool,
        modo: &str,
        horario: Option<String>,
        intervalo_horas: Option<i64>,
        retencao_dias: i64,
    ) -> Result<Self, DbErr> {
        let atual = Self::current(db).await?;
        let mut am: ActiveModel = atual.into();
        am.ativo = ActiveValue::Set(Some(ativo));
        am.modo = ActiveValue::Set(Some(modo.to_string()));
        am.horario = ActiveValue::Set(horario);
        am.intervalo_horas = ActiveValue::Set(intervalo_horas);
        am.retencao_dias = ActiveValue::Set(Some(retencao_dias));
        am.update(db).await
    }

    /// Marca `last_run_at = agora` (chamado após criar o backup, manual ou automático).
    pub async fn mark_run(db: &DatabaseConnection) -> Result<(), DbErr> {
        let atual = Self::current(db).await?;
        let mut am: ActiveModel = atual.into();
        am.last_run_at = ActiveValue::Set(Some(Utc::now().into()));
        am.update(db).await?;
        Ok(())
    }

    /// Modo atual, sempre um dos 3 válidos (nunca lê lixo do banco).
    #[must_use]
    pub fn modo_valido(&self) -> &str {
        match self.modo.as_deref() {
            Some(MODO_INCREMENTAL) => MODO_INCREMENTAL,
            Some(MODO_DIFERENCIAL) => MODO_DIFERENCIAL,
            _ => MODO_FULL,
        }
    }

    /// Se está na hora de rodar o backup automático agora, dada a config e `last_run_at`.
    #[must_use]
    pub fn devido_agora(&self, agora: DateTime<Utc>) -> bool {
        if self.ativo != Some(true) {
            return false;
        }
        if let Some(horas) = self.intervalo_horas {
            if horas <= 0 {
                return false;
            }
            return self.last_run_at.is_none_or(|u| {
                agora.signed_duration_since(u.with_timezone(&Utc)).num_minutes() >= horas * 60
            });
        }
        if let Some(hhmm) = &self.horario {
            let Ok(alvo) = NaiveTime::parse_from_str(hhmm.trim(), "%H:%M") else {
                return false;
            };
            let ja_passou_hoje = agora.time() >= alvo;
            if !ja_passou_hoje {
                return false;
            }
            return self
                .last_run_at
                .is_none_or(|u| u.with_timezone(&Utc).date_naive() < agora.date_naive());
        }
        false
    }
}

impl ActiveModel {}
impl Entity {}
