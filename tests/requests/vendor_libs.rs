//! Libs de terceiros (htmx, json-enc, Alpine, Chart.js) ficam em `assets/static/vendor` com a versão no nome
//! do arquivo. Antes vinham de CDN por URL SEM versão + hash SRI fixo: quando o Chart.js 4.6.1 saiu
//! (22/10/2026) o hash deixou de bater, o navegador bloqueou o script e o painel travou em "Carregando...".
//! Estes testes impedem a volta desse defeito.

use sha2::{Digest, Sha384};
use std::{fs, path::{Path, PathBuf}};

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

fn htmls(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            htmls(&p, out);
        } else if p.extension().is_some_and(|x| x == "html") {
            out.push(p);
        }
    }
}

/// Valor do atributo `nome="..."` dentro de uma tag.
fn atributo(tag: &str, nome: &str) -> Option<String> {
    let chave = format!("{nome}=\"");
    let ini = tag.find(&chave)? + chave.len();
    let fim = tag[ini..].find('"')?;
    Some(tag[ini..ini + fim].to_string())
}

fn tags_script(html: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut resto = html;
    while let Some(i) = resto.find("<script") {
        let r = &resto[i..];
        let fim = r.find('>').map_or(r.len(), |f| f + 1);
        v.push(r[..fim].to_string());
        resto = &r[fim..];
    }
    v
}

#[test]
fn nenhum_script_de_cdn_tem_hash_fixo_e_os_locais_batem_com_o_arquivo() {
    let mut arquivos = Vec::new();
    htmls(&raiz().join("assets/views"), &mut arquivos);
    let mut locais = 0;
    for f in arquivos {
        let html = fs::read_to_string(&f).unwrap();
        for tag in tags_script(&html) {
            let Some(integrity) = atributo(&tag, "integrity") else { continue };
            let src = atributo(&tag, "src").unwrap_or_default();
            assert!(
                src.starts_with("/static/vendor/"),
                "{}: script com integrity fora de /static/vendor (CDN + hash fixo quebra quando a lib muda): {src}",
                f.display()
            );
            let bytes = fs::read(raiz().join("assets").join(src.trim_start_matches('/'))).unwrap_or_else(|_| panic!("{src} não existe"));
            let esperado = format!("sha384-{}", base64(&Sha384::digest(&bytes)));
            assert_eq!(integrity, esperado, "{src}: o hash do integrity não bate com o arquivo");
            locais += 1;
        }
    }
    assert!(locais >= 4, "esperava as 4 libs locais (htmx, json-enc, alpine, chart.js), achei {locais}");
}

#[test]
fn service_worker_so_lista_libs_que_existem() {
    let sw = fs::read_to_string(raiz().join("assets/static/sw.js")).unwrap();
    for linha in sw.lines() {
        if let Some(i) = linha.find("'/static/vendor/") {
            let caminho = linha[i + 1..].split('\'').next().unwrap();
            assert!(raiz().join("assets").join(caminho.trim_start_matches('/')).exists(), "sw.js lista {caminho}, que não existe");
        }
    }
}
