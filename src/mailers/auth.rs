// auth mailer
#![allow(non_upper_case_globals)]

use loco_rs::prelude::*;
use serde_json::json;

use crate::models::users;

static welcome: Dir<'_> = include_dir!("src/mailers/auth/welcome");
static forgot: Dir<'_> = include_dir!("src/mailers/auth/forgot");
static new_registration: Dir<'_> = include_dir!("src/mailers/auth/new_registration");

/// E-mail que recebe o aviso de novos cadastros aguardando aprovação
pub const REGISTRATION_NOTICE_EMAIL: &str = "aproval@ronaldohomeserver.com";

/// Remetente autorizado no Stalwart (a conta autenticada via SMTP). O padrão
/// do Loco (`system@example.com`) e rejeitado pelo servidor com 501 5.5.4.
const FROM_SENDER: &str = "SafraCafé <admin@ronaldohomeserver.com>";

#[allow(clippy::module_name_repetitions)]
pub struct AuthMailer {}
impl Mailer for AuthMailer {}
impl AuthMailer {
    /// Sending welcome email the the given user
    ///
    /// # Errors
    ///
    /// When email sending is failed
    pub async fn send_welcome(ctx: &AppContext, user: &users::Model) -> Result<()> {
        Self::mail_template(
            ctx,
            &welcome,
            mailer::Args {
                from: Some(FROM_SENDER.to_string()),
                to: user.email.clone(),
                locals: json!({
                  "name": user.name,
                  "verifyToken": user.email_verification_token,
                  "host": ctx.config.server.full_url()
                }),
                ..Default::default()
            },
        )
        .await?;

        Ok(())
    }

    /// Sending forgot password email
    ///
    /// # Errors
    ///
    /// When email sending is failed
    pub async fn forgot_password(ctx: &AppContext, user: &users::Model) -> Result<()> {
        Self::mail_template(
            ctx,
            &forgot,
            mailer::Args {
                from: Some(FROM_SENDER.to_string()),
                to: user.email.clone(),
                locals: json!({
                  "name": user.name,
                  "resetToken": user.reset_token,
                  "host": ctx.config.server.full_url()
                }),
                ..Default::default()
            },
        )
        .await?;

        Ok(())
    }

    /// Avisa o administrador que um novo produtor se cadastrou e aguarda aprovação
    ///
    /// # Errors
    ///
    /// When email sending is failed
    pub async fn send_new_registration_notice(ctx: &AppContext, _user: &users::Model) -> Result<()> {
        Self::mail_template(
            ctx,
            &new_registration,
            mailer::Args {
                from: Some(FROM_SENDER.to_string()),
                to: REGISTRATION_NOTICE_EMAIL.to_string(),
                // Minimização (LGPD): o aviso só diz que há um pedido, sem nome nem e-mail.
                locals: json!({
                  "host": ctx.config.server.full_url()
                }),
                ..Default::default()
            },
        )
        .await?;

        Ok(())
    }
}
