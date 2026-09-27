//! Filtros da trilha de auditoria: data única, intervalo de datas, usuário (admin ou alvo) e tipo de ação,
//! todos aplicados no backend (a consulta ao banco), não só escondidos na tela.

use axum::http::{header, HeaderValue};
use loco_rs::testing::prelude::*;
use safracafe::{
    app::App,
    models::{_entities::admin_audit_log, users},
};
use chrono::TimeZone;
use sea_orm::{ActiveModelTrait, ActiveValue::Set, IntoActiveModel};
use serde_json::json;

async fn master(
    req: &loco_rs::TestServer,
    ctx: &loco_rs::app::AppContext,
) -> (users::Model, HeaderValue) {
    req.post("/api/auth/register")
        .json(&json!({"name": "Admin Auditoria", "email": "admin-auditoria@test.com", "password": "CorrectPassword123"}))
        .await;
    let user = users::Model::find_by_email(&ctx.db, "admin-auditoria@test.com").await.unwrap();
    let mut active = user.into_active_model();
    active.role = Set(users::ROLE_MASTER.to_string());
    active.approval_status = Set(users::STATUS_APPROVED.to_string());
    let admin = active.update(&ctx.db).await.unwrap();
    let jwt = ctx.config.get_jwt_config().unwrap();
    let token = loco_rs::auth::jwt::JWT::new(&jwt.secret)
        .generate_token(3600, admin.pid.to_string(), serde_json::Map::new())
        .unwrap();
    (admin, HeaderValue::from_str(&format!("coffee_auth_session={token}")).unwrap())
}

/// Grava uma linha de auditoria com a data que quiser (o `record` normal sempre usa "agora").
async fn grava_em(
    ctx: &loco_rs::app::AppContext,
    admin_id: i64,
    action: &str,
    target: Option<&str>,
    when: chrono::DateTime<chrono::Utc>,
) {
    let row = admin_audit_log::ActiveModel {
        created_at: Set(when.into()),
        updated_at: Set(when.into()),
        admin_id: Set(admin_id),
        action: Set(action.to_string()),
        target: Set(target.map(str::to_string)),
        detail: Set(None),
        ..Default::default()
    };
    row.insert(&ctx.db).await.unwrap();
}

async fn produtor(req: &loco_rs::TestServer, ctx: &loco_rs::app::AppContext, nome: &str, email: &str) -> i64 {
    req.post("/api/auth/register")
        .json(&json!({"name": nome, "email": email, "password": "CorrectPassword123"}))
        .await;
    users::Model::find_by_email(&ctx.db, email).await.unwrap().id
}

