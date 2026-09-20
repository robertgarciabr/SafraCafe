use chrono::{Duration, Utc};
use loco_rs::prelude::*;
use sea_orm::entity::prelude::*;
use uuid::Uuid;

pub use super::_entities::refresh_tokens::{ActiveModel, Column, Entity, Model};
pub type RefreshTokens = Entity;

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
    /// Gera o hash SHA-256 de um token bruto
    pub fn hash_token(raw_token: &str) -> String {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(raw_token.as_bytes());
        format!("{:x}", hasher.finalize())
    }

    /// Cria um novo refresh token no banco de dados com validade de 7 dias
    pub async fn create_for_user(
        db: &DatabaseConnection,
        user_id: i64,
    ) -> ModelResult<(Self, String)> {
        let raw_token = format!("rt_{}_{}", Uuid::new_v4(), Uuid::new_v4());
        let token_hash = Self::hash_token(&raw_token);
        let expires_at = (Utc::now() + Duration::days(7)).into();

        let active_model = ActiveModel {
            token_hash: ActiveValue::Set(token_hash),
            expires_at: ActiveValue::Set(expires_at),
            user_id: ActiveValue::Set(user_id),
            revoked_at: ActiveValue::Set(None),
            ..Default::default()
        };

        let model = active_model.insert(db).await?;
        Ok((model, raw_token))
    }

    /// Valida e consome um refresh token existente, rotacionando para um novo token (Refresh Token Rotation)
    /// Se um token já revogado for reutilizado, revoga todos os tokens do usuário (detecção de roubo/reuso).
    pub async fn rotate(
        db: &DatabaseConnection,
        raw_token: &str,
    ) -> ModelResult<(Self, String, i64)> {
        let token_hash = Self::hash_token(raw_token);
        let existing = Entity::find()
            .filter(Column::TokenHash.eq(&token_hash))
            .one(db)
            .await?;

        let Some(existing) = existing else {
            return Err(ModelError::EntityNotFound);
        };

        // Detecção de reuso: se já foi revogado, revoga TODOS os tokens do usuário imediatamente
        if existing.revoked_at.is_some() {
            tracing::warn!(
                user_id = existing.user_id,
                "Tentativa de reuso de Refresh Token detectada! Revogando todos os tokens do usuário."
            );
            Self::revoke_all_for_user(db, existing.user_id).await?;
            return Err(ModelError::msg("Refresh token reused"));
        }

        // Verifica expiração
        let now: chrono::DateTime<chrono::FixedOffset> = Utc::now().into();
        if existing.expires_at <= now {
            return Err(ModelError::msg("Refresh token expired"));
        }

        let user_id = existing.user_id;

        // Revoga o token atual
        let mut active: ActiveModel = existing.into();
        active.revoked_at = ActiveValue::Set(Some(now));
        active.update(db).await?;

        // Emite um novo token na rotação
        let (new_model, new_raw) = Self::create_for_user(db, user_id).await?;
        Ok((new_model, new_raw, user_id))
    }

    /// Revoga todos os tokens do usuário (logout server-side)
    pub async fn revoke_all_for_user(
        db: &DatabaseConnection,
        user_id: i64,
    ) -> ModelResult<u64> {
        let now: chrono::DateTime<chrono::FixedOffset> = Utc::now().into();
        let res = Entity::update_many()
            .col_expr(Column::RevokedAt, Expr::value(Some(now)))
            .filter(Column::UserId.eq(user_id))
            .filter(Column::RevokedAt.is_null())
            .exec(db)
            .await?;
        Ok(res.rows_affected)
    }
}
