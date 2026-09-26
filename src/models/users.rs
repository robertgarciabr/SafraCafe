use async_trait::async_trait;
use chrono::{offset::Local, Duration};
use loco_rs::{auth::jwt, hash, prelude::*};
use serde::{Deserialize, Serialize};
use serde_json::Map;
use uuid::Uuid;

pub use super::_entities::users::{self, ActiveModel, Entity, Model};

pub const RESET_TOKEN_EXPIRATION_MIN: i64 = 30;

// Roles e Status ofuscados para proteção contra data-leak e invasão
pub const ROLE_MASTER: &str = "r_9f83a1b";
pub const ROLE_PRODUCER: &str = "r_4c7e2d9";
pub const STATUS_PENDING: &str = "s_7a3d1e5";
pub const STATUS_APPROVED: &str = "s_2b91c7a";
pub const STATUS_REJECTED: &str = "s_8d4f0c3";

#[derive(Debug, Deserialize, Serialize)]
pub struct LoginParams {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct RegisterParams {
    pub email: String,
    pub password: String,
    pub name: String,
}

#[derive(Debug, Validate, Deserialize)]
pub struct Validator {
    #[validate(length(min = 2, message = "Name must be at least 2 characters long."))]
    pub name: String,
    #[validate(email(message = "invalid email"))]
    pub email: String,
}

impl Validatable for ActiveModel {
    fn validator(&self) -> Box<dyn Validate> {
        Box::new(Validator {
            name: self.name.as_ref().to_owned(),
            email: self.email.as_ref().to_owned(),
        })
    }
}

#[async_trait::async_trait]
impl ActiveModelBehavior for super::_entities::users::ActiveModel {
    async fn before_save<C>(self, _db: &C, insert: bool) -> Result<Self, DbErr>
    where
        C: ConnectionTrait,
    {
        self.validate()?;
        if insert {
            let mut this = self;
            this.pid = ActiveValue::Set(Uuid::new_v4());
            this.api_key = ActiveValue::Set(format!("lo-{}", Uuid::new_v4()));
            Ok(this)
        } else {
            Ok(self)
        }
    }
}

#[async_trait]
impl Authenticable for Model {
    async fn find_by_api_key(db: &DatabaseConnection, api_key: &str) -> ModelResult<Self> {
        Self::find_by_api_key(db, api_key).await
    }

    async fn find_by_claims_key(db: &DatabaseConnection, claims_key: &str) -> ModelResult<Self> {
        Self::find_by_pid(db, claims_key).await
    }
}

impl Model {
    /// finds a user by the provided email
    ///
    /// # Errors
    ///
    /// When could not find user by the given token or DB query error
    pub async fn find_by_email(db: &DatabaseConnection, email: &str) -> ModelResult<Self> {
        let user = users::Entity::find()
            .filter(
                model::query::condition()
                    .eq(users::Column::Email, email)
                    .build(),
            )
            .one(db)
            .await?;
        user.ok_or_else(|| ModelError::EntityNotFound)
    }

    /// finds a user by the provided verification token
    ///
    /// # Errors
    ///
    /// When could not find user by the given token or DB query error
    pub async fn find_by_verification_token(
        db: &DatabaseConnection,
        token: &str,
    ) -> ModelResult<Self> {
        let user = users::Entity::find()
            .filter(
                model::query::condition()
                    .eq(users::Column::EmailVerificationToken, token)
                    .build(),
            )
            .one(db)
            .await?;
        user.ok_or_else(|| ModelError::EntityNotFound)
    }

    /// finds a user by the provided reset token
    ///
    /// # Errors
    ///
    /// When could not find user by the given token or DB query error
    pub async fn find_by_reset_token(db: &DatabaseConnection, token: &str) -> ModelResult<Self> {
        let user = users::Entity::find()
            .filter(
                model::query::condition()
                    .eq(users::Column::ResetToken, token)
                    .build(),
            )
            .one(db)
            .await?;

        let user = user.ok_or_else(|| ModelError::EntityNotFound)?;
        if let Some(sent_at) = user.reset_sent_at {
            if sent_at + Duration::minutes(RESET_TOKEN_EXPIRATION_MIN) >= Local::now() {
                Ok(user)
            } else {
                tracing::debug!(
                    user_pid = user.pid.to_string(),
                    "reset token expired for the user."
                );
                Err(ModelError::msg("reset token expired"))
            }
        } else {
            tracing::error!(
                user_pid = user.pid.to_string(),
                "reset token sent time does not exist"
            );
            Err(ModelError::msg("reset token sent time not exists"))
        }
    }