#[tokio::test]
#[serial_test::serial]
async fn filters_by_single_date_and_by_action_type() {
    request::<App, _, _>(|req, ctx| async move {
        let (admin, cookie) = master(&req, &ctx).await;
        let br = chrono::FixedOffset::west_opt(3 * 3600).unwrap();
        let hoje = br.from_utc_datetime(&chrono::Utc::now().naive_utc()).date_naive();
        let ontem = hoje - chrono::Duration::days(1);
        let hoje_meio_dia = br.from_local_datetime(&hoje.and_hms_opt(12, 0, 0).unwrap()).unwrap().with_timezone(&chrono::Utc);
        let ontem_meio_dia = br.from_local_datetime(&ontem.and_hms_opt(12, 0, 0).unwrap()).unwrap().with_timezone(&chrono::Utc);

        grava_em(&ctx, admin.id, "suspend", Some("usuário #1"), hoje_meio_dia).await;
        grava_em(&ctx, admin.id, "unlock", Some("usuário #1"), hoje_meio_dia).await;
        grava_em(&ctx, admin.id, "suspend", Some("usuário #2"), ontem_meio_dia).await;

        let html = |q: &str| {
            let req = &req;
            let cookie = cookie.clone();
            let url = format!("/coffee/audit{q}");
            async move { req.get(&url).add_header(header::COOKIE, cookie).await.text() }
        };

        let hoje_str = hoje.format("%Y-%m-%d").to_string();
        let so_hoje = html(&format!("?date={hoje_str}")).await;
        assert!(so_hoje.contains("2 resultado"), "esperava 2: {so_hoje}");

        let ontem_str = ontem.format("%Y-%m-%d").to_string();
        let so_ontem = html(&format!("?date={ontem_str}")).await;
        assert!(so_ontem.contains("1 resultado"));

        let so_suspend = html("?action=suspend").await;
        assert!(so_suspend.contains("2 resultado"), "esperava 2 suspend: {so_suspend}");
        let so_unlock = html("?action=unlock").await;
        assert!(so_unlock.contains("1 resultado"));
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn filters_by_date_range() {
    request::<App, _, _>(|req, ctx| async move {
        let (admin, cookie) = master(&req, &ctx).await;
        let base = chrono::Utc::now() - chrono::Duration::days(10);
        for i in 0..5 {
            grava_em(&ctx, admin.id, "unlock", None, base + chrono::Duration::days(i)).await;
        }
        let br = chrono::FixedOffset::west_opt(3 * 3600).unwrap();
        let de = br.from_utc_datetime(&(base + chrono::Duration::days(1)).naive_utc()).date_naive();
        let ate = br.from_utc_datetime(&(base + chrono::Duration::days(3)).naive_utc()).date_naive();

        let res = req
            .get(&format!("/coffee/audit?date_from={}&date_to={}", de.format("%Y-%m-%d"), ate.format("%Y-%m-%d")))
            .add_header(header::COOKIE, cookie)
            .await
            .text();
        assert!(res.contains("3 resultado"), "intervalo de 3 dias deveria trazer 3: {res}");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn filters_by_the_admin_who_acted_and_by_the_target_user() {
    request::<App, _, _>(|req, ctx| async move {
        let (admin, cookie) = master(&req, &ctx).await;
        let alvo = produtor(&req, &ctx, "Fulana da Silva", "fulana-audit@test.com").await;
        let outro = produtor(&req, &ctx, "Outro Qualquer", "outro-audit@test.com").await;
        let agora = chrono::Utc::now();
        grava_em(&ctx, admin.id, "suspend", Some(&format!("usuário #{alvo}")), agora).await;
        grava_em(&ctx, admin.id, "unlock", Some(&format!("usuário #{outro}")), agora).await;

        let html = |q: &str| {
            let req = &req;
            let cookie = cookie.clone();
            let url = format!("/coffee/audit{q}");
            async move { req.get(&url).add_header(header::COOKIE, cookie).await.text() }
        };

        let por_nome = html("?user=fulana").await;
        assert!(por_nome.contains("1 resultado") && por_nome.contains("Fulana da Silva"), "{por_nome}");
        let por_email = html("?user=outro-audit%40test.com").await;
        assert!(por_email.contains("1 resultado") && por_email.contains("Outro Qualquer"), "{por_email}");
        let por_admin = html("?user=admin+auditoria").await;
        assert!(por_admin.contains("2 resultado"), "busca pelo nome do admin deveria achar as 2: {por_admin}");
        let sem_ninguem = html("?user=ninguem-com-este-nome").await;
        assert!(sem_ninguem.contains("Nenhuma ação encontrada"));
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn filters_combine_and_pagination_works() {
    request::<App, _, _>(|req, ctx| async move {
        let (admin, cookie) = master(&req, &ctx).await;
        let agora = chrono::Utc::now();
        for _ in 0..120 {
            grava_em(&ctx, admin.id, "unlock", None, agora).await;
        }
        grava_em(&ctx, admin.id, "suspend", None, agora).await;

        // combinação: tipo que não existe nessa data não traz nada
        let vazio = req
            .get(&format!("/coffee/audit?action=suspend&date={}", (agora + chrono::Duration::days(30)).format("%Y-%m-%d")))
            .add_header(header::COOKIE, cookie.clone())
            .await
            .text();
        assert!(vazio.contains("Nenhuma ação encontrada"));

        let pag1 = req.get("/coffee/audit?action=unlock").add_header(header::COOKIE, cookie.clone()).await.text();
        assert!(pag1.contains("120 resultado"));
        assert!(pag1.contains("Página 1 de 2"));
        assert!(pag1.contains("Próxima") && !pag1.contains("Anterior"));

        let pag2 = req.get("/coffee/audit?action=unlock&page=2").add_header(header::COOKIE, cookie).await.text();
        assert!(pag2.contains("Página 2 de 2"));
        assert!(pag2.contains("Anterior") && !pag2.contains("Próxima"));
    })
    .await;
}
