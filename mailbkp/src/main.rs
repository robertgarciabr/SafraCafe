//! mailbkp — painel separado do SaaS, só pra ver/criar/apagar/restaurar backup do e-mail
//! (Stalwart+Roundcube). Tudo em Rust. Login = conta admin real do Stalwart (validada por
//! IMAP), 2FA próprio (TOTP, mesmo padrão do painel admin do SafraCafe, código separado).
//! Sem Docker socket: os 5 volumes nomeados são montados direto no container (bind normal),
//! backup/apaga/restaura são só operações de arquivo — nunca precisa de root/socket.

use std::collections::HashMap;
use std::fs;
use std::io;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    extract::{Form, State},
    http::StatusCode,
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Router,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use base64::Engine as _;
use flate2::write::GzEncoder;
use flate2::Compression;
use parking_lot::Mutex;
use rand::Rng;
use serde::{Deserialize, Serialize};
use totp_rs::{Algorithm, Builder, Secret};

const IDLE_TIMEOUT_SECS: u64 = 1800; // 30 min, igual ao painel admin do SaaS
const PENDING_2FA_WINDOW_SECS: u64 = 120;
const SESSION_MAX_SECS: u64 = 8 * 3600;
const TOTP_MAX_FAILURES: u8 = 5;
const TOTP_LOCK_SECS: u64 = 15 * 60;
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
    created_at: u64,
    ultima_atividade: u64,
    pending_user: Option<String>,
    pending_since: u64,
}

#[derive(Default)]
struct TotpAttempts {
    failures: u8,
    first_failure_at: u64,
    blocked_until: u64,
}

struct AppState {
    totp: Mutex<TotpStore>,
    sessions: Mutex<HashMap<String, Session>>,
    totp_attempts: Mutex<TotpAttempts>,
    totp_path: PathBuf,
    backup_dir: PathBuf,
    volumes_root: PathBuf,
    allowed_user: String,
    imap_host: String,
    imap_port: u16,
    config: Mutex<BackupSettings>,
    config_path: PathBuf,
}

/// Config do backup automático, 100% editável pelo painel (padrão único de backup do projeto,
/// ver AGENTS.md): ativo, modo, horário fixo OU intervalo em horas, retenção em dias.
#[derive(Clone, Serialize, Deserialize)]
struct BackupSettings {
    #[serde(default)]
    ativo: bool,
    #[serde(default = "modo_padrao")]
    modo: String,
    #[serde(default)]
    horario: Option<String>,
    #[serde(default)]
    intervalo_horas: Option<i64>,
    #[serde(default = "retencao_padrao")]
    retencao_dias: i64,
    #[serde(default)]
    last_run_at: Option<u64>,
}

fn modo_padrao() -> String {
    "full".to_string()
}
fn retencao_padrao() -> i64 {
    14
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            ativo: false,
            modo: modo_padrao(),
            horario: Some("03:15".to_string()),
            intervalo_horas: None,
            retencao_dias: retencao_padrao(),
            last_run_at: None,
        }
    }
}

impl BackupSettings {
    fn devido_agora(&self, agora_ts: u64) -> bool {
        if !self.ativo {
            return false;
        }
        if let Some(horas) = self.intervalo_horas {
            if horas <= 0 {
                return false;
            }
            return self
                .last_run_at
                .is_none_or(|u| agora_ts.saturating_sub(u) >= (horas as u64) * 3600);
        }
        if let Some(hhmm) = &self.horario {
            let partes: Vec<&str> = hhmm.trim().split(':').collect();
            let (Some(h), Some(m)) = (
                partes.first().and_then(|s| s.parse::<u32>().ok()),
                partes.get(1).and_then(|s| s.parse::<u32>().ok()),
            ) else {
                return false;
            };
            let agora_br =
                chrono::Utc::now().with_timezone(&chrono::FixedOffset::west_opt(3 * 3600).unwrap());
            let alvo_hoje = agora_br.date_naive().and_hms_opt(h, m, 0);
            let Some(alvo_hoje) = alvo_hoje else {
                return false;
            };
            let ja_passou = agora_br.naive_local().time() >= alvo_hoje.time();
            if !ja_passou {
                return false;
            }
            return self.last_run_at.is_none_or(|u| {
                let ultimo = chrono::DateTime::<chrono::Utc>::from_timestamp(u as i64, 0)
                    .unwrap_or_default()
                    .with_timezone(&chrono::FixedOffset::west_opt(3 * 3600).unwrap());
                ultimo.date_naive() < agora_br.date_naive()
            });
        }
        false
    }
}

fn carregar_config(path: &Path) -> BackupSettings {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn salvar_config(path: &Path, cfg: &BackupSettings) {
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(path, json);
    }
}

fn agora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn novo_token() -> String {
    let mut rng = rand::thread_rng();
    (0..32)
        .map(|_| format!("{:x}", rng.gen_range(0..16)))
        .collect()
}

fn session_cookie(token: String) -> Cookie<'static> {
    Cookie::build(("mailbkp_session", token))
        .path("/")
        .secure(true)
        .http_only(true)
        .same_site(SameSite::Strict)
        .build()
}

fn totp_blocked(state: &AppState) -> bool {
    let now = agora();
    let mut attempts = state.totp_attempts.lock();
    if attempts.blocked_until > now {
        return true;
    }
    if attempts.blocked_until != 0
        || (attempts.first_failure_at != 0
            && now.saturating_sub(attempts.first_failure_at) > TOTP_LOCK_SECS)
    {
        *attempts = TotpAttempts::default();
    }
    false
}

