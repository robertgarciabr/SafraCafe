//! `users:reapply_deletions`: depois de restaurar um backup, apaga de novo as contas que os
//! titulares já tinham apagado (lidas do arquivo anônimo), com todos os dados; não toca em quem não
//! está no arquivo nem na conta mestre.

use chrono::{Duration, Utc};
use loco_rs::{boot::run_task, task, testing::prelude::*};
use safracafe::{
    app::App,
    models::{
        _entities::farms,
        deleted_accounts::{record, RETENTION_DAYS},
        users::{self, RegisterParams},
    },
};
use sea_orm::{ActiveValue, EntityTrait};
use serial_test::serial;
use uuid::Uuid;

async fn new_user(db: &sea_orm::DatabaseConnection, email: &str) -> users::Model {
    users::Model::create_with_password(
        db,
        &RegisterParams {
            email: email.to_string(),
            password: "SenhaForte12345".to_string(),
            name: "Teste Restaurado".to_string(),
        },
    )
    .await
    .unwrap()
}

async fn add_farm(db: &sea_orm::DatabaseConnection, user_id: i64) -> i64 {
    let farm = farms::ActiveModel {
        name: ActiveValue::set("Fazenda Restaurada".to_string()),
        municipality: ActiveValue::set("Cachoeiro".to_string()),
        total_area: ActiveValue::set(3.0),
        user_id: ActiveValue::set(user_id),
        ..Default::default()
    };
    farms::Entity::insert(farm)
        .exec(db)
        .await
        .unwrap()
        .last_insert_id
}

#[tokio::test]
#[serial]
async fn reapply_deletes_listed_accounts_with_their_data_and_nothing_else() {
    let boot = boot_test::<App>().await.unwrap();
    seed::<App>(&boot.app_context).await.unwrap();
    let db = &boot.app_context.db;

    let path = std::env::temp_dir().join(format!("zz-deleted-task-{}.log", Uuid::new_v4()));
    std::env::set_var("DELETED_PIDS_FILE", &path);

    // volta do backup: a conta que o titular apagou reaparece (com fazenda), e outra que nunca foi apagada
    let ressuscitada = new_user(db, "ressuscitada@exemplo.test").await;
    let farm_id = add_farm(db, ressuscitada.id).await;
    let intocada = new_user(db, "intocada@exemplo.test").await;

    record(&path, &ressuscitada.pid, Utc::now() - Duration::days(3)).unwrap();
    // anotação vencida (mais de 14 dias) NÃO deve apagar ninguém e é descartada
    record(
        &path,
        &intocada.pid,
        Utc::now() - Duration::days(RETENTION_DAYS + 5),
    )
    .unwrap();

    run_task::<App>(
        &boot.app_context,
        Some(&"users:reapply_deletions".to_string()),
        &task::Vars::default(),
    )
    .await
    .unwrap();

    assert!(users::Entity::find_by_id(ressuscitada.id)
        .one(db)
        .await
        .unwrap()
        .is_none());
    assert!(farms::Entity::find_by_id(farm_id)
        .one(db)
        .await
        .unwrap()
        .is_none());
    assert!(users::Entity::find_by_id(intocada.id)
        .one(db)
        .await
        .unwrap()
        .is_some());
    assert!(!std::fs::read_to_string(&path)
        .unwrap()
        .contains(&intocada.pid.to_string()));
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
#[serial]
async fn reapply_never_deletes_the_master_account() {
    let boot = boot_test::<App>().await.unwrap();
    seed::<App>(&boot.app_context).await.unwrap();
    let db = &boot.app_context.db;

    let path = std::env::temp_dir().join(format!("zz-deleted-master-{}.log", Uuid::new_v4()));
    std::env::set_var("DELETED_PIDS_FILE", &path);

    let master = new_user(db, "mestre-restaurado@exemplo.test").await;
    let mut a: users::ActiveModel = master.clone().into();
    a.role = ActiveValue::set(users::ROLE_MASTER.to_string());
    sea_orm::ActiveModelTrait::update(a, db).await.unwrap();
    record(&path, &master.pid, Utc::now()).unwrap();

    run_task::<App>(
        &boot.app_context,
        Some(&"users:reapply_deletions".to_string()),
        &task::Vars::default(),
    )
    .await
    .unwrap();

    assert!(users::Entity::find_by_id(master.id)
        .one(db)
        .await
        .unwrap()
        .is_some());
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
#[serial]
async fn reapply_stops_on_database_error_without_pruning_the_record() {
    let path = std::env::temp_dir().join(format!("zz-teste-deleted-db-error-{}.log", Uuid::new_v4()));
    std::env::set_var("DELETED_PIDS_FILE", &path);
    let pid = Uuid::new_v4();
    record(&path, &pid, Utc::now()).unwrap();
    let db = sea_orm::Database::connect("sqlite::memory:").await.unwrap();
    let result = safracafe::models::deleted_accounts::reapply_all(&db).await;
    let preserved = std::fs::read_to_string(&path).unwrap().contains(&pid.to_string());
    let _ = std::fs::remove_file(&path);
    std::env::remove_var("DELETED_PIDS_FILE");
    assert!(result.is_err());
    assert!(preserved);
}
