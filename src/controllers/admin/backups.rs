//! Backups do banco no painel: listar, criar agora, apagar e restaurar. A restauração é validada antes, faz uma
//! cópia de segurança do estado atual e é aplicada no reinício do app (ver `crate::backups`). Os backups do e-mail
//! aparecem só como resumo (restaurar o e-mail é manual, RUNBOOK).

use std::path::{Path as FsPath, PathBuf};

use axum::{
    extract::{Form, State},
    response::{IntoResponse, Redirect, Response},
};
use chrono::{DateTime, Utc};
use loco_rs::controller::views::engine::TeraView;
use loco_rs::{environment::Environment, prelude::*};
use serde::{Deserialize, Serialize};

use super::{get_authenticated_admin, layout_context, merge, ConfirmParams};
use crate::backups;
use crate::models::{_entities::users, admin_audit_log, backup_settings};

#[derive(Serialize)]
struct BackupView {
    name: String,
    when: String,
    size: String,
    pre_restore: bool,
}

#[derive(Serialize)]
struct MailSummary {
    label: String,
    count: usize,
    last: String,
    total: String,
}

#[derive(Deserialize)]
pub struct BackupParams {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub confirmation: String,
}

fn brt(d: &DateTime<Utc>) -> String {
    let br = chrono::FixedOffset::west_opt(3 * 3600).expect("UTC-3 válido");
    d.with_timezone(&br).format("%d/%m/%Y %H:%M").to_string()
}

/// Pasta de dados (onde ficam o banco e os marcadores de restauração).
fn data_dir(ctx: &AppContext) -> Option<PathBuf> {
    backups::db_path_from_uri(&ctx.config.database.uri)
        .and_then(|p| p.parent().map(FsPath::to_path_buf))
}

fn mail_summary(label: &str, dir: &FsPath) -> MailSummary {
    let mut count = 0_usize;
    let mut total = 0_u64;
    let mut last: Option<DateTime<Utc>> = None;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let Ok(m) = e.metadata() else { continue };
            if !m.is_file() || e.file_name().to_string_lossy().ends_with(".log") {
                continue;
            }
            count += 1;
            total += m.len();
            if let Ok(t) = m.modified() {
                let t = DateTime::<Utc>::from(t);
                if last.is_none_or(|l| t > l) {
                    last = Some(t);
                }
            }
        }
    }
    MailSummary {
        label: label.to_string(),
        count,
        last: last.map_or_else(|| "—".to_string(), |d| brt(&d)),
        total: backups::human_size(total),
    }
}

fn flash(kind: &str, title: &str, message: &str) -> Option<serde_json::Value> {
    Some(serde_json::json!({"kind": kind, "title": title, "message": message}))
}

#[derive(Deserialize)]
pub struct BackupConfigParams {
    #[serde(default)]
    pub ativo: Option<String>,
    pub modo: String,
    #[serde(default)]
    pub horario: String,
    #[serde(default)]
    pub intervalo_horas: String,
    pub retencao_dias: i64,
}

async fn render(
    v: &TeraView,
    ctx: &AppContext,
    admin: &users::Model,
    aviso: Option<serde_json::Value>,
) -> Result<Response> {
    let dir = backups::dir();
    let config = backup_settings::Model::current(&ctx.db).await.ok();
    let lista = backups::list(&dir).unwrap_or_default();
    let total: u64 = lista.iter().map(|b| b.size).sum();
    let views: Vec<BackupView> = lista
        .iter()
        .map(|b| BackupView {
            name: b.name.clone(),
            when: brt(&b.modified),
            size: backups::human_size(b.size),
            pre_restore: b.pre_restore,
        })
        .collect();
    let root = dir
        .parent()
        .map(FsPath::to_path_buf)
        .unwrap_or_else(|| dir.clone());
    let mail = vec![
        mail_summary(
            "E-mail (volumes do Stalwart e do Roundcube)",
            &root.join("safracafe-mail"),
        ),
        mail_summary("Configuração do Stalwart", &root.join("stalwart-config")),
    ];
    let base = layout_context(ctx, admin, "backups").await?;
    format::render().view(
        v,
        "admin/backups.html",
        merge(
            base,
            serde_json::json!({
                "backups": views,
                "count": views.len(),
                "total_size": backups::human_size(total),
                "dir": dir.display().to_string(),
                "mail": mail,
                "config": config,
                "flash": aviso,
            }),
        ),
    )
}

