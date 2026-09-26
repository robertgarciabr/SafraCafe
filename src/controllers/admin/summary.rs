use axum::{
    extract::State,
    response::{IntoResponse, Redirect, Response},
};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::Serialize;
use crate::models::admin_access_attempts::{self as attempts};
use crate::models::{
    _entities::{farms, harvests, price_quotes, sales, users},
    users::{ROLE_MASTER, STATUS_APPROVED, STATUS_PENDING, STATUS_REJECTED},
};

use super::get_authenticated_admin;

use super::security::honeypot_context;
use super::security::{SecurityIncidentView};
use super::accounts::AdminUserView;

#[derive(Serialize)]
pub struct MacroMetrics {
    pub total_farms_area: f32,
    pub total_bags_harvested: i64,
    pub total_bags_sold: i64,
    pub total_revenue_brl: f32,
    pub average_sale_price: f32,
    pub conilon_quote: f32,
    pub arabica_quote: f32,
}

/// GET /coffee/dashboard
pub async fn dashboard_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };

    let all_users = users::Entity::find()
        .order_by_desc(users::Column::CreatedAt)
        .all(&ctx.db)
        .await?;

    let honeypot_rows = attempts::Model::all_newest_first(&ctx.db).await?;
    let honeypot = honeypot_context(&honeypot_rows);

    let all_farms = farms::Entity::find().all(&ctx.db).await?;
    let all_harvests = harvests::Entity::find().all(&ctx.db).await?;
    let all_sales = sales::Entity::find().all(&ctx.db).await?;

    // Agregações Macroeconômicas do SaaS
    let total_farms_area: f32 = all_farms.iter().map(|f| f.total_area).sum();
    let total_bags_harvested: i64 = all_harvests.iter().filter_map(|h| h.bags_harvested).sum();
    let total_bags_sold: i64 = all_sales.iter().map(|s| s.bags_sold).sum();
    let total_revenue_brl: f32 = all_sales.iter().map(|s| s.bags_sold as f32 * s.price).sum();
    let average_sale_price: f32 = if total_bags_sold > 0 {
        total_revenue_brl / (total_bags_sold as f32)
    } else {
        0.0
    };

    // Cotações Mais Recentes
    let conilon_quote = price_quotes::Entity::find()
        .filter(price_quotes::Column::CoffeeType.eq("Conilon"))
        .order_by_desc(price_quotes::Column::Date)
        .one(&ctx.db)
        .await?
        .map(|q| q.price_per_bag)
        .unwrap_or(0.0);

    let arabica_quote = price_quotes::Entity::find()
        .filter(price_quotes::Column::CoffeeType.eq("Arabica"))
        .order_by_desc(price_quotes::Column::Date)
        .one(&ctx.db)
        .await?
        .map(|q| q.price_per_bag)
        .unwrap_or(0.0);

    let metrics = MacroMetrics {
        total_farms_area,
        total_bags_harvested,
        total_bags_sold,
        total_revenue_brl,
        average_sale_price,
        conilon_quote,
        arabica_quote,
    };

    let mut pending_users = Vec::new();
    let mut approved_users = Vec::new();
    let mut security_incidents = Vec::new();

    let now = chrono::Utc::now();

    for u in all_users {
        let is_admin_user = u.role == ROLE_MASTER;
        let is_locked = u.locked_until.map(|lu| lu > now).unwrap_or(false);

        // Fazendas vinculadas a este produtor
        let user_farms: Vec<_> = all_farms.iter().filter(|f| f.user_id == u.id).collect();
        let user_area: f32 = user_farms.iter().map(|f| f.total_area).sum();
        let farms_summary = if user_farms.is_empty() {
            "Sem fazenda vinculada".to_string()
        } else {
            user_farms
                .iter()
                .map(|f| format!("{} ({})", f.name, f.municipality))
                .collect::<Vec<_>>()
                .join(", ")
        };

        let uv = AdminUserView {
            id: u.id,
            name: u.name.clone(),
            email: u.email.clone(),
            role: if is_admin_user {
                "Administrador Mestre".into()
            } else {
                "Produtor Rural".into()
            },
            approval_status: if u.approval_status == STATUS_APPROVED {
                "Aprovado".into()
            } else if u.approval_status == STATUS_REJECTED {
                "Rejeitado".into()
            } else {
                "Pendente".into()
            },
            subscription_plan: match u.subscription_plan.as_str() {
                "safra_pro" => "Safra Pro".into(),
                "safra_enterprise" => "Cooperativa / Enterprise".into(),
                _ => "Plano Gratuito (Trial)".into(),
            },
            subscription_status: match u.subscription_status.as_str() {
                "active" => "Ativa".into(),
                "past_due" => "Atrasada".into(),
                "canceled" => "Cancelada".into(),
                _ => "Ativa".into(),
            },
            failed_login_attempts: u.failed_login_attempts,
            is_locked,
            created_at: u.created_at.format("%d/%m/%Y %H:%M").to_string(),
            farms_summary,
            total_area_ha: user_area,
        };

        if u.failed_login_attempts > 0 || is_locked {
            security_incidents.push(SecurityIncidentView {
                id: u.id,
                name: u.name,
                email: u.email,
                failed_attempts: u.failed_login_attempts,
                is_locked,
                locked_until: u
                    .locked_until
                    .map(|lu| lu.format("%d/%m/%Y %H:%M").to_string())
                    .unwrap_or_else(|| "-".into()),
            });
        }

        if u.approval_status == STATUS_PENDING {
            pending_users.push(uv);
        } else {
            approved_users.push(uv);
        }
    }

    format::render().view(
        &v,
        "admin/dashboard.html",
        serde_json::json!({
            "admin_name": admin.name,
            "admin_email": admin.email,
            "pending_users": pending_users,
            "approved_users": approved_users,
            "security_incidents": security_incidents,
            "pending_count": pending_users.len(),
            "approved_count": approved_users.len(),
            "metrics": metrics,
            "honeypot": honeypot,
        }),
    )
}
