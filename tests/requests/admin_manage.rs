//! Painel `/coffee`: excluir de vez um usuário (com os dados dele) e limpar o log do honeypot. Ambas as ações
//! exigem sessão de admin e a palavra de confirmação (o backend confere, não só a tela); a conta mestre é protegida.

use axum::http::{header, HeaderValue};
use loco_rs::testing::prelude::*;
use safracafe::{
    app::App,
    models::{
        _entities::{admin_access_attempts, farms},
        users,
    },
};
use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel, PaginatorTrait, Set};
use serde_json::{json, Value};

use super::prepare_data;

/// Cria um admin mestre e devolve (usuário, cookie de sessão do painel).
async fn master(
    req: &loco_rs::TestServer,
    ctx: &loco_rs::app::AppContext,
) -> (users::Model, HeaderValue) {
    req.post("/api/auth/register")
        .json(&json!({"name": "Admin Gestao", "email": "admin-gestao@test.com", "password": "CorrectPassword123"}))
        .await;
    let user = users::Model::find_by_email(&ctx.db, "admin-gestao@test.com").await.unwrap();
    let mut active = user.into_active_model();
    active.role = Set(users::ROLE_MASTER.to_string());
    active.approval_status = Set(users::STATUS_APPROVED.to_string());
    let admin = active.update(&ctx.db).await.unwrap();

    let token = super::admin_session_token(ctx, &admin).await;
    let cookie = HeaderValue::from_str(&format!("coffee_auth_session={token}")).unwrap();
    (admin, cookie)
}

async fn attempts_count(ctx: &loco_rs::app::AppContext) -> u64 {
    admin_access_attempts::Entity::find().count(&ctx.db).await.unwrap()
}

async fn user_exists(ctx: &loco_rs::app::AppContext, id: i64) -> bool {
    users::Entity::find_by_id(id).one(&ctx.db).await.unwrap().is_some()
}

