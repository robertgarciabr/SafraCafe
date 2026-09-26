use axum::{
    extract::{Form, Path, State},
    response::{IntoResponse, Redirect, Response},
};
use loco_rs::prelude::*;
use sea_orm::{ActiveModelTrait, ActiveValue, EntityTrait};
use serde::{Deserialize, Serialize};
use crate::models::{
    _entities::users,
    users::STATUS_REJECTED,
};

use super::{
    get_authenticated_admin, ConfirmParams,
};

#[derive(Serialize)]
pub struct AdminUserView {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub role: String,
    pub approval_status: String,
    pub subscription_plan: String,
    pub subscription_status: String,
    pub failed_login_attempts: i64,
    pub is_locked: bool,
    pub created_at: String,
    pub farms_summary: String,
    pub total_area_ha: f32,
}

/// POST /coffee/users/{id}/approve
pub async fn approve_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let user = users::Entity::find_by_id(id).one(&ctx.db).await?;
    if let Some(user) = user {
        let active = user.into_active_model();
        active.approve(&ctx.db, admin.id).await?;
        tracing::info!(
            user_id = id,
            approver = admin.id,
            "Produtor aprovado com sucesso"
        );
    }

    Ok(Redirect::to("/coffee/dashboard").into_response())
}

/// POST /coffee/users/{id}/reject
pub async fn reject_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    // Cadastro pendente recusado = conta apagada (LGPD: sem dado guardado de quem não entrou).
    // Quem já foi aprovado não é apagado por aqui: segue o caminho antigo (marca como recusado).
    if users::Model::delete_if_pending(&ctx.db, id).await? {
        tracing::info!(
            user_id = id,
            approver = admin.id,
            "Cadastro pendente recusado e apagado pelo admin"
        );
    } else if let Some(user) = users::Entity::find_by_id(id).one(&ctx.db).await? {
        let active = user.into_active_model();
        active.reject(&ctx.db, admin.id).await?;
        tracing::info!(
            user_id = id,
            approver = admin.id,
            "Produtor rejeitado pelo admin"
        );
    }

    Ok(Redirect::to("/coffee/dashboard").into_response())
}

/// POST /coffee/users/{id}/suspend
pub async fn suspend_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let user = users::Entity::find_by_id(id).one(&ctx.db).await?;
    if let Some(user) = user {
        let mut active = user.into_active_model();
        active.approval_status = ActiveValue::set(STATUS_REJECTED.to_string());
        active.update(&ctx.db).await?;
        tracing::warn!(
            user_id = id,
            operator = admin.id,
            "Acesso do produtor suspenso"
        );
    }

    Ok(Redirect::to("/coffee/dashboard").into_response())
}

/// POST /coffee/users/{id}/unlock
pub async fn unlock_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let user = users::Entity::find_by_id(id).one(&ctx.db).await?;
    if let Some(user) = user {
        let mut active = user.into_active_model();
        active.failed_login_attempts = ActiveValue::set(0);
        active.locked_until = ActiveValue::set(None);
        active.update(&ctx.db).await?;
        tracing::info!(
            user_id = id,
            operator = admin.id,
            "Conta do produtor desbloqueada manualmente"
        );
    }

    Ok(Redirect::to("/coffee/dashboard").into_response())
}

/// POST /coffee/users/{id}/delete
/// Exclui de vez o usuário (aprovado, suspenso ou recusado) e todos os dados dele, com a anotação anônima
/// de conta apagada (uma restauração de backup não a traz de volta). A conta mestre nunca é excluída.
pub async fn delete_user(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
    Form(params): Form<ConfirmParams>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if params.confirmation.trim() != "EXCLUIR" {
        return Ok(Redirect::to("/coffee/dashboard").into_response());
    }
    if let Some(user) = users::Entity::find_by_id(id).one(&ctx.db).await? {
        if user.is_master() {
            tracing::warn!(user_id = id, operator = admin.id, "Tentativa de excluir a conta mestre pelo painel: recusada");
        } else {
            let pid = user.pid;
            user.delete_with_data(&ctx.db).await?;
            crate::models::deleted_accounts::record_now(&pid);
            tracing::warn!(user_id = id, operator = admin.id, "Usuário excluído pelo admin, com todos os dados");
        }
    }
    Ok(Redirect::to("/coffee/dashboard").into_response())
}

/// POST /coffee/users/{id}/plan
#[derive(Deserialize)]
pub struct PlanUpdateParams {
    pub plan: String,
}

pub async fn update_user_plan(
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
    Form(params): Form<PlanUpdateParams>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let user = users::Entity::find_by_id(id).one(&ctx.db).await?;
    if let Some(user) = user {
        let mut active = user.into_active_model();
        active.subscription_plan = ActiveValue::set(params.plan.clone());
        active.update(&ctx.db).await?;
        tracing::info!(
            user_id = id,
            operator = admin.id,
            plan = params.plan,
            "Plano de assinatura do produtor atualizado"
        );
    }

    Ok(Redirect::to("/coffee/dashboard").into_response())
}
