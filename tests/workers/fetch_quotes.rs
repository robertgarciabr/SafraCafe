use chrono::Local;
use loco_rs::{bgworker::BackgroundWorker, testing::prelude::*};
use safracafe::{
    app::App,
    models::_entities::price_quotes::Entity as PqEntity,
    workers::fetch_quotes::{FetchedQuote, Worker, WorkerArgs},
};
use sea_orm::EntityTrait;
use serial_test::serial;

#[tokio::test]
#[serial]
async fn test_run_fetch_quotes_worker() {
    let boot = boot_test::<App>().await.unwrap();

    // Testa o método save_quote diretamente para garantir persistência no banco
    let mock_quote = FetchedQuote {
        coffee_type: "Arábica Tipo 6 (Teste)".to_string(),
        price_per_bag: 1550.0,
        date: Local::now().date_naive(),
        source: "Teste Automatizado".to_string(),
    };

    let saved = Worker::save_quote(&boot.app_context, mock_quote).await;
    assert!(saved.is_ok(), "Deve salvar a cotação no banco sem erros");

    let quotes_in_db = PqEntity::find().all(&boot.app_context.db).await.unwrap();
    assert!(
        !quotes_in_db.is_empty(),
        "Deve haver cotação no banco de dados"
    );
    assert_eq!(quotes_in_db[0].price_per_bag, 1550.0);

    // Executa o perform_later para validar o lifecycle do BackgroundWorker
    assert!(
        Worker::perform_later(&boot.app_context, WorkerArgs {})
            .await
            .is_ok(),
        "BackgroundWorker deve enfileirar com sucesso"
    );
}