enum TotpCheck {
    Valid,
    Invalid,
    Blocked,
}

fn check_totp_code(state: &AppState, user: &str, secret: &str, code: &str) -> TotpCheck {
    let now = agora();
    let mut attempts = state.totp_attempts.lock();
    if attempts.blocked_until > now {
        return TotpCheck::Blocked;
    }
    if attempts.blocked_until != 0
        || (attempts.first_failure_at != 0
            && now.saturating_sub(attempts.first_failure_at) > TOTP_LOCK_SECS)
    {
        *attempts = TotpAttempts::default();
    }
    if montar_totp(secret, user)
        .ok()
        .is_some_and(|totp| totp.check_current(code.trim()).is_some())
    {
        *attempts = TotpAttempts::default();
        return TotpCheck::Valid;
    }
    if attempts.first_failure_at == 0
        || now.saturating_sub(attempts.first_failure_at) > TOTP_LOCK_SECS
    {
        *attempts = TotpAttempts {
            first_failure_at: now,
            ..Default::default()
        };
    }
    attempts.failures = attempts.failures.saturating_add(1);
    if attempts.failures >= TOTP_MAX_FAILURES {
        attempts.blocked_until = now + TOTP_LOCK_SECS;
        eprintln!(
            "mailbkp: 2FA bloqueado temporariamente para {user} após {} falhas",
            attempts.failures
        );
        TotpCheck::Blocked
    } else {
        eprintln!(
            "mailbkp: 2FA inválido para {user}; tentativa {}",
            attempts.failures
        );
        TotpCheck::Invalid
    }
}

fn totp_limit_response() -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        html_base(
            r#"<div class="card"><h2>🔐 Acesso temporariamente bloqueado</h2>
<p class="erro">Muitas tentativas de código. Tente novamente em 15 minutos.</p>
<a href="/login" class="btn">Voltar</a></div>"#,
        ),
    )
        .into_response()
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

const SEGREDO_KEYS: [&str; 9] = [
    "secret",
    "password",
    "passwd",
    "token",
    "apikey",
    "api_key",
    "privatekey",
    "private_key",
    "authorization",
];

fn eh_chave_secreta(k: &str) -> bool {
    let k = k.to_ascii_lowercase();
    SEGREDO_KEYS.iter().any(|s| k.contains(s))
}

/// Mascara recursivamente qualquer campo cujo nome pareça segredo (senha, token, chave...).
fn mascarar(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                if eh_chave_secreta(k) && !val.is_null() && val != "" {
                    *val = serde_json::Value::String("***".to_string());
                } else {
                    mascarar(val);
                }
            }
        }
        serde_json::Value::Array(arr) => arr.iter_mut().for_each(mascarar),
        _ => {}
    }
}

/// Exporta uma cópia LEGÍVEL (JSON, gzip) da configuração do Stalwart via JMAP/HTTP, com segredos
/// mascarados (`***`). Chama `https://stalwart:443` direto (mailbkp já está na rede `mailnet`; o host da
/// VM não estava, por isso o script antigo precisava de `docker exec`). A senha só é usada nesta chamada,
/// nunca é salva. Referência de leitura; a restauração real continua sendo o backup dos volumes.
fn exportar_config_stalwart(
    host: &str,
    user: &str,
    senha: &str,
    destino: &Path,
) -> Result<(usize, usize), String> {
    let auth = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{user}:{senha}"))
    );
    let tls = native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .build()
        .map_err(|e| format!("TLS: {e}"))?;
    let agent = ureq::AgentBuilder::new()
        .tls_connector(std::sync::Arc::new(tls))
        .build();
    let base = format!("https://{host}:443");

    let schema: serde_json::Value = agent
        .get(&format!("{base}/api/schema"))
        .set("Authorization", &auth)
        .call()
        .map_err(|e| format!("GET /api/schema: {e}"))?
        .into_json()
        .map_err(|e| format!("JSON /api/schema: {e}"))?;

    let objetos = schema
        .get("objects")
        .and_then(|o| o.as_object())
        .ok_or("schema sem 'objects'")?;
    let mut nomes: Vec<(String, bool)> = objetos
        .iter()
        .filter_map(|(n, o)| {
            if !n.starts_with("x:") || n.contains('/') {
                return None;
            }
            let tipo = o.get("type")?.as_str()?;
            (tipo == "object" || tipo == "singleton").then(|| (n.clone(), tipo == "singleton"))
        })
        .collect();
    nomes.sort();

    let mut resultado = serde_json::Map::new();
    let mut erros = serde_json::Map::new();
    for chunk in nomes.chunks(8) {
        let calls: Vec<serde_json::Value> = chunk
            .iter()
            .map(|(n, singleton)| {
                let ids = if *singleton {
                    serde_json::json!(["singleton"])
                } else {
                    serde_json::Value::Null
                };
                serde_json::json!([format!("{n}/get"), {"accountId": "b", "ids": ids}, n])
            })
            .collect();
        let body = serde_json::json!({
            "using": ["urn:ietf:params:jmap:core", "urn:stalwart:jmap"],
            "methodCalls": calls,
        });
        let resp: serde_json::Value = agent
            .post(&format!("{base}/jmap/"))
            .set("Authorization", &auth)
            .send_json(body)
            .map_err(|e| format!("POST /jmap/: {e}"))?
            .into_json()
            .map_err(|e| format!("JSON /jmap/: {e}"))?;
        let respostas = resp
            .get("methodResponses")
            .and_then(|r| r.as_array())
            .ok_or("jmap sem methodResponses")?;
        for ((nome, _), r) in chunk.iter().zip(respostas.iter()) {
            if r.get(0).and_then(|t| t.as_str()) == Some("error") {
                erros.insert(
                    nome.clone(),
                    r.get(1)
                        .and_then(|e| e.get("type"))
                        .cloned()
                        .unwrap_or_default(),
                );
            } else {
                let mut lista = r
                    .get(1)
                    .and_then(|a| a.get("list"))
                    .cloned()
                    .unwrap_or(serde_json::json!([]));
                mascarar(&mut lista);
                resultado.insert(nome.clone(), lista);
            }
        }
    }

    let doc = serde_json::json!({
        "exportado_em": chrono::Utc::now().to_rfc3339(),
        "aviso": "Segredos, senhas e chaves mascarados (***). Referência de configuração; a restauração completa é o backup dos volumes.",
        "objetos": resultado,
        "nao_lidos": erros,
    });
    if let Some(p) = destino.parent() {
        let _ = fs::create_dir_all(p);
    }
    let arquivo = fs::File::create(destino).map_err(|e| format!("criar arquivo: {e}"))?;
    let mut enc = GzEncoder::new(arquivo, Compression::default());
    serde_json::to_writer_pretty(&mut enc, &doc).map_err(|e| format!("gravar JSON: {e}"))?;
    enc.finish().map_err(|e| format!("finalizar gzip: {e}"))?;
    Ok((resultado.len(), erros.len()))
}