    /// finds a user by the provided pid
    ///
    /// # Errors
    ///
    /// When could not find user  or DB query error
    pub async fn find_by_pid(db: &DatabaseConnection, pid: &str) -> ModelResult<Self> {
        let parse_uuid = Uuid::parse_str(pid).map_err(|e| ModelError::Any(e.into()))?;
        let user = users::Entity::find()
            .filter(
                model::query::condition()
                    .eq(users::Column::Pid, parse_uuid)
                    .build(),
            )
            .one(db)
            .await?;
        user.ok_or_else(|| ModelError::EntityNotFound)
    }

    /// finds a user by the provided api key
    ///
    /// # Errors
    ///
    /// When could not find user by the given token or DB query error
    pub async fn find_by_api_key(db: &DatabaseConnection, api_key: &str) -> ModelResult<Self> {
        let user = users::Entity::find()
            .filter(
                model::query::condition()
                    .eq(users::Column::ApiKey, api_key)
                    .build(),
            )
            .one(db)
            .await?;
        user.ok_or_else(|| ModelError::EntityNotFound)
    }

    /// Verifies whether the provided plain password matches the hashed password
    ///
    /// # Errors
    ///
    /// when could not verify password
    #[must_use]
    pub fn verify_password(&self, password: &str) -> bool {
        hash::verify_password(password, &self.password)
    }

    /// Asynchronously creates a user with a password and saves it to the
    /// database.
    ///
    /// # Errors
    ///
    /// When could not save the user into the DB
    pub async fn create_with_password(
        db: &DatabaseConnection,
        params: &RegisterParams,
    ) -> ModelResult<Self> {
        let txn = db.begin().await?;

        if users::Entity::find()
            .filter(
                model::query::condition()
                    .eq(users::Column::Email, &params.email)
                    .build(),
            )
            .one(&txn)
            .await?
            .is_some()
        {
            return Err(ModelError::EntityAlreadyExists {});
        }

        let password_hash =
            hash::hash_password(&params.password).map_err(|e| ModelError::Any(e.into()))?;
        let user = users::ActiveModel {
            email: ActiveValue::set(params.email.clone()),
            password: ActiveValue::set(password_hash),
            name: ActiveValue::set(params.name.clone()),
            ..Default::default()
        }
        .insert(&txn)
        .await?;

        txn.commit().await?;

        Ok(user)
    }

    /// Apaga a conta e TODOS os dados vinculados (fazendas, talhões, safras, custos, vendas,
    /// colhedores, compradores, segredos e sessões) numa transação: ou apaga tudo, ou nada.
    ///
    /// # Errors
    ///
    /// When any delete operation fails (nada é apagado)
    pub async fn delete_with_data(&self, db: &DatabaseConnection) -> ModelResult<()> {
        use super::_entities::{
            admin_totp_secrets, batch_traces, buyers, costs, farms, harvest_pickings, harvesters,
            harvests, plots, refresh_tokens, sales,
        };

        let user_id = self.id;
        let farm_ids = self.get_farm_ids(db).await?;
        let plot_ids = self.get_plot_ids(db).await?;
        let harvest_ids = self.get_harvest_ids(db).await?;

        let txn = db.begin().await?;
        batch_traces::Entity::delete_many()
            .filter(batch_traces::Column::HarvestId.is_in(harvest_ids.clone()))
            .exec(&txn)
            .await?;
        harvest_pickings::Entity::delete_many()
            .filter(harvest_pickings::Column::HarvestId.is_in(harvest_ids.clone()))
            .exec(&txn)
            .await?;
        harvesters::Entity::delete_many()
            .filter(harvesters::Column::UserId.eq(user_id))
            .exec(&txn)
            .await?;
        sales::Entity::delete_many()
            .filter(sales::Column::HarvestId.is_in(harvest_ids.clone()))
            .exec(&txn)
            .await?;
        buyers::Entity::delete_many()
            .filter(buyers::Column::UserId.eq(user_id))
            .exec(&txn)
            .await?;
        harvests::Entity::delete_many()
            .filter(harvests::Column::PlotId.is_in(plot_ids.clone()))
            .exec(&txn)
            .await?;
        costs::Entity::delete_many()
            .filter(costs::Column::FarmId.is_in(farm_ids.clone()))
            .exec(&txn)
            .await?;
        plots::Entity::delete_many()
            .filter(plots::Column::FarmId.is_in(farm_ids.clone()))
            .exec(&txn)
            .await?;
        farms::Entity::delete_many()
            .filter(farms::Column::UserId.eq(user_id))
            .exec(&txn)
            .await?;
        admin_totp_secrets::Entity::delete_many()
            .filter(admin_totp_secrets::Column::UserId.eq(user_id))
            .exec(&txn)
            .await?;
        refresh_tokens::Entity::delete_many()
            .filter(refresh_tokens::Column::UserId.eq(user_id))
            .exec(&txn)
            .await?;
        users::Entity::delete_many()
            .filter(users::Column::Id.eq(user_id))
            .exec(&txn)
            .await?;
        txn.commit().await?;
        Ok(())
    }

