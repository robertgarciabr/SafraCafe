#![allow(clippy::unused_async)]
use crate::models::users::Session;
use axum::http::StatusCode;
use loco_rs::prelude::*;
use sea_orm::{ColumnTrait, QueryFilter, QueryOrder};

use crate::{
    dtos::{
        buyers::{BuyerDto, CreateBuyer, UpdateBuyer},
        common::{ApiError, Page},
    },
    models::_entities::{
        buyers::{ActiveModel, Column, Entity},
        users,
    },
};

async fn get_user_id(ctx: &AppContext, auth: &Session) -> Result<i64> {
    let user = users::Model::find_by_pid(&ctx.db, &auth.claims.pid).await?;
    Ok(user.id)
}

/// Build a 404 response shaped as the [`ApiError`] envelope.
fn not_found(message: &str) -> Response {
    let error = ApiError {
        code: "not_found".to_string(),
        message: message.to_string(),
        details: None,
    };
    (StatusCode::NOT_FOUND, Json(error)).into_response()
}

#[debug_handler]
async fn list(
    auth: Session,
    State(ctx): State<AppContext>,
    Query(pagination): Query<query::PaginationQuery>,
) -> Result<Json<Page<BuyerDto>>> {
    let user_id = get_user_id(&ctx, &auth).await?;

    let res = query::paginate(
        &ctx.db,
        Entity::find()
            .filter(Column::UserId.eq(user_id))
            .order_by_asc(Column::Id),
        None,
        &pagination,
    )
    .await?;

    Ok(Json(Page::from_query(res)))
}

#[debug_handler]
async fn get_one(
    auth: Session,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let Some(model) = Entity::find_by_id(id).one(&ctx.db).await? else {
        return Ok(not_found("buyer not found"));
    };
    if model.user_id != Some(user_id) {
        return Ok(not_found("buyer not found"));
    }
    Ok(Json(BuyerDto::from(model)).into_response())
}

#[debug_handler]
async fn create(
    auth: Session,
    State(ctx): State<AppContext>,
    Json(params): Json<CreateBuyer>,
) -> Result<Response> {
    if params.name.trim().is_empty() {
        return Err(Error::BadRequest(
            "O nome do comprador não pode ser vazio".to_string(),
        ));
    }

    if params.buyer_type.trim().is_empty() {
        return Err(Error::BadRequest(
            "O tipo de comprador é obrigatório".to_string(),
        ));
    }

    let user_id = get_user_id(&ctx, &auth).await?;

    let item = ActiveModel {
        user_id: Set(Some(user_id)),
        name: Set(params.name),
        buyer_type: Set(params.buyer_type),
        contact: Set(params.contact),
        municipality: Set(params.municipality),
        ..Default::default()
    };
    let item = item.insert(&ctx.db).await?;

    Ok((StatusCode::CREATED, Json(BuyerDto::from(item))).into_response())
}

#[debug_handler]
async fn update(
    auth: Session,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
    Json(params): Json<UpdateBuyer>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let Some(model) = Entity::find_by_id(id).one(&ctx.db).await? else {
        return Ok(not_found("buyer not found"));
    };
    if model.user_id != Some(user_id) {
        return Ok(not_found("buyer not found"));
    }

    let mut item = model.into_active_model();
    item.name = Set(params.name);
    item.buyer_type = Set(params.buyer_type);
    item.contact = Set(params.contact);
    item.municipality = Set(params.municipality);
    let item = item.update(&ctx.db).await?;

    Ok(Json(BuyerDto::from(item)).into_response())
}

#[debug_handler]
async fn remove(
    auth: Session,
    State(ctx): State<AppContext>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let user_id = get_user_id(&ctx, &auth).await?;
    let Some(model) = Entity::find_by_id(id).one(&ctx.db).await? else {
        return Ok(not_found("buyer not found"));
    };
    if model.user_id != Some(user_id) {
        return Ok(not_found("buyer not found"));
    }

    model.into_active_model().delete(&ctx.db).await?;

    Ok(StatusCode::NO_CONTENT.into_response())
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix("/api/buyers")
        .add("/", get(list))
        .add("/", post(create))
        .add("/{id}", get(get_one))
        .add("/{id}", put(update))
        .add("/{id}", delete(remove))
}