/// GET /coffee/backups
pub async fn backups_view(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    render(&v, &ctx, &admin, None).await
}

/// POST /coffee/backups/config — salva a config do backup automático (100% pelo painel, nunca fixo no código).
pub async fn save_backup_config(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    Form(p): Form<BackupConfigParams>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    let ativo = p.ativo.as_deref() == Some("on");
    let modo = match p.modo.as_str() {
        backup_settings::MODO_INCREMENTAL => backup_settings::MODO_INCREMENTAL,
        backup_settings::MODO_DIFERENCIAL => backup_settings::MODO_DIFERENCIAL,
        _ => backup_settings::MODO_FULL,
    };
    let intervalo = p.intervalo_horas.trim().parse::<i64>().ok().filter(|h| *h > 0);
    let horario = if intervalo.is_some() {
        None
    } else {
        let h = p.horario.trim();
        (!h.is_empty()).then(|| h.to_string())
    };
    let retencao = p.retencao_dias.max(0);
    let aviso = match backup_settings::Model::save_config(&ctx.db, ativo, modo, horario, intervalo, retencao).await {
        Ok(_) => {
            tracing::info!(operator = admin.id, ativo, modo, "Config de backup automático salva pelo painel");
            admin_audit_log::Model::record(
                &ctx.db,
                admin.id,
                "backup_config",
                None,
                Some(format!("ativo={ativo} modo={modo} retencao_dias={retencao}")),
            )
            .await;
            flash("ok", "Configuração salva", "O agendamento automático foi atualizado.")
        }
        Err(e) => flash("erro", "Não foi possível salvar", &e.to_string()),
    };
    render(&v, &ctx, &admin, aviso).await
}

/// POST /coffee/backups/create
pub async fn create_backup(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    let aviso = match backups::create(&ctx.db, &backups::dir(), "").await {
        Ok(nome) => {
            tracing::info!(
                operator = admin.id,
                backup = nome,
                "Backup do banco criado pelo painel"
            );
            admin_audit_log::Model::record(
                &ctx.db,
                admin.id,
                "backup_create",
                Some(nome.clone()),
                None,
            )
            .await;
            flash("ok", "Backup criado", &nome)
        }
        Err(e) => flash("erro", "Não foi possível criar o backup", &e),
    };
    render(&v, &ctx, &admin, aviso).await
}

/// POST /coffee/backups/delete  (exige `confirmation=APAGAR`)
pub async fn delete_backup(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    Form(p): Form<BackupParams>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if p.confirmation.trim() != "APAGAR" {
        return Ok(Redirect::to("/coffee/backups").into_response());
    }
    let aviso = match backups::delete(&backups::dir(), &p.name) {
        Ok(()) => {
            tracing::warn!(
                operator = admin.id,
                backup = p.name,
                "Backup do banco apagado pelo painel"
            );
            admin_audit_log::Model::record(
                &ctx.db,
                admin.id,
                "backup_delete",
                Some(p.name.clone()),
                None,
            )
            .await;
            flash("ok", "Backup apagado", &p.name)
        }
        Err(e) => flash("erro", "Não foi possível apagar", &e),
    };
    render(&v, &ctx, &admin, aviso).await
}

/// POST /coffee/backups/delete-all  (exige `confirmation=APAGAR`)
/// Apaga TODOS os backups do banco (nunca as cópias `_pre-restore`, guardadas como segurança).
pub async fn delete_all_backups(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    Form(p): Form<ConfirmParams>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if p.confirmation.trim() != "APAGAR" {
        return Ok(Redirect::to("/coffee/backups").into_response());
    }
    let aviso = match backups::delete_all(&backups::dir()) {
        Ok((n, erro)) => {
            tracing::warn!(
                operator = admin.id,
                apagados = n,
                "Todos os backups do banco apagados pelo painel"
            );
            admin_audit_log::Model::record(
                &ctx.db,
                admin.id,
                "backup_delete_all",
                None,
                Some(format!("{n} apagado(s)")),
            )
            .await;
            match erro {
                None => flash(
                    "ok",
                    "Backups apagados",
                    &format!("{n} arquivo(s) apagado(s)."),
                ),
                Some(e) => flash(
                    "erro",
                    "Apagados parcialmente",
                    &format!("{n} apagado(s); falhou em um: {e}"),
                ),
            }
        }
        Err(e) => flash("erro", "Não foi possível apagar", &e),
    };
    render(&v, &ctx, &admin, aviso).await
}