fn sessao_valida(state: &AppState, jar: &CookieJar) -> Option<String> {
    let token = jar.get("mailbkp_session")?.value().to_string();
    let mut sessions = state.sessions.lock();
    let sess = sessions.get_mut(&token)?;
    if !sess.autenticado {
        return None;
    }
    if agora().saturating_sub(sess.ultima_atividade) > IDLE_TIMEOUT_SECS
        || agora().saturating_sub(sess.created_at) > SESSION_MAX_SECS
    {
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
    if totp_blocked(&state) {
        return (jar, totp_limit_response());
    }
    let token = novo_token();
    {
        let mut sessions = state.sessions.lock();
        sessions.insert(
            token.clone(),
            Session {
                autenticado: false,
                created_at: agora(),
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
    let jar = jar.add(session_cookie(token));
    let destino = if ja_verificado {
        "/verify-2fa"
    } else {
        "/setup-2fa"
    };
    (jar, Redirect::to(destino).into_response())
}

fn pegar_pending(state: &AppState, jar: &CookieJar) -> Option<(String, String)> {
    let token = jar.get("mailbkp_session")?.value().to_string();
    let mut sessions = state.sessions.lock();
    let sess = sessions.get(&token)?;
    if sess.autenticado {
        return None;
    }
    if agora().saturating_sub(sess.created_at) > SESSION_MAX_SECS
        || agora().saturating_sub(sess.pending_since) > PENDING_2FA_WINDOW_SECS
    {
        sessions.remove(&token);
        return None;
    }
    let user = sess.pending_user.clone()?;
    Some((token, user))
}

async fn get_setup_2fa(State(state): State<Arc<AppState>>, jar: CookieJar) -> Response {
    let Some((_, user)) = pegar_pending(&state, &jar) else {
        return Redirect::to("/login").into_response();
    };
    let secret_base32 = {
        let mut totp = state.totp.lock();
        if totp.0.get(&user).is_some_and(|r| r.verified) {
            return Redirect::to("/verify-2fa").into_response();
        }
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
        totp.0
            .get(&user)
            .filter(|r| !r.verified)
            .map(|r| r.secret_base32.clone())
    };
    let Some(secret_base32) = secret_base32 else {
        return Redirect::to("/verify-2fa").into_response();
    };
    match check_totp_code(&state, &user, &secret_base32, &form.codigo) {
        TotpCheck::Valid => {}
        TotpCheck::Invalid => return Redirect::to("/setup-2fa").into_response(),
        TotpCheck::Blocked => return totp_limit_response(),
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
        s.pending_user = None;
        s.pending_since = 0;
    }
    Redirect::to("/").into_response()
}

async fn get_verify_2fa(State(state): State<Arc<AppState>>, jar: CookieJar) -> Response {
    let Some((_, user)) = pegar_pending(&state, &jar) else {
        return Redirect::to("/login").into_response();
    };
    if !state.totp.lock().0.get(&user).is_some_and(|r| r.verified) {
        return Redirect::to("/setup-2fa").into_response();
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
        totp.0
            .get(&user)
            .filter(|r| r.verified)
            .map(|r| r.secret_base32.clone())
    };
    let Some(secret_base32) = secret_base32 else {
        return Redirect::to("/setup-2fa").into_response();
    };
    match check_totp_code(&state, &user, &secret_base32, &form.codigo) {
        TotpCheck::Valid => {}
        TotpCheck::Invalid => return Redirect::to("/verify-2fa").into_response(),
        TotpCheck::Blocked => return totp_limit_response(),
    }
    let mut sessions = state.sessions.lock();
    if let Some(s) = sessions.get_mut(&token) {
        s.autenticado = true;
        s.ultima_atividade = agora();
        s.pending_user = None;
        s.pending_since = 0;
    }
    Redirect::to("/").into_response()
}

async fn post_logout(State(state): State<Arc<AppState>>, jar: CookieJar) -> (CookieJar, Redirect) {
    if let Some(c) = jar.get("mailbkp_session") {
        state.sessions.lock().remove(c.value());
    }
    (
        jar.remove(session_cookie(String::new())),
        Redirect::to("/login"),
    )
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
            let nome = e.file_name().to_string_lossy().to_string();
            if volume_do_nome(&nome).is_some() && e.file_type().is_ok_and(|kind| kind.is_file()) {
                if let Ok(meta) = e.metadata() {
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
</td></tr>"#,
                    nome = b.nome,
                    mb = b.tamanho_mb,
                    data = b.data
                )
            })
            .collect()
    };
    let cfg = state.config.lock().clone();
    let checked = if cfg.ativo { "checked" } else { "" };
    let sel = |m: &str| if cfg.modo == m { "selected" } else { "" };
    html_base(&format!(
        r#"<div class="wrap">
<div class="top"><h1 style="color:#34d399">📧 mailbkp</h1>
<form method="POST" action="/logout"><button>Sair</button></form></div>
<form method="POST" action="/config" style="background:#1e293b;padding:1rem;border-radius:8px;margin-bottom:1rem">
<label><input type="checkbox" name="ativo" {checked}> Backup automático ativo</label><br>
Modo: <select name="modo" style="width:auto"><option value="full" {sel_full}>Full</option><option value="incremental" {sel_inc}>Incremental</option><option value="diferencial" {sel_dif}>Diferencial</option></select><br>
Horário fixo (HH:MM, Brasília): <input type="text" name="horario" placeholder="03:15" value="{horario}" style="width:auto"><br>
OU intervalo (horas): <input type="number" name="intervalo_horas" min="1" value="{intervalo}" style="width:auto"><br>
Retenção (dias): <input type="number" name="retencao_dias" min="0" value="{retencao}" style="width:auto"><br>
<button class="btn" type="submit">Salvar configuração</button>
</form>
<form method="POST" action="/criar"><button class="btn">⚡ Criar backup agora (todos os volumes)</button></form>
<form method="POST" action="/exportar-config" style="margin-top:.6rem">
<input type="password" name="senha" placeholder="Senha do admin (confirmar, não fica salva)" required style="width:auto;display:inline-block">
<button class="btn" type="submit">📄 Exportar configuração do Stalwart (mascarada)</button>
</form>
<table><tr><th>Arquivo</th><th>Tamanho</th><th>Data</th><th></th></tr>{linhas}</table>
<p style="color:#fbbf24;font-size:.9rem">Restauração indisponível enquanto os serviços de e-mail estão em uso.</p>
<p style="color:#64748b;font-size:.8rem;margin-top:1.5rem">Agendamento automático 100% pelo formulário acima (nunca fixo no código). Sem Docker socket: tudo aqui é leitura/escrita de arquivo, nunca root.</p>
</div>"#,
        checked = checked,
        sel_full = sel("full"),
        sel_inc = sel("incremental"),
        sel_dif = sel("diferencial"),
        horario = cfg.horario.unwrap_or_default(),
        intervalo = cfg.intervalo_horas.map_or_else(String::new, |h| h.to_string()),
        retencao = cfg.retencao_dias,
    ))
    .into_response()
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
    if sessao_valida(&state, &jar).is_some() && volume_do_nome(&form.nome).is_some() {
        let caminho = state.backup_dir.join(&form.nome);
        if fs::symlink_metadata(&caminho).is_ok_and(|meta| meta.file_type().is_file()) {
            let _ = fs::remove_file(caminho);
        }
    }
    Redirect::to("/")
}

fn volume_do_nome(nome: &str) -> Option<&'static str> {
    for vol in VOLUMES {
        let Some(stamp) = nome.strip_prefix(vol)
            .and_then(|tail| tail.strip_prefix('_'))
            .and_then(|tail| tail.strip_suffix(".tar.gz")) else { continue };
        let Some((date, time)) = stamp.split_once('_') else { continue };
        if date.len() == 8
            && (time.len() == 6 || time.len() == 12)
            && date.bytes().all(|b| b.is_ascii_digit())
            && time.bytes().all(|b| b.is_ascii_digit())
        {
            return Some(vol);
        }
    }
    None
}

fn criar_backup_volume(state: &AppState, vol: &str, ts: &str) -> io::Result<PathBuf> {
    let origem = state.volumes_root.join(vol);
    let destino = state.backup_dir.join(format!("{vol}_{ts}.tar.gz"));
    let temporario = state.backup_dir.join(format!("{vol}_{ts}.{}.partial", novo_token()));
    let resultado = (|| {
        let arquivo = fs::OpenOptions::new().write(true).create_new(true).open(&temporario)?;
        let enc = GzEncoder::new(arquivo, Compression::default());
        let mut tarball = tar::Builder::new(enc);
        tarball.append_dir_all(".", &origem)?;
        let enc = tarball.into_inner()?;
        let arquivo = enc.finish()?;
        arquivo.sync_all()?;
        fs::hard_link(&temporario, &destino)?;
        if let Err(error) = fs::remove_file(&temporario) {
            eprintln!("mailbkp: arquivo final criado, mas temporário não removido {}: {error}", temporario.display());
        }
        Ok(destino)
    })();
    if resultado.is_err() {
        let _ = fs::remove_file(&temporario);
    }
    resultado
}

/// Cria o backup dos 5 volumes e aplica a retenção configurada. Usada pelo botão "criar agora" e
/// pelo agendador automático (mesma rotina, sem docker/root).
fn executar_backup(state: &AppState, retencao_dias: i64) -> io::Result<()> {
    let ts = chrono::Utc::now().format("%Y%m%d_%H%M%S%6f").to_string();
    fs::create_dir_all(&state.backup_dir)?;
    for vol in VOLUMES {
        let origem = state.volumes_root.join(vol);
        if !origem.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("volume ausente: {vol}")));
        }
    }
    let mut criados = Vec::new();
    for vol in VOLUMES {
        match criar_backup_volume(state, vol, &ts) {
            Ok(path) => criados.push(path),
            Err(error) => {
                for path in criados {
                    if let Err(cleanup_error) = fs::remove_file(&path) {
                        eprintln!("mailbkp: falha ao limpar backup incompleto {}: {cleanup_error}", path.display());
                    }
                }
                return Err(error);
            }
        }
    }
    if retencao_dias > 0 {
        let limite = agora().saturating_sub((retencao_dias as u64).saturating_mul(24 * 3600));
        for e in fs::read_dir(&state.backup_dir)? {
            let e = e?;
            let nome = e.file_name().to_string_lossy().to_string();
            if volume_do_nome(&nome).is_none() || !e.file_type()?.is_file() {
                continue;
            }
            let secs = e.metadata()?.modified()?
                .duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(u64::MAX);
            if secs < limite {
                fs::remove_file(e.path())?;
            }
        }
    }
    Ok(())
}