    /// Recusa um cadastro PENDENTE apagando a conta: quem não chegou a entrar não deixa dado
    /// guardado (LGPD, minimização). Só apaga se o status for pendente; devolve `false` se o
    /// usuário não existe ou já foi aprovado/suspenso (esses têm dados e nunca são apagados aqui).
    ///
    /// # Errors
    ///
    /// When the database delete fails
    pub async fn delete_if_pending(db: &DatabaseConnection, id: i64) -> ModelResult<bool> {
        let res = users::Entity::delete_many()
            .filter(users::Column::Id.eq(id))
            .filter(users::Column::ApprovalStatus.eq(STATUS_PENDING))
            .exec(db)
            .await?;
        Ok(res.rows_affected > 0)
    }

    /// Apaga os cadastros PENDENTES criados há mais de `days` dias e devolve quantos. Aprovados e
    /// suspensos nunca entram.
    ///
    /// # Errors
    ///
    /// When the database delete fails
    pub async fn purge_pending_older_than(db: &DatabaseConnection, days: i64) -> ModelResult<u64> {
        let limit: chrono::DateTime<chrono::FixedOffset> =
            (Local::now() - Duration::days(days)).into();
        let res = users::Entity::delete_many()
            .filter(users::Column::ApprovalStatus.eq(STATUS_PENDING))
            .filter(users::Column::CreatedAt.lt(limit))
            .exec(db)
            .await?;
        Ok(res.rows_affected)
    }

    /// Creates a JWT with token version claim
    ///
    /// # Errors
    ///
    /// when could not convert user claims to jwt token
    pub fn generate_jwt(&self, secret: &str, expiration: u64) -> ModelResult<String> {
        let mut claims = Map::new();
        claims.insert(
            "token_version".to_string(),
            serde_json::Value::from(self.token_version),
        );
        jwt::JWT::new(secret)
            .generate_token(expiration, self.pid.to_string(), claims)
            .map_err(ModelError::from)
    }

    /// Verifica se a conta está temporariamente bloqueada por força bruta
    #[must_use]
    pub fn is_locked(&self) -> bool {
        if let Some(locked_until) = self.locked_until {
            let now: chrono::DateTime<chrono::FixedOffset> = chrono::Local::now().into();
            locked_until > now
        } else {
            false
        }
    }

    /// Retorna todos os IDs das fazendas de propriedade do usuário autenticado
    pub async fn get_farm_ids(&self, db: &DatabaseConnection) -> ModelResult<Vec<i64>> {
        use crate::models::_entities::farms;
        use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
        let user_farms = farms::Entity::find()
            .filter(farms::Column::UserId.eq(self.id))
            .all(db)
            .await?;
        Ok(user_farms.into_iter().map(|f| f.id).collect())
    }

