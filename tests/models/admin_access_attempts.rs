use loco_rs::testing::prelude::*;
use safracafe::{
    app::App,
    models::admin_access_attempts::{self, looks_automated, AttemptInput},
};
use serial_test::serial;

fn input(ip: &str) -> AttemptInput {
    AttemptInput {
        ip: ip.to_string(),
        ip_source: "cf-connecting-ip".to_string(),
        method: "GET".to_string(),
        path: "/admin".to_string(),
        ..Default::default()
    }
}

#[test]
fn automated_user_agents_are_flagged() {
    assert!(looks_automated(None));
    assert!(looks_automated(Some("   ")));
    assert!(looks_automated(Some("curl/8.4.0")));
    assert!(looks_automated(Some("python-requests/2.31")));
    assert!(looks_automated(Some(
        "Mozilla/5.0 (compatible; Nmap Scripting Engine)"
    )));
    assert!(looks_automated(Some("Go-http-client/1.1")));
    assert!(!looks_automated(Some(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36"
    )));
}

#[tokio::test]
#[serial]
async fn record_clips_fields_and_drops_blank_optionals() {
    let boot = boot_test::<App>().await.unwrap();
    seed::<App>(&boot.app_context).await.unwrap();
    let db = &boot.app_context.db;

    let mut i = input(&"9".repeat(200));
    i.path = "/a".repeat(1000);
    i.user_agent = Some("   ".to_string());
    i.country = Some("BR-com-texto-muito-longo".to_string());
    let row = admin_access_attempts::Model::record(db, i).await.unwrap();

    assert_eq!(row.ip.chars().count(), 64);
    assert_eq!(row.path.chars().count(), 500);
    assert_eq!(row.user_agent, None);
    assert_eq!(row.country.as_deref(), Some("BR-com-t"));
}

#[tokio::test]
#[serial]
async fn prune_keeps_only_the_newest_rows() {
    let boot = boot_test::<App>().await.unwrap();
    seed::<App>(&boot.app_context).await.unwrap();
    let db = &boot.app_context.db;

    let mut last_id = 0;
    for n in 0..6 {
        last_id = admin_access_attempts::Model::record(db, input(&format!("192.0.2.{n}")))
            .await
            .unwrap()
            .id;
    }
    let removed = admin_access_attempts::Model::prune(db, last_id, 3)
        .await
        .unwrap();
    assert_eq!(removed, 3);

    let rows = admin_access_attempts::Model::all_newest_first(db)
        .await
        .unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].ip, "192.0.2.5"); // a mais nova sobrevive
    assert_eq!(rows[2].ip, "192.0.2.3");
}