async fn post_criar(State(state): State<Arc<AppState>>, jar: CookieJar) -> Response {
    if sessao_valida(&state, &jar).is_none() {
        return Redirect::to("/login").into_response();
    }
    let retencao = state.config.lock().retencao_dias;
    match executar_backup(&state, retencao) {
        Ok(()) => Redirect::to("/").into_response(),
        Err(error) => {
            eprintln!("mailbkp: falha ao criar backup: {error}");
            (StatusCode::INTERNAL_SERVER_ERROR, "Falha ao criar backup.").into_response()
        }
    }
}

#[derive(Deserialize)]
struct ConfigForm {
    #[serde(default)]
    ativo: Option<String>,
    modo: String,
    #[serde(default)]
    horario: String,
    #[serde(default)]
    intervalo_horas: String,
    retencao_dias: i64,
}

#[derive(Deserialize)]
struct ExportForm {
    senha: String,
}

/// POST /exportar-config — pede a senha de novo (nunca fica salva), chama a API do Stalwart e grava o
/// JSON mascarado em `<backup_dir>/../stalwart-config/`. Retenção fixa de 14 dias.
async fn post_exportar_config(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Form(form): Form<ExportForm>,
) -> Redirect {
    if sessao_valida(&state, &jar).is_none() {
        return Redirect::to("/login");
    }
    if !imap_login_valido(
        &state.imap_host,
        state.imap_port,
        &state.allowed_user,
        &form.senha,
    ) {
        eprintln!("mailbkp: exportar config recusado, senha não confere");
        return Redirect::to("/");
    }
    let dir = state
        .backup_dir
        .parent()
        .map(|p| p.join("stalwart-config"))
        .unwrap_or_else(|| state.backup_dir.join("stalwart-config"));
    let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let destino = dir.join(format!("stalwart-config-{ts}.json.gz"));
    match exportar_config_stalwart(&state.imap_host, &state.allowed_user, &form.senha, &destino) {
        Ok((ok, falhas)) => println!(
            "mailbkp: export config: {ok} tipos lidos, {falhas} sem acesso -> {}",
            destino.display()
        ),
        Err(e) => eprintln!("mailbkp: export config falhou: {e}"),
    }
    if let Ok(entradas) = fs::read_dir(&dir) {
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

async fn post_config(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Form(form): Form<ConfigForm>,
) -> Redirect {
    if sessao_valida(&state, &jar).is_none() {
        return Redirect::to("/login");
    }
    let intervalo = form
        .intervalo_horas
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|h| *h > 0);
    let horario = if intervalo.is_some() {
        None
    } else {
        let h = form.horario.trim();
        (!h.is_empty()).then(|| h.to_string())
    };
    let modo = match form.modo.as_str() {
        "incremental" => "incremental",
        "diferencial" => "diferencial",
        _ => "full",
    }
    .to_string();
    let mut cfg = state.config.lock();
    cfg.ativo = form.ativo.as_deref() == Some("on");
    cfg.modo = modo;
    cfg.horario = horario;
    cfg.intervalo_horas = intervalo;
    cfg.retencao_dias = form.retencao_dias.max(0);
    salvar_config(&state.config_path, &cfg);
    Redirect::to("/")
}

/// Apaga arquivos de log do Stalwart (`.../safracafe_mail_db/logs`) mais velhos que `dias`. Sem root, sem
/// `docker exec`: o volume já está montado direto (mesmo mount do backup). Substitui `prune_stalwart_logs.sh`.
/// GET /qa/relay-count?dominio=... — conta ocorrências de entrega via relay nos logs do Stalwart (já
/// montados, sem docker exec). Protegido pelo mesmo token de QA do app principal (`QA_TOKEN`).
async fn get_qa_relay_count(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    axum::extract::Query(params): axum::extract::Query<HashMap<String, String>>,
) -> Response {
    let esperado = std::env::var("QA_TOKEN").unwrap_or_default();
    if esperado.is_empty()
        || headers.get("x-qa-token").and_then(|v| v.to_str().ok()) != Some(esperado.as_str())
    {
        return axum::http::StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(dominio) = params.get("dominio") else {
        return axum::http::StatusCode::BAD_REQUEST.into_response();
    };
    let dir = state.volumes_root.join("safracafe_mail_db").join("logs");
    let mut total = 0_usize;
    if let Ok(entradas) = fs::read_dir(&dir) {
        for e in entradas.flatten() {
            if let Ok(conteudo) = fs::read_to_string(e.path()) {
                total += conteudo
                    .lines()
                    .filter(|l| l.contains("delivery.delivered") && l.contains(dominio.as_str()))
                    .count();
            }
        }
    }
    axum::Json(serde_json::json!({"count": total})).into_response()
}

fn prune_stalwart_logs(state: &AppState, dias: i64) {
    if dias <= 0 {
        return;
    }
    let dir = state.volumes_root.join("safracafe_mail_db").join("logs");
    let Ok(entradas) = fs::read_dir(&dir) else {
        return;
    };
    let limite = agora().saturating_sub((dias as u64) * 24 * 3600);
    for e in entradas.flatten() {
        let Ok(meta) = e.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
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

/// Agendador do backup automático + poda de log: sem root, sem processo externo, roda dentro do próprio
/// container. A cada 5 minutos lê a config (só editável pelo painel) e, se devida, cria o backup, aplica a
/// retenção e poda os logs do Stalwart com a mesma retenção.
fn spawn_scheduler(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut intervalo = tokio::time::interval(std::time::Duration::from_secs(300));
        loop {
            intervalo.tick().await;
            let (devido, retencao) = {
                let cfg = state.config.lock();
                (cfg.devido_agora(agora()), cfg.retencao_dias)
            };
            prune_stalwart_logs(&state, retencao);
            if !devido {
                continue;
            }
            match executar_backup(&state, retencao) {
                Ok(()) => {
                    let mut cfg = state.config.lock();
                    cfg.last_run_at = Some(agora());
                    salvar_config(&state.config_path, &cfg);
                    println!("mailbkp: backup automático criado (agendador)");
                }
                Err(error) => eprintln!("mailbkp: falha no backup automático: {error}"),
            }
        }
    });
}

async fn post_restaurar(
    State(state): State<Arc<AppState>>,
    jar: CookieJar,
    Form(form): Form<NomeForm>,
) -> Response {
    if sessao_valida(&state, &jar).is_none() {
        return Redirect::to("/login").into_response();
    }
    if volume_do_nome(&form.nome).is_none() {
        return (StatusCode::BAD_REQUEST, "Nome de backup inválido.").into_response();
    }
    (
        StatusCode::CONFLICT,
        "Restauração de volume em uso bloqueada; requer parada coordenada dos serviços.",
    ).into_response()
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
    let backup_dir =
        PathBuf::from(std::env::var("BACKUP_DIR").unwrap_or_else(|_| "/backups".into()));
    let volumes_root =
        PathBuf::from(std::env::var("VOLUMES_ROOT").unwrap_or_else(|_| "/vols".into()));
    let totp_path = PathBuf::from(
        std::env::var("MAILBKP_DB").unwrap_or_else(|_| "/data/mailbkp_totp.json".into()),
    );
    let config_path = PathBuf::from(
        std::env::var("MAILBKP_CONFIG").unwrap_or_else(|_| "/data/backup_settings.json".into()),
    );

    let _ = fs::create_dir_all(&backup_dir);
    if let Some(parent) = totp_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let state = Arc::new(AppState {
        totp: Mutex::new(TotpStore(carregar_totp(&totp_path))),
        sessions: Mutex::new(HashMap::new()),
        totp_attempts: Mutex::new(TotpAttempts::default()),
        totp_path,
        backup_dir,
        volumes_root,
        allowed_user,
        imap_host,
        imap_port,
        config: Mutex::new(carregar_config(&config_path)),
        config_path,
    });
    spawn_scheduler(state.clone());

    let app = Router::new()
        .route("/", get(get_index))
        .route("/login", get(get_login).post(post_login))
        .route("/setup-2fa", get(get_setup_2fa).post(post_setup_2fa))
        .route("/verify-2fa", get(get_verify_2fa).post(post_verify_2fa))
        .route("/logout", post(post_logout))
        .route("/apagar", post(post_apagar))
        .route("/criar", post(post_criar))
        .route("/config", post(post_config))
        .route("/exportar-config", post(post_exportar_config))
        .route("/qa/relay-count", get(get_qa_relay_count))
        .route("/restaurar", post(post_restaurar))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8090").await.unwrap();
    println!("mailbkp ouvindo em 0.0.0.0:8090");
    axum::serve(listener, app).await.unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use flate2::read::GzDecoder;
    use std::io::Read;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("zz-teste-mailbkp-{}", novo_token()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn backup_listing_and_volume_selection_reject_unrelated_names() {
        let dir = TestDir::new();
        fs::write(dir.0.join("zz-teste-notes.txt"), b"notes").unwrap();
        fs::write(dir.0.join("safracafe_mail_db_20260929_123456.tar.gz"), b"archive").unwrap();
        let listed = listar_backups(&dir.0);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].nome, "safracafe_mail_db_20260929_123456.tar.gz");
        assert_eq!(volume_do_nome("safracafe_mail_db_20260929_123456.tar.gz"), Some("safracafe_mail_db"));
        assert_eq!(volume_do_nome("safracafe_mail_db_fake.tar.gz"), None);
    }

    #[tokio::test]
    async fn failed_backup_does_not_report_success() {
        let dir = TestDir::new();
        let blocked_dir = dir.0.join("backup-dir-is-a-file");
        fs::write(&blocked_dir, b"not a directory").unwrap();
        let (mut state, jar, _) = state_with_pending(true);
        let state_mut = Arc::get_mut(&mut state).unwrap();
        state_mut.backup_dir = blocked_dir;
        state_mut.sessions.lock().get_mut("test-session").unwrap().autenticado = true;
        let response = post_criar(State(state), jar).await.into_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn backup_retention_preserves_unrelated_old_files() {
        let dir = TestDir::new();
        let backup_dir = dir.0.join("backups");
        let volumes_root = dir.0.join("volumes");
        fs::create_dir(&backup_dir).unwrap();
        fs::create_dir(&volumes_root).unwrap();
        for volume in VOLUMES {
            let source = volumes_root.join(volume);
            fs::create_dir(&source).unwrap();
            fs::write(source.join("data.txt"), b"backup content").unwrap();
        }
        let unrelated = backup_dir.join("zz-teste-unrelated.txt");
        let file = fs::File::create(&unrelated).unwrap();
        file.set_times(fs::FileTimes::new().set_modified(SystemTime::now() - std::time::Duration::from_secs(3 * 24 * 3600))).unwrap();
        let (mut state, _, _) = state_with_pending(true);
        let state_mut = Arc::get_mut(&mut state).unwrap();
        state_mut.backup_dir = backup_dir;
        state_mut.volumes_root = volumes_root;
        executar_backup(&state, 1).unwrap();
        assert!(unrelated.exists());
        let backups = listar_backups(&state.backup_dir);
        assert_eq!(backups.len(), VOLUMES.len());
        for backup in backups {
            let file = fs::File::open(state.backup_dir.join(backup.nome)).unwrap();
            let mut decoder = GzDecoder::new(file);
            let mut archive_bytes = Vec::new();
            decoder.read_to_end(&mut archive_bytes).unwrap();
            assert!(!archive_bytes.is_empty());
        }
        assert_eq!(fs::read_dir(&state.backup_dir).unwrap().count(), VOLUMES.len() + 1);
    }

    #[tokio::test]
    async fn restore_route_refuses_to_overlay_a_live_volume() {
        let dir = TestDir::new();
        let backup_dir = dir.0.join("backups");
        let volumes_root = dir.0.join("volumes");
        let live_volume = volumes_root.join(VOLUMES[0]);
        fs::create_dir(&backup_dir).unwrap();
        fs::create_dir_all(&live_volume).unwrap();
        fs::write(live_volume.join("current.txt"), b"current data").unwrap();
        let source = dir.0.join("backup-source.txt");
        fs::write(&source, b"archived data").unwrap();
        let name = format!("{}_20260929_123456.tar.gz", VOLUMES[0]);
        let file = fs::File::create(backup_dir.join(&name)).unwrap();
        let enc = GzEncoder::new(file, Compression::default());
        let mut tarball = tar::Builder::new(enc);
        tarball.append_path_with_name(&source, "archived.txt").unwrap();
        let enc = tarball.into_inner().unwrap();
        enc.finish().unwrap();

        let (mut state, jar, _) = state_with_pending(true);
        let state_mut = Arc::get_mut(&mut state).unwrap();
        state_mut.backup_dir = backup_dir;
        state_mut.volumes_root = volumes_root;
        state_mut.sessions.lock().get_mut("test-session").unwrap().autenticado = true;
        let response = post_restaurar(State(state), jar, Form(NomeForm { nome: name })).await.into_response();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(fs::read(live_volume.join("current.txt")).unwrap(), b"current data");
        assert!(!live_volume.join("archived.txt").exists());
    }

    fn state_with_pending(verified: bool) -> (Arc<AppState>, CookieJar, String) {
        let user = "admin@example.test".to_string();
        let token = "test-session".to_string();
        let secret = Secret::generate().to_base32();
        let state = Arc::new(AppState {
            totp: Mutex::new(TotpStore(HashMap::from([(
                user.clone(),
                TotpRecord {
                    secret_base32: secret.clone(),
                    verified,
                },
            )]))),
            sessions: Mutex::new(HashMap::from([(
                token.clone(),
                Session {
                    autenticado: false,
                    created_at: agora(),
                    ultima_atividade: agora(),
                    pending_user: Some(user.clone()),
                    pending_since: agora(),
                },
            )])),
            totp_attempts: Mutex::new(TotpAttempts::default()),
            totp_path: std::env::temp_dir().join(format!("mailbkp-test-{}.json", novo_token())),
            backup_dir: std::env::temp_dir(),
            volumes_root: std::env::temp_dir(),
            allowed_user: user,
            imap_host: String::new(),
            imap_port: 993,
            config: Mutex::new(BackupSettings::default()),
            config_path: std::env::temp_dir().join(format!("mailbkp-config-{}.json", novo_token())),
        });
        (state, CookieJar::new().add(session_cookie(token)), secret)
    }

    #[tokio::test]
    async fn verified_totp_is_never_revealed_or_activated_from_setup() {
        let (state, jar, secret) = state_with_pending(true);
        let response = get_setup_2fa(State(state.clone()), jar.clone()).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()["location"], "/verify-2fa");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(!String::from_utf8_lossy(&body).contains(&secret));

        let code = montar_totp(&secret, "admin@example.test")
            .unwrap()
            .generate_current();
        let response = post_setup_2fa(
            State(state.clone()),
            jar.clone(),
            Form(CodigoForm {
                codigo: code.to_string(),
            }),
        )
        .await;
        assert_eq!(response.headers()["location"], "/verify-2fa");
        assert!(!state.sessions.lock()["test-session"].autenticado);

        let response = post_verify_2fa(
            State(state.clone()),
            jar.clone(),
            Form(CodigoForm {
                codigo: code.to_string(),
            }),
        )
        .await;
        assert_eq!(response.headers()["location"], "/");
        assert!(state.sessions.lock()["test-session"].autenticado);
        assert!(state.sessions.lock()["test-session"].pending_user.is_none());
        assert_eq!(
            get_setup_2fa(State(state.clone()), jar.clone())
                .await
                .headers()["location"],
            "/login"
        );
        assert!(sessao_valida(&state, &jar).is_some());
    }

    #[test]
    fn session_cookie_is_strict_and_absolute_expiry_is_enforced() {
        let cookie = session_cookie("test-session".to_string());
        assert_eq!(cookie.secure(), Some(true));
        assert_eq!(cookie.http_only(), Some(true));
        assert_eq!(cookie.same_site(), Some(SameSite::Strict));
        assert_eq!(cookie.path(), Some("/"));

        let (state, jar, _) = state_with_pending(true);
        let mut sessions = state.sessions.lock();
        let session = sessions.get_mut("test-session").unwrap();
        session.autenticado = true;
        session.created_at = agora() - SESSION_MAX_SECS - 1;
        drop(sessions);
        assert!(sessao_valida(&state, &jar).is_none());
        assert!(!state.sessions.lock().contains_key("test-session"));
    }

    #[tokio::test]
    async fn repeated_wrong_totp_codes_block_verify_and_then_expire() {
        let (state, jar, secret) = state_with_pending(true);
        for attempt in 1..=TOTP_MAX_FAILURES {
            let response = post_verify_2fa(
                State(state.clone()),
                jar.clone(),
                Form(CodigoForm {
                    codigo: "invalid".into(),
                }),
            )
            .await;
            assert_eq!(
                response.status(),
                if attempt == TOTP_MAX_FAILURES {
                    StatusCode::TOO_MANY_REQUESTS
                } else {
                    StatusCode::SEE_OTHER
                }
            );
        }
        let valid = montar_totp(&secret, "admin@example.test")
            .unwrap()
            .generate_current()
            .to_string();
        let response = post_verify_2fa(
            State(state.clone()),
            jar.clone(),
            Form(CodigoForm {
                codigo: valid.clone(),
            }),
        )
        .await;
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(!state.sessions.lock()["test-session"].autenticado);
        state.totp_attempts.lock().blocked_until = agora() - 1;
        let response = post_verify_2fa(
            State(state.clone()),
            jar,
            Form(CodigoForm { codigo: valid }),
        )
        .await;
        assert_eq!(response.headers()["location"], "/");
        assert!(state.sessions.lock()["test-session"].autenticado);
    }

    #[tokio::test]
    async fn setup_totp_uses_the_same_failure_limit() {
        let (state, jar, _) = state_with_pending(false);
        for attempt in 1..=TOTP_MAX_FAILURES {
            let response = post_setup_2fa(
                State(state.clone()),
                jar.clone(),
                Form(CodigoForm {
                    codigo: "invalid".into(),
                }),
            )
            .await;
            assert_eq!(
                response.status(),
                if attempt == TOTP_MAX_FAILURES {
                    StatusCode::TOO_MANY_REQUESTS
                } else {
                    StatusCode::SEE_OTHER
                }
            );
        }
        assert!(!state.sessions.lock()["test-session"].autenticado);
    }

    #[test]
    fn concurrent_bad_totp_codes_cannot_exceed_the_limit() {
        let (state, _, secret) = state_with_pending(true);
        let handles: Vec<_> = (0..20)
            .map(|_| {
                let state = state.clone();
                let secret = secret.clone();
                std::thread::spawn(move || {
                    check_totp_code(&state, "admin@example.test", &secret, "invalid")
                })
            })
            .collect();
        let results: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        assert_eq!(
            results
                .iter()
                .filter(|result| matches!(result, TotpCheck::Invalid))
                .count(),
            4
        );
        assert_eq!(
            results
                .iter()
                .filter(|result| matches!(result, TotpCheck::Blocked))
                .count(),
            16
        );
    }
}