/// Reinicia o app depois de responder (o Docker o sobe de novo). Fora do ambiente de teste.
fn restart_soon(ctx: &AppContext) {
    if ctx.environment == Environment::Test {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        std::process::exit(0);
    });
}

/// POST /coffee/backups/restore  (exige `confirmation=RESTAURAR`)
/// Valida o backup, guarda uma cópia do estado atual (`_pre-restore`), deixa o marcador e reinicia o app; o banco é
/// trocado no boot seguinte, antes de ser aberto, e as exclusões de LGPD são reaplicadas.
pub async fn restore_backup(
    ViewEngine(v): ViewEngine<TeraView>,
    State(ctx): State<AppContext>,
    headers: axum::http::HeaderMap,
    Form(p): Form<BackupParams>,
) -> Result<Response> {
    let Some(admin) = get_authenticated_admin(&ctx, &headers).await else {
        return Ok(Redirect::to("/coffee").into_response());
    };
    if p.confirmation.trim() != "RESTAURAR" {
        return Ok(Redirect::to("/coffee/backups").into_response());
    }
    if !backups::valid_name(&p.name) {
        return render(
            &v,
            &ctx,
            &admin,
            flash("erro", "Backup inválido", "Nome de backup não reconhecido."),
        )
        .await;
    }
    let dir = backups::dir();
    let gz = dir.join(&p.name);
    let Some(dados) = data_dir(&ctx) else {
        return render(
            &v,
            &ctx,
            &admin,
            flash(
                "erro",
                "Sem banco em arquivo",
                "Este ambiente não usa um banco em arquivo.",
            ),
        )
        .await;
    };
    if !gz.exists() {
        return render(
            &v,
            &ctx,
            &admin,
            flash("erro", "Backup não encontrado", &p.name),
        )
        .await;
    }
    // 1) o backup precisa abrir, passar no integrity_check e ser um banco do SafraCafé
    let usuarios = match backups::check(&gz, &dados).await {
        Ok(n) => n,
        Err(e) => {
            return render(
                &v,
                &ctx,
                &admin,
                flash("erro", "Backup recusado: nada foi alterado", &e),
            )
            .await
        }
    };
    // 2) cópia de segurança do estado atual (para desfazer, se preciso)
    let seguranca = match backups::create(&ctx.db, &dir, "_pre-restore").await {
        Ok(n) => n,
        Err(e) => {
            return render(
                &v,
                &ctx,
                &admin,
                flash("erro", "Sem cópia de segurança: nada foi alterado", &e),
            )
            .await
        }
    };
    // 3) marca e reinicia
    if let Err(e) = backups::stage(&dados, &p.name) {
        return render(
            &v,
            &ctx,
            &admin,
            flash(
                "erro",
                "Não foi possível marcar a restauração",
                &e.to_string(),
            ),
        )
        .await;
    }
    tracing::warn!(
        operator = admin.id,
        backup = p.name,
        users = usuarios,
        "Restauração de backup marcada; reiniciando"
    );
    admin_audit_log::Model::record(
        &ctx.db,
        admin.id,
        "backup_restore",
        Some(p.name.clone()),
        Some(format!(
            "{usuarios} usuário(s) no backup; cópia de segurança: {seguranca}"
        )),
    )
    .await;
    restart_soon(&ctx);
    let base = layout_context(&ctx, &admin, "backups").await?;
    format::render().view(
        &v,
        "admin/restoring.html",
        merge(
            base,
            serde_json::json!({"name": p.name, "safety": seguranca, "users": usuarios}),
        ),
    )
}
