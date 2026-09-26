use loco_rs::prelude::*;
use sea_orm::{QueryOrder, QuerySelect, Set};

pub use super::_entities::admin_audit_log::{ActiveModel, Column, Entity, Model};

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

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

impl Model {
    /// Registra uma ação do painel: quem (id do admin), o quê, sobre qual alvo (um id, nunca dado pessoal) e um
    /// detalhe curto. Nunca derruba a ação: se a gravação falhar, só registra o erro no log.
    pub async fn record(
        db: &DatabaseConnection,
        admin_id: i64,
        action: &str,
        target: Option<String>,
        detail: Option<String>,
    ) {
        let now: sea_orm::prelude::DateTimeWithTimeZone = chrono::Utc::now().into();
        let row = ActiveModel {
            created_at: Set(now),
            updated_at: Set(now),
            admin_id: Set(admin_id),
            action: Set(clip(action, 60)),
            target: Set(target.map(|t| clip(&t, 120))),
            detail: Set(detail.map(|d| clip(&d, 300))),
            ..Default::default()
        };
        if let Err(e) = row.insert(db).await {
            tracing::error!(error = ?e, action, "falha ao gravar a trilha de auditoria");
        }
    }

    /// As `n` ações mais recentes, da mais nova para a mais antiga.
    pub async fn latest(db: &DatabaseConnection, n: u64) -> Result<Vec<Model>, DbErr> {
        Entity::find().order_by_desc(Column::Id).limit(n).all(db).await
    }
}
