//! Backups do banco pelo painel: listar, criar, apagar e restaurar.
//!
//! Os arquivos ficam numa pasta (`BACKUPS_DIR`, por padrão `/usr/app/backups/safracafe`, que na VM é a mesma pasta dos
//! backups diários do `backup_db.sh`): `safracafe_AAAAMMDD_HHMMSS.sqlite.gz`. Criar usa `VACUUM INTO` (cópia
//! consistente com o app rodando).
//!
//! RESTAURAR nunca troca o banco com o app rodando: o painel valida o backup (abre, `integrity_check`, tabela `users`),
//! grava uma cópia de segurança do estado atual (`..._pre-restore`), deixa um marcador na pasta de dados e reinicia o
//! app. No PRÓXIMO boot, antes de o banco ser aberto, o `main` troca o arquivo (`apply_pending_restore`); depois das
//! migrations, o `before_run` reaplica as exclusões de LGPD (`finish_restore`).

use std::{
    fs,
    io::{self},
    path::{Path, PathBuf},
    sync::OnceLock,
};

use chrono::{DateTime, Utc};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use regex::Regex;
use sea_orm::{ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement};
use serde::Serialize;

pub const DIR_ENV: &str = "BACKUPS_DIR";
const DEFAULT_DIR: &str = "/usr/app/backups/safracafe";
/// Marcadores na pasta de dados (ao lado do arquivo do banco).
pub const MARKER_RESTORE: &str = "restore_pending";
pub const MARKER_REAPPLY: &str = "reapply_pending";

/// Pasta dos backups do banco.
#[must_use]
pub fn dir() -> PathBuf {
    std::env::var(DIR_ENV).map_or_else(|_| PathBuf::from(DEFAULT_DIR), PathBuf::from)
}

fn name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^safracafe_\d{8}_\d{6}(_pre-restore)?\.sqlite\.gz$").expect("regex válida")
    })
}

/// Só estes nomes são aceitos (barra qualquer caminho ou nome inventado).
#[must_use]
pub fn valid_name(name: &str) -> bool {
    name_re().is_match(name)
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupFile {
    pub name: String,
    pub size: u64,
    pub modified: DateTime<Utc>,
    /// Cópia de segurança feita automaticamente antes de uma restauração.
    pub pre_restore: bool,
}

/// Backups da pasta, do mais novo para o mais antigo. Pasta inexistente = lista vazia.
///
/// # Errors
///
/// When the directory exists but cannot be read
pub fn list(dir: &Path) -> io::Result<Vec<BackupFile>> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !valid_name(&name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let modified = meta
            .modified()
            .map_or_else(|_| Utc::now(), DateTime::<Utc>::from);
        out.push(BackupFile {
            pre_restore: name.contains("_pre-restore"),
            size: meta.len(),
            modified,
            name,
        });
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then(b.name.cmp(&a.name)));
    Ok(out)
}

/// Tamanho legível (KB/MB).
#[must_use]
pub fn human_size(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else {
        format!("{} KB", bytes.div_ceil(1024).max(1))
    }
}

/// Caminho do arquivo do banco a partir da URI (`sqlite:///abs/x.sqlite?mode=rwc`, `sqlite://rel.sqlite`).
#[must_use]
pub fn db_path_from_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri
        .strip_prefix("sqlite://")
        .or_else(|| uri.strip_prefix("sqlite:"))?;
    let path = rest.split('?').next()?;
    if path.is_empty() || path.contains(":memory:") {
        return None;
    }
    Some(PathBuf::from(path))
}

/// Apaga um backup pelo nome (validado).
///
/// # Errors
///
/// Invalid name, missing file or I/O failure
pub fn delete(dir: &Path, name: &str) -> Result<(), String> {
    if !valid_name(name) {
        return Err("nome de backup inválido".into());
    }
    fs::remove_file(dir.join(name)).map_err(|e| format!("não foi possível apagar: {e}"))
}

/// Apaga TODOS os backups da pasta, um a um pelo nome exato (listado, validado). Nunca apaga cópias
/// `_pre-restore` (ficam como segurança de uma restauração recente). Continua mesmo se um arquivo falhar
/// e devolve (quantos apagou, o texto do primeiro erro, se houve).
///
/// # Errors
///
/// When the directory cannot be listed
pub fn delete_all(dir: &Path) -> Result<(u64, Option<String>), String> {
    let arquivos = list(dir).map_err(|e| format!("não foi possível listar a pasta: {e}"))?;
    let mut apagados = 0_u64;
    let mut erro = None;
    for b in arquivos.into_iter().filter(|b| !b.pre_restore) {
        match delete(dir, &b.name) {
            Ok(()) => apagados += 1,
            Err(e) if erro.is_none() => erro = Some(e),
            Err(_) => {}
        }
    }
    Ok((apagados, erro))
}

