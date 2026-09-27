//! Backups no painel: listar, criar, apagar e restaurar (validada antes, com cópia de segurança, aplicada no boot).
//! Cada teste usa um banco e uma pasta de backups TEMPORÁRIOS (via `DATABASE_URL` e `BACKUPS_DIR`).

use std::path::{Path, PathBuf};

use axum::http::{header, HeaderValue};
use flate2::{write::GzEncoder, Compression};
use loco_rs::testing::prelude::*;
use safracafe::{
    app::App,
    backups,
    models::{_entities::admin_audit_log, users},
};
use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel, PaginatorTrait, Set};
use serde_json::json;
use std::io::Write;

/// Pasta temporária + variáveis de ambiente do teste; tudo é desfeito no `Drop`.
struct Ambiente {
    raiz: PathBuf,
}

impl Ambiente {
    fn novo() -> Self {
        let raiz = std::env::temp_dir().join(format!(
            "safracafe-backups-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(raiz.join("data")).unwrap();
        std::fs::create_dir_all(raiz.join("backups").join("safracafe")).unwrap();
        let db = raiz.join("data").join("t.sqlite");
        std::env::set_var("DATABASE_URL", format!("sqlite:{}?mode=rwc", db.display().to_string().replace('\\', "/")));
        std::env::set_var("BACKUPS_DIR", raiz.join("backups").join("safracafe"));
        Self { raiz }
    }
    fn backups(&self) -> PathBuf {
        self.raiz.join("backups").join("safracafe")
    }
    fn dados(&self) -> PathBuf {
        self.raiz.join("data")
    }
}

impl Drop for Ambiente {
    fn drop(&mut self) {
        std::env::remove_var("DATABASE_URL");
        std::env::remove_var("BACKUPS_DIR");
        let _ = std::fs::remove_dir_all(&self.raiz);
    }
}

fn gz(bytes: &[u8], destino: &Path) {
    let mut enc = GzEncoder::new(std::fs::File::create(destino).unwrap(), Compression::fast());
    enc.write_all(bytes).unwrap();
    enc.finish().unwrap();
}

async fn master(req: &loco_rs::TestServer, ctx: &loco_rs::app::AppContext) -> HeaderValue {
    req.post("/api/auth/register")
        .json(&json!({"name": "Admin Backup", "email": "admin-backup@test.com", "password": "CorrectPassword123"}))
        .await;
    let user = users::Model::find_by_email(&ctx.db, "admin-backup@test.com").await.unwrap();
    let mut active = user.into_active_model();
    active.role = Set(users::ROLE_MASTER.to_string());
    active.approval_status = Set(users::STATUS_APPROVED.to_string());
    let admin = active.update(&ctx.db).await.unwrap();
    let jwt = ctx.config.get_jwt_config().unwrap();
    let token = loco_rs::auth::jwt::JWT::new(&jwt.secret)
        .generate_token(3600, admin.pid.to_string(), serde_json::Map::new())
        .unwrap();
    HeaderValue::from_str(&format!("coffee_auth_session={token}")).unwrap()
}

fn arquivos(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    v.sort();
    v
}

#[test]
fn only_the_expected_backup_names_are_accepted() {
    assert!(backups::valid_name("safracafe_20260926_030001.sqlite.gz"));
    assert!(backups::valid_name("safracafe_20260926_030001_pre-restore.sqlite.gz"));
    for ruim in ["../safracafe_20260926_030001.sqlite.gz", "safracafe_2026_1.sqlite.gz", "outro.sqlite.gz", "safracafe_20260926_030001.sqlite", "/etc/passwd", ""] {
        assert!(!backups::valid_name(ruim), "{ruim}");
    }
    assert_eq!(
        backups::db_path_from_uri("sqlite:///usr/app/data/x.sqlite?mode=rwc").unwrap(),
        PathBuf::from("/usr/app/data/x.sqlite")
    );
    assert!(backups::db_path_from_uri("sqlite::memory:").is_none());
}

#[tokio::test]
#[serial_test::serial]
async fn the_page_lists_only_valid_backup_names() {
    let amb = Ambiente::novo();
    gz(b"x", &amb.backups().join("safracafe_20260101_030000.sqlite.gz"));
    std::fs::write(amb.backups().join("lixo.txt"), "x").unwrap();
    request::<App, _, _>(|req, ctx| async move {
        let cookie = master(&req, &ctx).await;
        let sem = req.get("/coffee/backups").await;
        assert_eq!(sem.status_code().as_u16(), 303);
        let html = req.get("/coffee/backups").add_header(header::COOKIE, cookie).await.text();
        assert!(html.contains("safracafe_20260101_030000.sqlite.gz"));
        assert!(!html.contains("lixo.txt"));
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn creating_a_backup_makes_a_valid_file_and_records_it() {
    let amb = Ambiente::novo();
    let dir = amb.backups();
    let dados = amb.dados();
    request::<App, _, _>(|req, ctx| async move {
        let cookie = master(&req, &ctx).await;
        let res = req.post("/coffee/backups/create").add_header(header::COOKIE, cookie).await;
        assert_eq!(res.status_code().as_u16(), 200);
        let nomes = arquivos(&dir);
        assert_eq!(nomes.len(), 1, "{nomes:?}");
        assert!(backups::valid_name(&nomes[0]));
        // o backup criado abre, passa no integrity_check e tem a tabela users com o admin
        let usuarios = backups::check(&dir.join(&nomes[0]), &dados).await.unwrap();
        assert!(usuarios >= 1);
        let acoes = admin_audit_log::Entity::find().count(&ctx.db).await.unwrap();
        assert_eq!(acoes, 1);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn deleting_a_backup_needs_session_confirmation_and_a_valid_name() {
    let amb = Ambiente::novo();
    let dir = amb.backups();
    let nome = "safracafe_20260101_030000.sqlite.gz";
    gz(b"x", &dir.join(nome));
    request::<App, _, _>(|req, ctx| async move {
        let cookie = master(&req, &ctx).await;
        let corpo = json!({"name": nome, "confirmation": "APAGAR"});

        req.post("/coffee/backups/delete").form(&corpo).await; // sem sessão
        req.post("/coffee/backups/delete")
            .add_header(header::COOKIE, cookie.clone())
            .form(&json!({"name": nome}))
            .await; // sem confirmação
        assert!(dir.join(nome).exists());

        // nome fora do padrão (caminho) nunca apaga nada
        std::fs::write(dir.parent().unwrap().join("fora.txt"), "x").unwrap();
        req.post("/coffee/backups/delete")
            .add_header(header::COOKIE, cookie.clone())
            .form(&json!({"name": "../fora.txt", "confirmation": "APAGAR"}))
            .await;
        assert!(dir.parent().unwrap().join("fora.txt").exists());

        req.post("/coffee/backups/delete").add_header(header::COOKIE, cookie).form(&corpo).await;
        assert!(!dir.join(nome).exists());
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn restoring_validates_keeps_a_safety_copy_and_leaves_the_marker() {
    let amb = Ambiente::novo();
    let dir = amb.backups();
    let dados = amb.dados();
    request::<App, _, _>(|req, ctx| async move {
        let cookie = master(&req, &ctx).await;
        req.post("/coffee/backups/create").add_header(header::COOKIE, cookie.clone()).await;
        let alvo = arquivos(&dir).pop().unwrap();
        // um segundo com o mesmo relógio daria o mesmo nome; espera para a cópia de segurança ter nome próprio
        std::thread::sleep(std::time::Duration::from_millis(1100));

        // sem a palavra: nada acontece
        req.post("/coffee/backups/restore")
            .add_header(header::COOKIE, cookie.clone())
            .form(&json!({"name": alvo}))
            .await;
        assert!(!dados.join(backups::MARKER_RESTORE).exists());

        let res = req
            .post("/coffee/backups/restore")
            .add_header(header::COOKIE, cookie)
            .form(&json!({"name": alvo, "confirmation": "RESTAURAR"}))
            .await;
        assert_eq!(res.status_code().as_u16(), 200);
        assert!(res.text().contains("Restaurando"));
        assert_eq!(std::fs::read_to_string(dados.join(backups::MARKER_RESTORE)).unwrap(), alvo);
        assert!(dados.join(backups::MARKER_REAPPLY).exists());
        let nomes = arquivos(&dir);
        assert!(nomes.iter().any(|n| n.contains("_pre-restore")), "sem cópia de segurança: {nomes:?}");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn a_corrupted_or_foreign_backup_is_refused_and_nothing_changes() {
    let amb = Ambiente::novo();
    let dir = amb.backups();
    let dados = amb.dados();
    let ruim = "safracafe_20260102_030000.sqlite.gz";
    gz(b"isto nao e um banco sqlite", &dir.join(ruim));
    request::<App, _, _>(|req, ctx| async move {
        let cookie = master(&req, &ctx).await;
        let res = req
            .post("/coffee/backups/restore")
            .add_header(header::COOKIE, cookie)
            .form(&json!({"name": ruim, "confirmation": "RESTAURAR"}))
            .await;
        assert!(res.text().contains("Backup recusado"));
        assert!(!dados.join(backups::MARKER_RESTORE).exists());
        assert_eq!(arquivos(&dir), vec![ruim.to_string()], "não pode ter criado cópia nem marcador");
    })
    .await;
}

#[test]
#[serial_test::serial]
fn the_pending_restore_swaps_the_database_file_at_boot() {
    let amb = Ambiente::novo();
    let db = amb.dados().join("t.sqlite");
    std::fs::write(&db, b"BANCO ATUAL").unwrap();
    std::fs::write(amb.dados().join("t.sqlite-wal"), b"wal antigo").unwrap();
    let nome = "safracafe_20260103_030000.sqlite.gz";
    gz(b"BANCO DO BACKUP", &amb.backups().join(nome));
    std::fs::write(amb.dados().join(backups::MARKER_RESTORE), nome).unwrap();

    backups::apply_pending_restore();

    assert_eq!(std::fs::read(&db).unwrap(), b"BANCO DO BACKUP");
    assert!(!amb.dados().join("t.sqlite-wal").exists(), "o wal antigo precisa sumir");
    assert!(!amb.dados().join(backups::MARKER_RESTORE).exists(), "o marcador é consumido");
}

#[test]
#[serial_test::serial]
fn a_bad_marker_never_touches_the_database_or_loops() {
    let amb = Ambiente::novo();
    let db = amb.dados().join("t.sqlite");
    std::fs::write(&db, b"BANCO ATUAL").unwrap();

    // nome inválido no marcador
    std::fs::write(amb.dados().join(backups::MARKER_RESTORE), "../../etc/passwd").unwrap();
    backups::apply_pending_restore();
    assert_eq!(std::fs::read(&db).unwrap(), b"BANCO ATUAL");
    assert!(!amb.dados().join(backups::MARKER_RESTORE).exists());

    // nome válido, mas o arquivo não existe
    std::fs::write(amb.dados().join(backups::MARKER_RESTORE), "safracafe_20260104_030000.sqlite.gz").unwrap();
    backups::apply_pending_restore();
    assert_eq!(std::fs::read(&db).unwrap(), b"BANCO ATUAL");
    assert!(!amb.dados().join(backups::MARKER_RESTORE).exists());
    assert!(!amb.dados().join("restore_incoming.sqlite").exists());
}

#[tokio::test]
#[serial_test::serial]
async fn after_a_restore_the_erased_accounts_are_erased_again() {
    let amb = Ambiente::novo();
    let dados = amb.dados();
    std::env::set_var("DELETED_PIDS_FILE", dados.join("deleted_pids.log"));
    request::<App, _, _>(|req, ctx| async move {
        for email in ["voltou@test.com", "fica@test.com"] {
            req.post("/api/auth/register")
                .json(&json!({"name": "Produtor", "email": email, "password": "CorrectPassword123"}))
                .await;
        }
        // o titular de "voltou" tinha apagado a conta antes do backup: a anotação anônima existe, o usuário "voltou" no banco
        let voltou = users::Model::find_by_email(&ctx.db, "voltou@test.com").await.unwrap();
        safracafe::models::deleted_accounts::record_now(&voltou.pid);

        // sem o marcador, nada acontece
        backups::finish_restore(&ctx.db, &ctx.config.database.uri).await.unwrap();
        assert!(users::Model::find_by_email(&ctx.db, "voltou@test.com").await.is_ok());

        // com o marcador deixado pela restauração: apaga de novo só quem foi anotado e consome o marcador
        std::fs::write(dados.join(backups::MARKER_REAPPLY), "").unwrap();
        backups::finish_restore(&ctx.db, &ctx.config.database.uri).await.unwrap();
        assert!(users::Model::find_by_email(&ctx.db, "voltou@test.com").await.is_err());
        assert!(users::Model::find_by_email(&ctx.db, "fica@test.com").await.is_ok());
        assert!(!dados.join(backups::MARKER_REAPPLY).exists());
    })
    .await;
    std::env::remove_var("DELETED_PIDS_FILE");
}

#[tokio::test]
#[serial_test::serial]
async fn delete_all_needs_session_and_confirmation_and_never_touches_pre_restore_copies() {
    let amb = Ambiente::novo();
    let dir = amb.backups();
    for nome in [
        "safracafe_20260101_030000.sqlite.gz",
        "safracafe_20260102_030000.sqlite.gz",
        "safracafe_20260103_030000_pre-restore.sqlite.gz",
    ] {
        gz(b"x", &dir.join(nome));
    }
    request::<App, _, _>(|req, ctx| async move {
        let cookie = master(&req, &ctx).await;

        req.post("/coffee/backups/delete-all").form(&json!({"confirmation": "APAGAR"})).await; // sem sessão
        assert_eq!(arquivos(&dir).len(), 3, "sem sessão nada pode sumir");

        req.post("/coffee/backups/delete-all").add_header(header::COOKIE, cookie.clone()).form(&json!({})).await; // sem a palavra
        assert_eq!(arquivos(&dir).len(), 3, "sem a confirmação nada pode sumir");

        let res = req
            .post("/coffee/backups/delete-all")
            .add_header(header::COOKIE, cookie)
            .form(&json!({"confirmation": "APAGAR"}))
            .await;
        assert_eq!(res.status_code().as_u16(), 200);
        let restantes = arquivos(&dir);
        assert_eq!(restantes, vec!["safracafe_20260103_030000_pre-restore.sqlite.gz".to_string()], "a cópia de segurança fica");
        let acoes = admin_audit_log::Entity::find().count(&ctx.db).await.unwrap();
        assert_eq!(acoes, 1);
    })
    .await;
}
