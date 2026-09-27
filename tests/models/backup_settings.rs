use chrono::{Duration, Utc};
use loco_rs::testing::prelude::*;
use safracafe::app::App;
use safracafe::models::backup_settings::{self, MODO_INCREMENTAL};
use serial_test::serial;

#[tokio::test]
#[serial]
async fn cria_config_padrao_desativada() {
    let boot = boot_test::<App>().await.unwrap();
    let cfg = backup_settings::Model::current(&boot.app_context.db).await.unwrap();
    assert_eq!(cfg.ativo, Some(false));
    assert_eq!(cfg.modo_valido(), "full");
    assert_eq!(cfg.retencao_dias, Some(14));
}

#[tokio::test]
#[serial]
async fn salva_config_do_painel_e_relee() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    backup_settings::Model::save_config(db, true, MODO_INCREMENTAL, None, Some(6), 30)
        .await
        .unwrap();
    let cfg = backup_settings::Model::current(db).await.unwrap();
    assert_eq!(cfg.ativo, Some(true));
    assert_eq!(cfg.modo_valido(), MODO_INCREMENTAL);
    assert_eq!(cfg.intervalo_horas, Some(6));
    assert_eq!(cfg.retencao_dias, Some(30));
}

#[tokio::test]
#[serial]
async fn desativado_nunca_e_devido() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    backup_settings::Model::save_config(db, false, "full", Some("00:00".into()), None, 14)
        .await
        .unwrap();
    let cfg = backup_settings::Model::current(db).await.unwrap();
    assert!(!cfg.devido_agora(Utc::now()));
}

#[tokio::test]
#[serial]
async fn intervalo_horas_dispara_so_depois_de_passado_o_tempo() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    backup_settings::Model::save_config(db, true, "full", None, Some(6), 14)
        .await
        .unwrap();
    let cfg = backup_settings::Model::current(db).await.unwrap();
    // nunca rodou ainda: é devido
    assert!(cfg.devido_agora(Utc::now()));

    backup_settings::Model::mark_run(db).await.unwrap();
    let cfg = backup_settings::Model::current(db).await.unwrap();
    // acabou de rodar: não é devido
    assert!(!cfg.devido_agora(Utc::now()));
    // 7h depois (> 6h configuradas): é devido de novo
    assert!(cfg.devido_agora(Utc::now() + Duration::hours(7)));
}

#[tokio::test]
#[serial]
async fn horario_fixo_dispara_uma_vez_por_dia() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    backup_settings::Model::save_config(db, true, "full", Some("00:00".into()), None, 14)
        .await
        .unwrap();
    let cfg = backup_settings::Model::current(db).await.unwrap();
    assert!(cfg.devido_agora(Utc::now()));
    backup_settings::Model::mark_run(db).await.unwrap();
    let cfg = backup_settings::Model::current(db).await.unwrap();
    // já rodou hoje: não dispara de novo hoje
    assert!(!cfg.devido_agora(Utc::now()));
    // amanhã (mesmo horário): dispara de novo
    assert!(cfg.devido_agora(Utc::now() + Duration::days(1)));
}
