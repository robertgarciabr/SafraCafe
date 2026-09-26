use serde::{Deserialize, Serialize};

use crate::models::_entities::users;

#[derive(Debug, Deserialize, Serialize)]
pub struct LoginResponse {
    pub token: String,
    pub pid: String,
    pub name: String,
    pub is_verified: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_in: Option<u64>,
}

impl LoginResponse {
    #[must_use]
    pub fn new(user: &users::Model, token: &str) -> Self {
        Self {
            token: token.to_owned(),
            pid: user.pid.to_string(),
            name: user.name.clone(),
            is_verified: user.email_verified_at.is_some(),
            refresh_token: None,
            expires_in: None,
        }
    }

    #[must_use]
    pub fn with_refresh(
        user: &users::Model,
        token: &str,
        refresh_token: &str,
        expires_in: u64,
    ) -> Self {
        Self {
            token: token.to_owned(),
            pid: user.pid.to_string(),
            name: user.name.clone(),
            is_verified: user.email_verified_at.is_some(),
            refresh_token: Some(refresh_token.to_owned()),
            expires_in: Some(expires_in),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct RefreshResponse {
    pub token: String,
    pub refresh_token: String,
    pub expires_in: u64,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CurrentResponse {
    pub pid: String,
    pub name: String,
    pub email: String,
}

impl CurrentResponse {
    #[must_use]
    pub fn new(user: &users::Model) -> Self {
        Self {
            pid: user.pid.to_string(),
            name: user.name.clone(),
            email: user.email.clone(),
        }
    }
}

/// Resposta do login (HTTP 428) quando o produtor ainda precisa aceitar a Política de Privacidade e os Termos de Uso.
/// O `consent_token` NÃO é um token de acesso: só serve para aceitar ou recusar.
#[derive(Debug, Deserialize, Serialize)]
pub struct TermsRequiredResponse {
    pub terms_required: bool,
    pub consent_token: String,
    pub legal_version: String,
}
