//! mailbkp — painel separado do SaaS, só pra ver/criar/apagar/restaurar backup do e-mail
//! (Stalwart+Roundcube). Tudo em Rust. Login = conta admin real do Stalwart (validada por
//! IMAP), 2FA próprio (TOTP, mesmo padrão do painel admin do SafraCafe, código separado).
//! Sem Docker socket: os 5 volumes nomeados são montados direto no container (bind normal),
//! backup/apaga/restaura são só operações de arquivo — nunca precisa de root/socket.

use std::collections::HashMap;
use std::fs;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    extract::{Form, State},

    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Router,
};
use axum_extra::extract::cookie::{Cookie, CookieJar};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use parking_lot::Mutex;
use rand::Rng;
use serde::{Deserialize, Serialize};
use tar::Archive;
use totp_rs::{Algorithm, Builder, Secret};

const IDLE_TIMEOUT_SECS: u64 = 1800; // 30 min, igual ao painel admin do SaaS
const PENDING_2FA_WINDOW_SECS: u64 = 120;
const VOLUMES: [&str; 5] = [
    "safracafe_mail_db",
    "safracafe_mail_config",
    "safracafe_mail_data",
    "safracafe_roundcube_db",
    "safracafe_roundcube_config",
];

#[derive(Clone, Serialize, Deserialize)]
struct TotpRecord {
    secret_base32: String,
    verified: bool,
}

#[derive(Default)]
struct TotpStore(HashMap<String, TotpRecord>);

struct Session {
    autenticado: bool,
    ultima_atividade: u64,
    pending_user: Option<String>,
    pending_since: u64,
}

struct AppState {
    totp: Mutex<TotpStore>,
    sessions: Mutex<HashMap<String, Session>>,
    totp_path: PathBuf,
    backup_dir: PathBuf,
    volumes_root: PathBuf,
    allowed_user: String,
    imap_host: String,
    imap_port: u16,
}

fn agora() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn novo_token() -> String {
    let mut rng = rand::thread_rng();
    (0..32).map(|_| format!("{:x}", rng.gen_range(0..16))).collect()
}

fn carregar_totp(path: &Path) -> HashMap<String, TotpRecord> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn salvar_totp(path: &Path, store: &HashMap<String, TotpRecord>) {
    if let Ok(json) = serde_json::to_string_pretty(store) {
        let _ = fs::write(path, json);
    }
}

fn montar_totp(secret_base32: &str, user: &str) -> Result<totp_rs::Totp, String> {
    let secret = Secret::try_from_base32(secret_base32).map_err(|e| format!("{e:?}"))?;
    Builder::new()
        .with_algorithm(Algorithm::SHA1)
        .with_digits(6)
        .with_skew(1)
        .with_step_duration(30)
        .with_secret(secret)
        .with_issuer(Some("mailbkp".to_string()))
        .with_account_name(user.to_string())
        .build()
        .map_err(|e| format!("{e:?}"))
}

/// LEITURA: só valida a senha contra o Stalwart de verdade (IMAP LOGIN), não guarda em lugar nenhum.
fn imap_login_valido(host: &str, port: u16, user: &str, senha: &str) -> bool {
    // Mesmo motivo do Caddyfile.mail (tls_insecure_skip_verify): o certificado interno
    // do Stalwart não é emitido pro nome do serviço Docker "stalwart", só pros domínios
    // públicos. Tráfego fica dentro da rede privada mailnet, mesmo risco já aceito ali.
    let tls = match native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .build()
    {
        Ok(t) => t,
        Err(e) => {
            eprintln!("mailbkp: TLS builder falhou: {e}");
            return false;
        }
    };
    let client = match imap::connect((host, port), host, &tls) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("mailbkp: conexão IMAP falhou ({host}:{port}): {e}");
            return false;
        }
    };
    match client.login(user, senha) {
        Ok(mut sess) => {
            let _ = sess.logout();
            true
        }
        Err((e, _)) => {
            eprintln!("mailbkp: LOGIN IMAP recusado pro usuário {user}: {e}");
            false
        }
    }
}