    /// Retorna todos os IDs dos talhões vinculados às fazendas do usuário
    pub async fn get_plot_ids(&self, db: &DatabaseConnection) -> ModelResult<Vec<i64>> {
        use crate::models::_entities::plots;
        use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
        let farm_ids = self.get_farm_ids(db).await?;
        let user_plots = plots::Entity::find()
            .filter(plots::Column::FarmId.is_in(farm_ids))
            .all(db)
            .await?;
        Ok(user_plots.into_iter().map(|p| p.id).collect())
    }

    /// Retorna todos os IDs das colheitas vinculadas aos talhões do usuário
    pub async fn get_harvest_ids(&self, db: &DatabaseConnection) -> ModelResult<Vec<i64>> {
        use crate::models::_entities::harvests;
        use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
        let plot_ids = self.get_plot_ids(db).await?;
        let user_harvests = harvests::Entity::find()
            .filter(harvests::Column::PlotId.is_in(plot_ids))
            .all(db)
            .await?;
        Ok(user_harvests.into_iter().map(|h| h.id).collect())
    }

    /// Calcula o Ponto de Equilíbrio (Break-Even) consolidado do produtor (R$/saca)
    pub async fn calculate_breakeven(&self, db: &DatabaseConnection) -> ModelResult<(f32, f32, i64)> {
        use crate::models::_entities::{costs, harvests};
        use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

        let farm_ids = self.get_farm_ids(db).await?;
        let plot_ids = self.get_plot_ids(db).await?;

        let user_costs = costs::Entity::find()
            .filter(costs::Column::FarmId.is_in(farm_ids))
            .all(db)
            .await?;
        let total_cost: f32 = user_costs.iter().map(|c| c.amount).sum();

        let user_harvests = harvests::Entity::find()
            .filter(harvests::Column::PlotId.is_in(plot_ids))
            .all(db)
            .await?;
        let total_bags: i64 = user_harvests
            .iter()
            .map(|h| h.bags_harvested.unwrap_or(0))
            .sum();

        let breakeven_per_bag = if total_bags > 0 {
            ((total_cost / total_bags as f32) * 100.0).round() / 100.0
        } else {
            0.0
        };

        Ok((breakeven_per_bag, total_cost, total_bags))
    }

    /// Verifica se o usuário possui papel de administrador mestre
    #[must_use]
    pub fn is_master(&self) -> bool {
        self.role == ROLE_MASTER
    }

    /// Verifica se o usuário está formalmente aprovado para acessar o sistema
    #[must_use]
    pub fn is_approved(&self) -> bool {
        self.approval_status == STATUS_APPROVED
    }

    /// Verifica se a solicitação do usuário ainda está pendente de análise
    #[must_use]
    pub fn is_pending(&self) -> bool {
        self.approval_status == STATUS_PENDING
    }
}

impl ActiveModel {
    /// Registra tentativa de login com falha e aplica bloqueio temporário após 5 tentativas consecutivas
    pub async fn record_failed_login(mut self, db: &DatabaseConnection) -> ModelResult<Model> {
        let attempts = self.failed_login_attempts.as_ref() + 1;
        self.failed_login_attempts = ActiveValue::Set(attempts);

        if attempts >= 5 {
            // Bloqueia a conta por 15 minutos
            let lock_until: chrono::DateTime<chrono::FixedOffset> =
                (chrono::Local::now() + Duration::minutes(15)).into();
            self.locked_until = ActiveValue::Set(Some(lock_until));
            tracing::warn!(
                attempts = attempts,
                "Conta bloqueada temporariamente por 15 minutos devido a múltiplas tentativas com falha."
            );
        }

        self.update(db).await.map_err(ModelError::from)
    }

    /// Registra login bem-sucedido, zerando contadores de falhas e atualizando atividade
    pub async fn record_successful_login(mut self, db: &DatabaseConnection) -> ModelResult<Model> {
        let now: chrono::DateTime<chrono::FixedOffset> = chrono::Local::now().into();
        self.failed_login_attempts = ActiveValue::Set(0);
        self.locked_until = ActiveValue::Set(None);
        self.last_activity_at = ActiveValue::Set(Some(now));
        self.update(db).await.map_err(ModelError::from)
    }