/// Apaga backups (nunca `_pre-restore`) mais velhos que `dias`. Retenção configurável pelo painel
/// (`backup_settings.retencao_dias`), chamada logo após cada backup automático.
///
/// # Errors
///
/// When the directory cannot be listed
pub fn apply_retention(dir: &Path, dias: i64) -> Result<u64, String> {
    if dias <= 0 {
        return Ok(0);
    }
    let limite = Utc::now() - chrono::Duration::days(dias);
    let arquivos = list(dir).map_err(|e| format!("não foi possível listar a pasta: {e}"))?;
    let mut apagados = 0_u64;
    for b in arquivos.into_iter().filter(|b| !b.pre_restore && b.modified < limite) {
        if delete(dir, &b.name).is_ok() {
            apagados += 1;
        }
    }
    Ok(apagados)
}

fn gzip(src: &Path, dst: &Path) -> io::Result<()> {
    let mut entrada = fs::File::open(src)?;
    let mut enc = GzEncoder::new(fs::File::create(dst)?, Compression::new(6));
    io::copy(&mut entrada, &mut enc)?;
    enc.finish()?;
    Ok(())
}

fn gunzip_to(src: &Path, dst: &Path) -> io::Result<()> {
    let mut dec = GzDecoder::new(fs::File::open(src)?);
    let mut saida = fs::File::create(dst)?;
    io::copy(&mut dec, &mut saida)?;
    Ok(())
}

/// Cria um backup consistente do banco em `dir` (`suffix` vazio, ou `_pre-restore`). Devolve o nome do arquivo.
///
/// # Errors
///
/// Directory, `VACUUM INTO` or compression failure
pub async fn create(db: &DatabaseConnection, dir: &Path, suffix: &str) -> Result<String, String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("não foi possível criar a pasta de backups: {e}"))?;
    let base = format!("safracafe_{}{}", Utc::now().format("%Y%m%d_%H%M%S"), suffix);
    let tmp = dir.join(format!("{base}.sqlite.tmp"));
    let gz = dir.join(format!("{base}.sqlite.gz"));
    if gz.exists() {
        return Err("já existe um backup neste segundo; tente de novo".into());
    }
    let sql = format!(
        "VACUUM INTO '{}'",
        tmp.display().to_string().replace('\'', "''")
    );
    db.execute_unprepared(&sql)
        .await
        .map_err(|e| format!("falha ao copiar o banco: {e}"))?;
    let res = gzip(&tmp, &gz);
    let _ = fs::remove_file(&tmp);
    res.map_err(|e| format!("falha ao compactar: {e}"))?;
    Ok(format!("{base}.sqlite.gz"))
}

/// Valida um backup ANTES de restaurar: descompacta numa cópia de trabalho, abre em somente leitura, roda
/// `PRAGMA integrity_check` e conta a tabela `users`. Devolve o número de usuários do backup.
///
/// # Errors
///
/// The backup is missing, corrupted or is not a `SafraCafé` database
pub async fn check(gz: &Path, work: &Path) -> Result<i64, String> {
    fs::create_dir_all(work).map_err(|e| format!("pasta de trabalho: {e}"))?;
    let tmp = work.join(format!("restore_check_{}.sqlite", std::process::id()));
    gunzip_to(gz, &tmp).map_err(|e| format!("não foi possível descompactar o backup: {e}"))?;
    let url = format!(
        "sqlite:{}?mode=ro",
        tmp.display().to_string().replace('\\', "/")
    );

    let resultado: Result<i64, String> = async {
        let conn = Database::connect(&url)
            .await
            .map_err(|e| format!("o arquivo não abre como banco: {e}"))?;
        let integ = conn
            .query_one_raw(Statement::from_string(
                DbBackend::Sqlite,
                "PRAGMA integrity_check",
            ))
            .await
            .map_err(|e| format!("integrity_check falhou: {e}"))?
            .and_then(|r| r.try_get_by_index::<String>(0).ok())
            .unwrap_or_default();
        if integ != "ok" {
            return Err(format!("o backup está corrompido ({integ})"));
        }
        let n = conn
            .query_one_raw(Statement::from_string(
                DbBackend::Sqlite,
                "SELECT count(*) FROM users",
            ))
            .await
            .map_err(|_| "o arquivo não é um banco do SafraCafé (sem a tabela users)".to_string())?
            .and_then(|r| r.try_get_by_index::<i64>(0).ok())
            .unwrap_or(0);
        let _ = conn.close().await;
        Ok(n)
    }
    .await;

    for ext in ["", "-wal", "-shm"] {
        let mut p = tmp.clone().into_os_string();
        p.push(ext);
        let _ = fs::remove_file(p);
    }
    resultado
}

