//! LGPD (minimização): quem teve o cadastro recusado, ou ficou pendente por mais de 30 dias, não
//! fica guardado. Aprovados (e suspensos, que têm dados) nunca são apagados por estas rotinas.

use chrono::{Duration, Local};
use loco_rs::testing::prelude::*;
use safracafe::{
    app::App,
    models::users::{self, RegisterParams, STATUS_APPROVED, STATUS_PENDING, STATUS_REJECTED},
};
use sea_orm::{
    ActiveModelTrait, ActiveValue, ColumnTrait, EntityTrait, IntoActiveModel, PaginatorTrait,
    QueryFilter,
};
use serial_test::serial;

async fn new_user(db: &sea_orm::DatabaseConnection, email: &str) -> users::Model {
    users::Model::create_with_password(
        db,
        &RegisterParams {
            email: email.to_string(),
            password: "SenhaForte12345".to_string(),
            name: "Teste Pendente".to_string(),
        },
    )
    .await
    .unwrap()
}

async fn age(db: &sea_orm::DatabaseConnection, user: users::Model, days: i64) {
    let mut a = user.into_active_model();
    let old: chrono::DateTime<chrono::FixedOffset> = (Local::now() - Duration::days(days)).into();
    a.created_at = ActiveValue::set(old);
    a.update(db).await.unwrap();
}

#[tokio::test]
#[serial]
async fn rejecting_a_pending_user_deletes_the_account() {
    let boot = boot_test::<App>().await.unwrap();
    seed::<App>(&boot.app_context).await.unwrap();
    let db = &boot.app_context.db;

    let u = new_user(db, "pendente.recusado@exemplo.test").await;
    assert_eq!(u.approval_status, STATUS_PENDING);

    assert!(users::Model::delete_if_pending(db, u.id).await.unwrap());
    assert!(users::Entity::find_by_id(u.id)
        .one(db)
        .await
        .unwrap()
        .is_none());
    // o e-mail fica livre e o contador não muda para quem não existe
    assert!(!users::Model::delete_if_pending(db, u.id).await.unwrap());
    new_user(db, "pendente.recusado@exemplo.test").await;
}

#[tokio::test]
#[serial]
async fn deleting_pending_never_touches_approved_or_rejected_accounts() {
    let boot = boot_test::<App>().await.unwrap();
    seed::<App>(&boot.app_context).await.unwrap();
    let db = &boot.app_context.db;

    let approved = new_user(db, "aprovado@exemplo.test").await;
    let approved = approved.into_active_model().approve(db, 1).await.unwrap();
    assert_eq!(approved.approval_status, STATUS_APPROVED);

    let suspended = new_user(db, "suspenso@exemplo.test").await;
    let suspended = suspended.into_active_model().reject(db, 1).await.unwrap();
    assert_eq!(suspended.approval_status, STATUS_REJECTED);

    assert!(!users::Model::delete_if_pending(db, approved.id)
        .await
        .unwrap());
    assert!(!users::Model::delete_if_pending(db, suspended.id)
        .await
        .unwrap());
    assert!(users::Entity::find_by_id(approved.id)
        .one(db)
        .await
        .unwrap()
        .is_some());
    assert!(users::Entity::find_by_id(suspended.id)
        .one(db)
        .await
        .unwrap()
        .is_some());
}

#[tokio::test]
#[serial]
async fn purge_removes_only_pending_older_than_the_limit() {
    let boot = boot_test::<App>().await.unwrap();
    seed::<App>(&boot.app_context).await.unwrap();
    let db = &boot.app_context.db;

    let old_pending = new_user(db, "velho.pendente@exemplo.test").await;
    age(db, old_pending.clone(), 31).await;

    let recent_pending = new_user(db, "recente.pendente@exemplo.test").await;
    age(db, recent_pending.clone(), 29).await;

    let old_approved = new_user(db, "velho.aprovado@exemplo.test").await;
    let old_approved = old_approved
        .into_active_model()
        .approve(db, 1)
        .await
        .unwrap();
    age(db, old_approved.clone(), 400).await;

    let old_rejected = new_user(db, "velho.suspenso@exemplo.test").await;
    let old_rejected = old_rejected
        .into_active_model()
        .reject(db, 1)
        .await
        .unwrap();
    age(db, old_rejected.clone(), 400).await;

    // o banco de teste já traz usuários de exemplo: conta o que deve sair antes de rodar
    let limit: chrono::DateTime<chrono::FixedOffset> = (Local::now() - Duration::days(30)).into();
    let expected = users::Entity::find()
        .filter(safracafe::models::_entities::users::Column::ApprovalStatus.eq(STATUS_PENDING))
        .filter(safracafe::models::_entities::users::Column::CreatedAt.lt(limit))
        .count(db)
        .await
        .unwrap();
    assert!(expected >= 1);

    let removed = users::Model::purge_pending_older_than(db, 30)
        .await
        .unwrap();
    assert_eq!(removed, expected);

    assert!(users::Entity::find_by_id(old_pending.id)
        .one(db)
        .await
        .unwrap()
        .is_none());
    for keep in [recent_pending.id, old_approved.id, old_rejected.id] {
        assert!(users::Entity::find_by_id(keep)
            .one(db)
            .await
            .unwrap()
            .is_some());
    }
}