    /// Invalida todas as sessões ativas do usuário no backend (incrementa token_version)
    pub async fn invalidate_sessions(mut self, db: &DatabaseConnection) -> ModelResult<Model> {
        let next_version = self.token_version.as_ref() + 1;
        self.token_version = ActiveValue::Set(next_version);
        self.last_activity_at = ActiveValue::Set(None);
        self.update(db).await.map_err(ModelError::from)
    }

    /// Atualiza timestamp de última atividade do usuário
    pub async fn touch_activity(mut self, db: &DatabaseConnection) -> ModelResult<Model> {
        let now: chrono::DateTime<chrono::FixedOffset> = chrono::Local::now().into();
        self.last_activity_at = ActiveValue::Set(Some(now));
        self.update(db).await.map_err(ModelError::from)
    }

    /// Sets the email verification information for the user and
    /// updates it in the database.
    ///
    /// This method is used to record the timestamp when the email verification
    /// was sent and generate a unique verification token for the user.
    ///
    /// # Errors
    ///
    /// when has DB query error
    pub async fn set_email_verification_sent(
        mut self,
        db: &DatabaseConnection,
    ) -> ModelResult<Model> {
        self.email_verification_sent_at = ActiveValue::set(Some(Local::now().into()));
        self.email_verification_token = ActiveValue::Set(Some(Uuid::new_v4().to_string()));
        self.update(db).await.map_err(ModelError::from)
    }

    /// Sets the information for a reset password request,
    /// generates a unique reset password token, and updates it in the
    /// database.
    ///
    /// This method records the timestamp when the reset password token is sent
    /// and generates a unique token for the user.
    ///
    /// # Arguments
    ///
    /// # Errors
    ///
    /// when has DB query error
    pub async fn set_forgot_password_sent(mut self, db: &DatabaseConnection) -> ModelResult<Model> {
        self.reset_sent_at = ActiveValue::set(Some(Local::now().into()));
        self.reset_token = ActiveValue::Set(Some(Uuid::new_v4().to_string()));
        self.update(db).await.map_err(ModelError::from)
    }

    /// Records the verification time when a user verifies their
    /// email and updates it in the database.
    ///
    /// This method sets the timestamp when the user successfully verifies their
    /// email.
    ///
    /// # Errors
    ///
    /// when has DB query error
    pub async fn verified(mut self, db: &DatabaseConnection) -> ModelResult<Model> {
        self.email_verified_at = ActiveValue::set(Some(Local::now().into()));
        // Invalidate the verification token so it cannot be replayed after use.
        self.email_verification_token = ActiveValue::Set(None);
        self.update(db).await.map_err(ModelError::from)
    }

    /// Resets the current user password with a new password and
    /// updates it in the database.
    ///
    /// This method hashes the provided password and sets it as the new password
    /// for the user.
    ///
    /// # Errors
    ///
    /// when has DB query error or could not hashed the given password
    pub async fn reset_password(
        mut self,
        db: &DatabaseConnection,
        password: &str,
    ) -> ModelResult<Model> {
        self.password =
            ActiveValue::set(hash::hash_password(password).map_err(|e| ModelError::Any(e.into()))?);
        self.reset_token = ActiveValue::Set(None);
        self.reset_sent_at = ActiveValue::Set(None);
        self.update(db).await.map_err(ModelError::from)
    }

    /// Aprova formalmente a solicitação de acesso do produtor
    pub async fn approve(mut self, db: &DatabaseConnection, approver_id: i64) -> ModelResult<Model> {
        let now: chrono::DateTime<chrono::FixedOffset> = chrono::Local::now().into();
        self.approval_status = ActiveValue::Set(STATUS_APPROVED.to_string());
        self.approved_at = ActiveValue::Set(Some(now));
        self.approved_by_user_id = ActiveValue::Set(Some(approver_id));
        self.update(db).await.map_err(ModelError::from)
    }

    /// Rejeita a solicitação de acesso do produtor
    pub async fn reject(mut self, db: &DatabaseConnection, approver_id: i64) -> ModelResult<Model> {
        self.approval_status = ActiveValue::Set(STATUS_REJECTED.to_string());
        self.approved_by_user_id = ActiveValue::Set(Some(approver_id));
        self.update(db).await.map_err(ModelError::from)
    }
}