#[tokio::test]
#[serial_test::serial]
async fn deleting_a_user_needs_an_admin_session_and_the_confirmation_word() {
    request::<App, _, _>(|req, ctx| async move {
        let producer = prepare_data::init_user_login(&req, &ctx).await.user;
        let (_admin, cookie) = master(&req, &ctx).await;
        let path = format!("/coffee/users/{}/delete", producer.id);

        // sem sessão: volta ao login e nada é apagado
        let res = req.post(&path).form(&json!({"confirmation": "EXCLUIR"})).await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert_eq!(res.header("location").to_str().unwrap(), "/coffee");
        assert!(user_exists(&ctx, producer.id).await);

        // com sessão, mas sem a palavra de confirmação: nada é apagado
        for corpo in [json!({}), json!({"confirmation": "excluir?"})] {
            let res = req.post(&path).add_header(header::COOKIE, cookie.clone()).form(&corpo).await;
            assert_eq!(res.status_code().as_u16(), 303);
            assert!(user_exists(&ctx, producer.id).await, "sem a confirmação não pode apagar");
        }
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn deleting_a_user_removes_the_account_and_all_their_data() {
    let tombstones = prepare_data::set_tombstone_path();
    request::<App, _, _>(|req, ctx| async move {
        let producer = prepare_data::init_user_login(&req, &ctx).await;
        let (k, v) = prepare_data::auth_header(&producer.token);
        let res = req
            .post("/farms/api/farms")
            .add_header(k, v)
            .json(&json!({"name": "Fazenda a Excluir", "municipality": "Cachoeiro", "total_area": 3.0}))
            .await;
        let farm_id = serde_json::from_str::<Value>(&res.text()).unwrap()["id"].as_i64().unwrap();
        let (_admin, cookie) = master(&req, &ctx).await;

        let res = req
            .post(&format!("/coffee/users/{}/delete", producer.user.id))
            .add_header(header::COOKIE, cookie)
            .form(&json!({"confirmation": "EXCLUIR"}))
            .await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert_eq!(res.header("location").to_str().unwrap(), "/coffee/dashboard");
        assert!(!user_exists(&ctx, producer.user.id).await);
        assert!(farms::Entity::find_by_id(farm_id).one(&ctx.db).await.unwrap().is_none());
    })
    .await;
    prepare_data::clear_tombstone_path(&tombstones);
}

#[tokio::test]
#[serial_test::serial]
async fn a_suspended_user_can_also_be_deleted() {
    let tombstones = prepare_data::set_tombstone_path();
    request::<App, _, _>(|req, ctx| async move {
        let producer = prepare_data::init_user_login(&req, &ctx).await.user;
        let mut a = producer.clone().into_active_model();
        a.approval_status = Set(users::STATUS_REJECTED.to_string());
        a.update(&ctx.db).await.unwrap();
        let (_admin, cookie) = master(&req, &ctx).await;

        req.post(&format!("/coffee/users/{}/delete", producer.id))
            .add_header(header::COOKIE, cookie)
            .form(&json!({"confirmation": "EXCLUIR"}))
            .await;
        assert!(!user_exists(&ctx, producer.id).await);
    })
    .await;
    prepare_data::clear_tombstone_path(&tombstones);
}

#[tokio::test]
#[serial_test::serial]
async fn the_master_account_cannot_be_deleted_from_the_panel() {
    request::<App, _, _>(|req, ctx| async move {
        let (admin, cookie) = master(&req, &ctx).await;
        let res = req
            .post(&format!("/coffee/users/{}/delete", admin.id))
            .add_header(header::COOKIE, cookie)
            .form(&json!({"confirmation": "EXCLUIR"}))
            .await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert!(user_exists(&ctx, admin.id).await, "a conta mestre é protegida");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn clearing_the_honeypot_log_needs_session_and_confirmation() {
    request::<App, _, _>(|req, ctx| async move {
        req.get("/admin/wp-login.php").await;
        req.get("/admin/backup.sql").await;
        assert!(attempts_count(&ctx).await >= 2);
        let (_admin, cookie) = master(&req, &ctx).await;

        // sem sessão
        let res = req.post("/coffee/honeypot/clear").form(&json!({"confirmation": "LIMPAR"})).await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert_eq!(res.header("location").to_str().unwrap(), "/coffee");
        assert!(attempts_count(&ctx).await >= 2);

        // com sessão, sem a palavra certa
        for corpo in [json!({}), json!({"confirmation": "EXCLUIR"})] {
            req.post("/coffee/honeypot/clear").add_header(header::COOKIE, cookie.clone()).form(&corpo).await;
            assert!(attempts_count(&ctx).await >= 2, "sem a confirmação não pode apagar");
        }

        // com sessão e a palavra: o log esvazia
        let res = req
            .post("/coffee/honeypot/clear")
            .add_header(header::COOKIE, cookie)
            .form(&json!({"confirmation": "LIMPAR"}))
            .await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert_eq!(attempts_count(&ctx).await, 0);
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn the_panel_pages_show_the_delete_and_clear_buttons() {
    request::<App, _, _>(|req, ctx| async move {
        prepare_data::init_user_login(&req, &ctx).await;
        let (_admin, cookie) = master(&req, &ctx).await;

        let res = req.get("/coffee/security").add_header(header::COOKIE, cookie.clone()).await;
        assert_eq!(res.status_code().as_u16(), 200);
        assert!(res.text().contains("Limpar log do honeypot"));

        let res = req.get("/coffee/users").add_header(header::COOKIE, cookie).await;
        assert_eq!(res.status_code().as_u16(), 200);
        assert!(res.text().contains("/delete"), "botão Excluir usuário ausente");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn admin_user_views_keep_each_users_farms_in_database_order() {
    request::<App, _, _>(|req, ctx| async move {
        let producer = prepare_data::init_user_login(&req, &ctx).await.user;
        let (admin, cookie) = master(&req, &ctx).await;
        for (owner, name, area) in [
            (producer.id, "Fazenda Um", 2.5),
            (admin.id, "Fazenda Admin", 7.0),
            (producer.id, "Fazenda Dois", 3.0),
        ] {
            farms::ActiveModel {
                name: Set(name.into()),
                municipality: Set("Castelo".into()),
                total_area: Set(area),
                user_id: Set(owner),
                created_at: Set(chrono::Utc::now().into()),
                updated_at: Set(chrono::Utc::now().into()),
                ..Default::default()
            }
            .insert(&ctx.db)
            .await
            .unwrap();
        }

        let response = req.get("/coffee/users").add_header(header::COOKIE, cookie).await;
        assert_eq!(response.status_code().as_u16(), 200);
        let html = response.text();
        assert!(html.contains("Fazenda Um (Castelo), Fazenda Dois (Castelo) (5.5 ha)"));
        assert!(html.contains("Fazenda Admin (Castelo) (7.0 ha)"));
    })
    .await;
}