/// Deixa os marcadores que fazem o PRÓXIMO boot trocar o banco e reaplicar as exclusões.
///
/// # Errors
///
/// When a marker file cannot be written
pub fn stage(marker_dir: &Path, name: &str) -> io::Result<()> {
    fs::write(marker_dir.join(MARKER_RESTORE), name)?;
    fs::write(marker_dir.join(MARKER_REAPPLY), "")
}

/// Chamado pelo `main` ANTES de o app abrir o banco: se há restauração marcada, troca o arquivo do banco pelo
/// backup escolhido. O marcador é apagado primeiro, então uma falha nunca cria laço de reinício.
pub fn apply_pending_restore() {
    let Some(db) = std::env::var("DATABASE_URL")
        .ok()
        .and_then(|u| db_path_from_uri(&u))
    else {
        return;
    };
    let Some(data) = db.parent().map(Path::to_path_buf) else {
        return;
    };
    let marker = data.join(MARKER_RESTORE);
    let Ok(raw) = fs::read_to_string(&marker) else {
        return;
    };
    let _ = fs::remove_file(&marker);

    let name = raw.trim().to_string();
    if !valid_name(&name) {
        eprintln!("restauração ignorada: nome de backup inválido no marcador");
        return;
    }
    let incoming = data.join("restore_incoming.sqlite");
    if let Err(e) = gunzip_to(&dir().join(&name), &incoming) {
        let _ = fs::remove_file(&incoming);
        eprintln!("restauração recusada ({name}): {e}");
        return;
    }
    for ext in ["-wal", "-shm"] {
        let mut p = db.clone().into_os_string();
        p.push(ext);
        let _ = fs::remove_file(p);
    }
    match fs::rename(&incoming, &db) {
        Ok(()) => eprintln!("restauração aplicada: {name}"),
        Err(e) => eprintln!("restauração falhou ao trocar o arquivo ({name}): {e}"),
    }
}

/// Chamado depois das migrations (`before_run`): se a restauração deixou o marcador, apaga de novo as contas que os
/// titulares já tinham apagado (LGPD) e remove o marcador.
///
/// # Errors
///
/// When re-applying the deletions fails
pub async fn finish_restore(db: &DatabaseConnection, db_uri: &str) -> loco_rs::Result<()> {
    let Some(data) = db_path_from_uri(db_uri).and_then(|p| p.parent().map(Path::to_path_buf))
    else {
        return Ok(());
    };
    let marker = data.join(MARKER_REAPPLY);
    if !marker.exists() {
        return Ok(());
    }
    let (removed, pruned) = crate::models::deleted_accounts::reapply_all(db).await?;
    let _ = fs::remove_file(&marker);
    tracing::warn!(
        removed,
        pruned,
        "Restauração de backup concluída: exclusões de LGPD reaplicadas"
    );
    Ok(())
}

/// Agendador do backup automático: sem root, sem processo externo, roda dentro do próprio app.
/// A cada 5 minutos lê `backup_settings` (editável só pelo painel `/coffee/backups`) e, se estiver na hora
/// (`Model::devido_agora`), cria o backup no modo configurado e aplica a retenção. Chamado uma vez no boot
/// (`before_run`); o loop roda para sempre numa task em segundo plano.
pub fn spawn_scheduler(db: DatabaseConnection) {
    tokio::spawn(async move {
        let mut intervalo = tokio::time::interval(std::time::Duration::from_secs(300));
        loop {
            intervalo.tick().await;
            let config = match crate::models::backup_settings::Model::current(&db).await {
                Ok(c) => c,
                Err(e) => {
                    tracing::error!(erro = %e, "backup automático: não foi possível ler backup_settings");
                    continue;
                }
            };
            if !config.devido_agora(Utc::now()) {
                continue;
            }
            let modo = config.modo_valido().to_string();
            match create(&db, &dir(), "").await {
                Ok(nome) => {
                    tracing::info!(backup = nome, modo, "Backup automático criado (agendador)");
                    if let Err(e) = crate::models::backup_settings::Model::mark_run(&db).await {
                        tracing::error!(erro = %e, "backup automático: falha ao marcar last_run_at");
                    }
                    if let Some(dias) = config.retencao_dias {
                        match apply_retention(&dir(), dias) {
                            Ok(n) if n > 0 => tracing::info!(apagados = n, "Retenção de backups aplicada"),
                            Ok(_) => {}
                            Err(e) => tracing::error!(erro = e, "backup automático: falha na retenção"),
                        }
                    }
                }
                Err(e) => tracing::error!(erro = e, "backup automático: falha ao criar o backup"),
            }
        }
    });
}
