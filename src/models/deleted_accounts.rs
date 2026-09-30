//! Registro anônimo de contas apagadas (LGPD): só o identificador da conta (`pid`, sem nome nem
//! e-mail) e a data, num arquivo simples na pasta de dados, FORA do banco. Assim, restaurar um
//! backup do banco não ressuscita quem pediu para ser apagado: depois da restauração, a tarefa
//! `users:reapply_deletions` apaga de novo essas contas. As linhas valem pelo prazo de retenção
//! dos backups (14 dias) e depois são descartadas.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;
use uuid::Uuid;

static FILE_LOCK: Mutex<()> = Mutex::new(());

// No Windows, File::open de um diretório retorna acesso negado. O arquivo já foi
// sincronizado; no Unix também sincronizamos a entrada nova/renomeada do diretório.
fn sync_parent_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        fs::File::open(dir)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Prazo (dias) igual à retenção dos backups do banco.
pub const RETENTION_DAYS: i64 = 14;

/// Caminho do arquivo (`DELETED_PIDS_FILE` ou a pasta de dados do app).
#[must_use]
pub fn default_path() -> PathBuf {
    std::env::var("DELETED_PIDS_FILE").map_or_else(
        |_| PathBuf::from("/usr/app/data/deleted_pids.log"),
        PathBuf::from,
    )
}

/// Grava o pedido de exclusão antes de apagar a conta (uma linha: `pid<TAB>data`).
///
/// # Errors
///
/// When the file cannot be created or written
pub fn record(path: &Path, pid: &Uuid, now: DateTime<Utc>) -> io::Result<()> {
    let _guard = FILE_LOCK.lock();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let existed = path.exists();
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    f.write_all(format!("{pid}\t{}\n", now.to_rfc3339()).as_bytes())?;
    f.sync_all()?;
    if !existed {
        sync_parent_directory(path)?;
    }
    Ok(())
}

/// Grava agora, no caminho padrão. A exclusão só pode começar se a gravação durável passar.
pub fn record_now(pid: &Uuid) -> io::Result<()> {
    record(&default_path(), pid, Utc::now())
}

fn parse(line: &str) -> Option<(Uuid, DateTime<Utc>)> {
    let (pid, when) = line.split_once('\t')?;
    let pid = Uuid::parse_str(pid.trim()).ok()?;
    let when = DateTime::parse_from_rfc3339(when.trim())
        .ok()?
        .with_timezone(&Utc);
    Some((pid, when))
}

fn parse_lines(text: &str) -> io::Result<Vec<(Uuid, DateTime<Utc>)>> {
    text.lines()
        .enumerate()
        .map(|(index, line)| {
            parse(line).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, format!("linha {} inválida no registro de exclusões", index + 1))
            })
        })
        .collect()
}

fn read_lines(path: &Path) -> io::Result<Vec<(Uuid, DateTime<Utc>)>> {
    let _guard = FILE_LOCK.lock();
    match fs::read_to_string(path) {
        Ok(text) => parse_lines(&text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Contas apagadas dentro do prazo (últimos `days` dias).
///
/// # Errors
///
/// When the file exists but cannot be read
pub fn recent(path: &Path, now: DateTime<Utc>, days: i64) -> io::Result<Vec<Uuid>> {
    let limit = now - Duration::days(days);
    Ok(read_lines(path)?
        .into_iter()
        .filter(|(_, when)| *when >= limit)
        .map(|(pid, _)| pid)
        .collect())
}

/// Descarta as linhas fora do prazo. Linhas ilegíveis impedem a limpeza.
///
/// # Errors
///
/// When the file cannot be read or rewritten
pub fn prune(path: &Path, now: DateTime<Utc>, days: i64) -> io::Result<usize> {
    let _guard = FILE_LOCK.lock();
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    let limit = now - Duration::days(days);
    let entries = parse_lines(&text)?;
    let total = entries.len();
    let kept: Vec<String> = entries
        .into_iter()
        .filter(|(_, when)| *when >= limit)
        .map(|(pid, when)| format!("{pid}\t{}\n", when.to_rfc3339()))
        .collect();
    let tmp = path.with_extension(format!("tmp-{}", Uuid::new_v4()));
    let result = (|| {
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(kept.concat().as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, path)?;
        sync_parent_directory(path)?;
        Ok::<(), io::Error>(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result?;
    Ok(total - kept.len())
}

/// Apaga de novo (com todos os dados) as contas anotadas nos últimos `RETENTION_DAYS` dias, sem nunca tocar na
/// conta mestre, e descarta as anotações vencidas. Devolve (contas apagadas, anotações descartadas).
///
/// # Errors
///
/// When the note file cannot be read or rewritten, or a deletion fails
pub async fn reapply_all(db: &sea_orm::DatabaseConnection) -> loco_rs::Result<(u64, usize)> {
    use crate::models::users;
    let path = default_path();
    let now = Utc::now();
    let pids = recent(&path, now, RETENTION_DAYS)
        .map_err(|e| loco_rs::Error::string(&format!("não foi possível ler {}: {e}", path.display())))?;

    let mut removed = 0_u64;
    for pid in &pids {
        let user = match users::Model::find_by_pid(db, &pid.to_string()).await {
            Ok(user) => user,
            Err(loco_rs::model::ModelError::EntityNotFound) => continue,
            Err(err) => return Err(err.into()),
        };
        if user.is_master() {
            tracing::warn!(user_id = user.id, "Conta mestre ignorada na reaplicação");
            continue;
        }
        user.delete_with_data(db).await?;
        tracing::info!(user_id = user.id, "Conta apagada de novo após restauração de backup");
        removed += 1;
    }
    let pruned = prune(&path, now, RETENTION_DAYS)
        .map_err(|e| loco_rs::Error::string(&format!("não foi possível limpar {}: {e}", path.display())))?;
    Ok((removed, pruned))
}