fn sessao_valida(state: &AppState, jar: &CookieJar) -> Option<String> {
    let token = jar.get("mailbkp_session")?.value().to_string();
    let mut sessions = state.sessions.lock();
    let sess = sessions.get_mut(&token)?;
    if !sess.autenticado {
        return None;
    }
    if agora() - sess.ultima_atividade > IDLE_TIMEOUT_SECS {
        sessions.remove(&token);
        return None;
    }
    sess.ultima_atividade = agora();
    Some(token)
}

fn html_base(corpo: &str) -> Html<String> {
    Html(format!(
        r#"<!doctype html><html lang="pt-BR"><head><meta charset="utf-8">
<title>mailbkp</title>
<style>
body{{font-family:system-ui,sans-serif;background:#0f172a;color:#e2e8f0;margin:0}}
.wrap{{max-width:720px;margin:0 auto;padding:2rem}}
.card{{background:#1e293b;padding:2rem;border-radius:12px;max-width:360px;margin:4rem auto;text-align:center}}
input{{width:100%;padding:.6rem;margin:.4rem 0;border-radius:6px;border:1px solid #334155;
background:#0f172a;color:#fff;box-sizing:border-box}}
input.codigo{{text-align:center;font-size:1.4rem;letter-spacing:.2em}}
button,.btn{{background:#0f6b3f;color:#fff;border:0;border-radius:6px;padding:.5rem .9rem;
cursor:pointer;font-weight:700;text-decoration:none;display:inline-block;font-size:.9rem}}
.btn-apagar{{background:#b91c1c}}
.btn-restaurar{{background:#0369a1}}
.erro{{color:#fca5a5;font-size:.9rem}}
.msg{{background:#134e2c;padding:.6rem 1rem;border-radius:8px;margin:1rem 0;font-size:.9rem}}
table{{width:100%;border-collapse:collapse;margin-top:1rem}}
th,td{{text-align:left;padding:.5rem .6rem;border-bottom:1px solid #334155;font-size:.85rem}}
th{{color:#94a3b8;font-weight:600}}
.top{{display:flex;justify-content:space-between;align-items:center}}
form.inline{{display:inline}}
img.qr{{background:#fff;padding:8px;border-radius:8px}}
</style></head><body>{corpo}</body></html>"#
    ))
}

async fn get_login() -> Html<String> {
    html_base(
        r#"<div class="card"><h2>📧 mailbkp</h2>
<p style="font-size:.85rem;color:#94a3b8">Login com a conta admin do Stalwart</p>
<form method="POST" action="/login" autocomplete="off">
<input type="email" name="user" placeholder="admin@ronaldohomeserver.com" required autofocus>
<input type="password" name="senha" placeholder="Senha" required data-1p-ignore data-lpignore="true">
<button type="submit" style="width:100%">Entrar</button>
</form></div>"#,
    )
}

#[derive(Deserialize)]
struct LoginForm {
    user: String,
    senha: String,
}

async fn post_login(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Form(form): Form<LoginForm>,
) -> (CookieJar, Response) {
    let user = form.user.trim().to_string();
    if user != state.allowed_user
        || !imap_login_valido(&state.imap_host, state.imap_port, &user, &form.senha)
    {
        return (
            jar,
            html_base(
                r#"<div class="card"><h2>📧 mailbkp</h2><p class="erro">Credenciais inválidas.</p>
<a href="/login" class="btn">Voltar</a></div>"#,
            )
            .into_response(),
        );
    }
    let token = novo_token();
    {
        let mut sessions = state.sessions.lock();
        sessions.insert(
            token.clone(),
            Session {
                autenticado: false,
                ultima_atividade: agora(),
                pending_user: Some(user.clone()),
                pending_since: agora(),
            },
        );
    }
    let ja_verificado = {
        let totp = state.totp.lock();
        totp.0.get(&user).map(|r| r.verified).unwrap_or(false)
    };
    let jar = jar.add(Cookie::new("mailbkp_session", token));
    let destino = if ja_verificado { "/verify-2fa" } else { "/setup-2fa" };
    (jar, Redirect::to(destino).into_response())
}

fn pegar_pending(state: &AppState, jar: &CookieJar) -> Option<(String, String)> {
    let token = jar.get("mailbkp_session")?.value().to_string();
    let sessions = state.sessions.lock();
    let sess = sessions.get(&token)?;
    let user = sess.pending_user.clone()?;
    if agora() - sess.pending_since > PENDING_2FA_WINDOW_SECS {
        return None;
    }
    Some((token, user))
}

async fn get_setup_2fa(State(state): State<Arc<AppState>>, jar: CookieJar) -> Response {
    let Some((_, user)) = pegar_pending(&state, &jar) else {
        return Redirect::to("/login").into_response();
    };
    let secret_base32 = {
        let mut totp = state.totp.lock();
        let entry = totp.0.entry(user.clone()).or_insert_with(|| TotpRecord {
            secret_base32: Secret::generate().to_base32(),
            verified: false,
        });
        let s = entry.secret_base32.clone();
        salvar_totp(&state.totp_path, &totp.0);
        s
    };
    let qr_base64 = montar_totp(&secret_base32, &user)
        .ok()
        .and_then(|t| t.to_qr_base64().ok())
        .unwrap_or_default();
    html_base(&format!(
        r#"<div class="card"><h2>🔐 Primeira vez: configure o 2FA</h2>
<p style="font-size:.8rem;color:#94a3b8">Escaneie no Microsoft Authenticator</p>
<img class="qr" src="data:image/png;base64,{qr_base64}" width="180" height="180">
<code style="font-size:.65rem;word-break:break-all;color:#94a3b8">{secret_base32}</code>
<form method="POST" action="/setup-2fa">
<input class="codigo" name="codigo" maxlength="6" inputmode="numeric" placeholder="000000" required autofocus
 autocomplete="off" data-1p-ignore data-lpignore="true">
<button type="submit" style="width:100%">Confirmar e ativar</button>
</form></div>"#
    ))
    .into_response()
}

#[derive(Deserialize)]
struct CodigoForm {
    codigo: String,
}

async fn post_setup_2fa(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Form(form): Form<CodigoForm>,
) -> Response {
    let Some((token, user)) = pegar_pending(&state, &jar) else {
        return Redirect::to("/login").into_response();
    };
    let secret_base32 = {
        let totp = state.totp.lock();
        totp.0.get(&user).map(|r| r.secret_base32.clone())
    };
    let Some(secret_base32) = secret_base32 else {
        return Redirect::to("/login").into_response();
    };
    let ok = montar_totp(&secret_base32, &user)
        .ok()
        .map(|t| t.check_current(form.codigo.trim()).is_some())
        .unwrap_or(false);
    if !ok {
        return Redirect::to("/setup-2fa").into_response();
    }
    {
        let mut totp = state.totp.lock();
        if let Some(r) = totp.0.get_mut(&user) {
            r.verified = true;
        }
        salvar_totp(&state.totp_path, &totp.0);
    }
    let mut sessions = state.sessions.lock();
    if let Some(s) = sessions.get_mut(&token) {
        s.autenticado = true;
        s.ultima_atividade = agora();
    }
    Redirect::to("/").into_response()
}

async fn get_verify_2fa(State(state): State<Arc<AppState>>, jar: CookieJar) -> Response {
    if pegar_pending(&state, &jar).is_none() {
        return Redirect::to("/login").into_response();
    }
    html_base(
        r#"<div class="card"><h2>🔐 Código do Authenticator</h2>
<form method="POST" action="/verify-2fa">
<input class="codigo" name="codigo" maxlength="6" inputmode="numeric" placeholder="000000" required autofocus
 autocomplete="off" data-1p-ignore data-lpignore="true">
<button type="submit" style="width:100%">Validar</button>
</form></div>"#,
    )
    .into_response()
}

async fn post_verify_2fa(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Form(form): Form<CodigoForm>,
) -> Response {
    let Some((token, user)) = pegar_pending(&state, &jar) else {
        return Redirect::to("/login").into_response();
    };
    let secret_base32 = {
        let totp = state.totp.lock();
        totp.0.get(&user).map(|r| r.secret_base32.clone())
    };
    let ok = secret_base32
        .and_then(|s| montar_totp(&s, &user).ok())
        .map(|t| t.check_current(form.codigo.trim()).is_some())
        .unwrap_or(false);
    if !ok {
        return Redirect::to("/verify-2fa").into_response();
    }
    let mut sessions = state.sessions.lock();
    if let Some(s) = sessions.get_mut(&token) {
        s.autenticado = true;
        s.ultima_atividade = agora();
    }
    Redirect::to("/").into_response()
}

async fn post_logout(State(state): State<Arc<AppState>>, jar: CookieJar) -> (CookieJar, Redirect) {
    if let Some(c) = jar.get("mailbkp_session") {
        state.sessions.lock().remove(c.value());
    }
    (jar.remove(Cookie::from("mailbkp_session")), Redirect::to("/login"))
}

struct ArquivoBackup {
    nome: String,
    tamanho_mb: f64,
    data: String,
}

fn listar_backups(dir: &Path) -> Vec<ArquivoBackup> {
    let mut itens = vec![];
    if let Ok(entradas) = fs::read_dir(dir) {
        for e in entradas.flatten() {
            let path = e.path();
            if path.is_file() {
                if let Ok(meta) = e.metadata() {
                    let nome = e.file_name().to_string_lossy().to_string();
                    let secs = meta
                        .modified()
                        .ok()
                        .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    itens.push(ArquivoBackup {
                        nome,
                        tamanho_mb: (meta.len() as f64) / (1024.0 * 1024.0),
                        data: chrono::DateTime::from_timestamp(secs as i64, 0)
                            .map(|d| d.format("%d/%m/%Y %H:%M UTC").to_string())
                            .unwrap_or_default(),
                    });
                }
            }
        }
    }
    itens.sort_by(|a, b| b.nome.cmp(&a.nome));
    itens
}

async fn get_index(State(state): State<Arc<AppState>>, jar: CookieJar) -> Response {
    if sessao_valida(&state, &jar).is_none() {
        return Redirect::to("/login").into_response();
    }
    let backups = listar_backups(&state.backup_dir);
    let linhas: String = if backups.is_empty() {
        "<tr><td colspan=\"4\">Nenhum backup encontrado.</td></tr>".to_string()
    } else {
        backups
            .iter()
            .map(|b| {
                format!(
                    r#"<tr><td>{nome}</td><td>{mb:.2} MB</td><td>{data}</td><td>
<form class="inline" method="POST" action="/apagar" onsubmit="return confirm('Apagar {nome}?')">
<input type="hidden" name="nome" value="{nome}"><button class="btn btn-apagar">Apagar</button></form>
<form class="inline" method="POST" action="/restaurar" onsubmit="return confirm('Restaurar {nome}? Isso sobrescreve o volume atual.')">
<input type="hidden" name="nome" value="{nome}"><button class="btn btn-restaurar">Restaurar</button></form>
</td></tr>"#,
                    nome = b.nome,
                    mb = b.tamanho_mb,
                    data = b.data
                )
            })
            .collect()
    };
    html_base(&format!(
        r#"<div class="wrap">
<div class="top"><h1 style="color:#34d399">📧 mailbkp</h1>
<form method="POST" action="/logout"><button>Sair</button></form></div>
<form method="POST" action="/criar"><button class="btn">⚡ Criar backup agora (todos os volumes)</button></form>
<table><tr><th>Arquivo</th><th>Tamanho</th><th>Data</th><th></th></tr>{linhas}</table>
<p style="color:#64748b;font-size:.8rem;margin-top:1.5rem">Rotina automática diária às 03:15 (retenção 14 dias) continua rodando sozinha; este painel é só pra ação manual. Sem Docker socket: tudo aqui é leitura/escrita de arquivo, nunca root.</p>
</div>"#
    ))
    .into_response()
}

fn nome_seguro(nome: &str) -> bool {
    !nome.is_empty()
        && nome.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
        && !nome.starts_with('.')
}

#[derive(Deserialize)]
struct NomeForm {
    nome: String,
}

async fn post_apagar(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Form(form): Form<NomeForm>,
) -> Redirect {
    if sessao_valida(&state, &jar).is_some() && nome_seguro(&form.nome) {
        let caminho = state.backup_dir.join(&form.nome);
        if caminho.is_file() {
            let _ = fs::remove_file(caminho);
        }
    }
    Redirect::to("/")
}

fn volume_do_nome(nome: &str) -> Option<&'static str> {
    VOLUMES.iter().copied().find(|v| nome.starts_with(v))
}

async fn post_criar(State(state): State<Arc<AppState>>, jar: CookieJar) -> Redirect {
    if sessao_valida(&state, &jar).is_none() {
        return Redirect::to("/login");
    }
    let ts = chrono::Utc::now().format("%Y%m%d_%H%M%S").to_string();
    let _ = fs::create_dir_all(&state.backup_dir);
    for vol in VOLUMES {
        let origem = state.volumes_root.join(vol);
        if !origem.is_dir() {
            continue;
        }
        let destino = state.backup_dir.join(format!("{vol}_{ts}.tar.gz"));
        if let Ok(arquivo) = fs::File::create(&destino) {
            let enc = GzEncoder::new(arquivo, Compression::default());
            let mut tarball = tar::Builder::new(enc);
            let _ = tarball.append_dir_all(".", &origem);
            let _ = tarball.finish();
        }
    }
    // retenção 14 dias, mesma politica do script automatico
    if let Ok(entradas) = fs::read_dir(&state.backup_dir) {
        let limite = agora().saturating_sub(14 * 24 * 3600);
        for e in entradas.flatten() {
            if let Ok(meta) = e.metadata() {
                let secs = meta
                    .modified()
                    .ok()
                    .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(u64::MAX);
                if secs < limite {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
    }
    Redirect::to("/")
}

async fn post_restaurar(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Form(form): Form<NomeForm>,
) -> Redirect {
    if sessao_valida(&state, &jar).is_none() || !nome_seguro(&form.nome) {
        return Redirect::to("/login");
    }
    let Some(vol) = volume_do_nome(&form.nome) else {
        return Redirect::to("/");
    };
    let caminho = state.backup_dir.join(&form.nome);
    let destino = state.volumes_root.join(vol);
    if caminho.is_file() && destino.is_dir() {
        if let Ok(arquivo) = fs::File::open(&caminho) {
            let dec = GzDecoder::new(arquivo);
            let mut archive = Archive::new(dec);
            let _ = archive.unpack(&destino);
        }
    }
    Redirect::to("/")
}

#[tokio::main]
async fn main() {
    let allowed_user = std::env::var("STALWART_ADMIN_USER")
        .unwrap_or_else(|_| "admin@ronaldohomeserver.com".to_string());
    let imap_host = std::env::var("STALWART_IMAP_HOST").unwrap_or_else(|_| "stalwart".to_string());
    let imap_port: u16 = std::env::var("STALWART_IMAP_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(993);
    let backup_dir = PathBuf::from(std::env::var("BACKUP_DIR").unwrap_or_else(|_| "/backups".into()));
    let volumes_root =
        PathBuf::from(std::env::var("VOLUMES_ROOT").unwrap_or_else(|_| "/vols".into()));
    let totp_path =
        PathBuf::from(std::env::var("MAILBKP_DB").unwrap_or_else(|_| "/data/mailbkp_totp.json".into()));

    let _ = fs::create_dir_all(&backup_dir);
    if let Some(parent) = totp_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let state = Arc::new(AppState {
        totp: Mutex::new(TotpStore(carregar_totp(&totp_path))),
        sessions: Mutex::new(HashMap::new()),
        totp_path,
        backup_dir,
        volumes_root,
        allowed_user,
        imap_host,
        imap_port,
    });

    let app = Router::new()
        .route("/", get(get_index))
        .route("/login", get(get_login).post(post_login))
        .route("/setup-2fa", get(get_setup_2fa).post(post_setup_2fa))
        .route("/verify-2fa", get(get_verify_2fa).post(post_verify_2fa))
        .route("/logout", post(post_logout))
        .route("/apagar", post(post_apagar))
        .route("/criar", post(post_criar))
        .route("/restaurar", post(post_restaurar))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8090").await.unwrap();
    println!("mailbkp ouvindo em 0.0.0.0:8090");
    axum::serve(listener, app).await.unwrap();
}
