//! Registro anônimo de contas apagadas: grava só `pid` + data, respeita o prazo de 14 dias e
//! descarta o que passou dele.

use chrono::{Duration, Utc};
use safracafe::models::deleted_accounts::{prune, recent, record, RETENTION_DAYS};
use uuid::Uuid;

fn temp_file() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("zz-deleted-model-{}.log", Uuid::new_v4()))
}

#[test]
fn missing_file_means_nothing_to_do() {
    let path = temp_file();
    assert!(recent(&path, Utc::now(), RETENTION_DAYS)
        .unwrap()
        .is_empty());
    assert_eq!(prune(&path, Utc::now(), RETENTION_DAYS).unwrap(), 0);
}

#[test]
fn record_writes_only_pid_and_date() {
    let path = temp_file();
    let pid = Uuid::new_v4();
    record(&path, &pid, Utc::now()).unwrap();

    let text = std::fs::read_to_string(&path).unwrap();
    let mut parts = text.trim_end().split('\t');
    assert_eq!(parts.next().unwrap(), pid.to_string());
    assert!(parts.next().is_some());
    assert!(parts.next().is_none(), "só duas colunas: pid e data");
    assert_eq!(
        recent(&path, Utc::now(), RETENTION_DAYS).unwrap(),
        vec![pid]
    );
    let _ = std::fs::remove_file(&path);
}

#[test]
fn recent_and_prune_respect_the_retention_window() {
    let path = temp_file();
    let old = Uuid::new_v4();
    let fresh = Uuid::new_v4();
    let now = Utc::now();
    record(&path, &old, now - Duration::days(RETENTION_DAYS + 1)).unwrap();
    record(&path, &fresh, now - Duration::days(RETENTION_DAYS - 1)).unwrap();
    // linha ilegível também é descartada
    std::fs::write(
        &path,
        format!(
            "{}lixo sem tabulacao\n",
            std::fs::read_to_string(&path).unwrap()
        ),
    )
    .unwrap();

    assert_eq!(recent(&path, now, RETENTION_DAYS).unwrap(), vec![fresh]);
    assert_eq!(prune(&path, now, RETENTION_DAYS).unwrap(), 2);

    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(&fresh.to_string()));
    assert!(!text.contains(&old.to_string()));
    let _ = std::fs::remove_file(&path);
}
