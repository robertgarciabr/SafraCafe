//! Spider/crawler: navega pelas páginas públicas do SaaS a partir de um
//! conjunto de seeds, seguindo todo `href="/..."` interno encontrado no HTML,
//! e falha se qualquer página alcançável retornar 5xx (bug real de template
//! ou de rota) ou 404 (link morto). 401/redirect são aceitáveis — só
//! significam que a página exige login, não que está quebrada.

use loco_rs::testing::prelude::*;
use loco_rs::TestServer;
use regex::Regex;
use safracafe::app::App;
use std::collections::{HashSet, VecDeque};

/// Páginas conhecidas como "exige autenticação" — um GET nelas retornando
/// 401/redirect é esperado e não deve contar como link quebrado.
fn is_expected_auth_wall(path: &str) -> bool {
    path.starts_with("/api/")
        || path.starts_with("/coffee")
        || path == "/farms"
        || path == "/farms/new"
        || path == "/plots"
        || path == "/plots/new"
        || path == "/harvests"
        || path == "/harvests/new"
        || path == "/costs"
        || path == "/costs/new"
        || path == "/pickings"
        || path == "/sales"
        || path == "/reports"
        || path == "/agronomy"
        || path == "/traces"
}

fn extract_internal_links(html: &str) -> Vec<String> {
    let re = Regex::new(r##"href="(/[^"#?]*)""##).unwrap();
    re.captures_iter(html)
        .map(|c| c[1].to_string())
        .filter(|href| !href.starts_with("//"))
        .collect()
}

#[tokio::test]
#[serial_test::serial]
async fn crawl_public_pages_finds_no_dead_links_or_server_errors() {
    request::<App, _, _>(|request: TestServer, _ctx| async move {
        let seeds = ["/", "/login", "/register", "/privacidade"];

        let mut visited: HashSet<String> = HashSet::new();
        let mut queue: VecDeque<String> = seeds.iter().map(|s| s.to_string()).collect();
        let mut broken_links: Vec<(String, u16)> = Vec::new();
        let mut server_errors: Vec<(String, u16)> = Vec::new();
        let mut pages_crawled = 0usize;

        while let Some(path) = queue.pop_front() {
            if visited.contains(&path) {
                continue;
            }
            visited.insert(path.clone());

            let res = request.get(&path).await;
            let status = res.status_code().as_u16();

            if status >= 500 {
                server_errors.push((path.clone(), status));
                continue;
            }

            if status == 404 {
                broken_links.push((path.clone(), status));
                continue;
            }

            if status == 401 || status == 403 || (300..400).contains(&status) {
                // Parede de autenticação/redirect esperada — não segue links
                // dessa página (provavelmente não é HTML de verdade).
                continue;
            }

            pages_crawled += 1;
            let body = res.text();

            for link in extract_internal_links(&body) {
                let clean = link.split('#').next().unwrap_or(&link).to_string();
                if clean.is_empty() || visited.contains(&clean) || is_expected_auth_wall(&clean) {
                    continue;
                }
                queue.push_back(clean);
            }
        }

        assert!(
            pages_crawled >= seeds.len(),
            "Deveria ter rastreado pelo menos as {} páginas-semente, rastreou {}",
            seeds.len(),
            pages_crawled
        );

        assert!(
            server_errors.is_empty(),
            "Crawler encontrou erro de servidor (5xx) em: {:?}",
            server_errors
        );

        assert!(
            broken_links.is_empty(),
            "Crawler encontrou link morto (404) em: {:?}",
            broken_links
        );
    })
    .await;
}
