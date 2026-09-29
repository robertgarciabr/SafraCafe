use insta::{assert_debug_snapshot, with_settings};
use loco_rs::testing::prelude::*;
use rstest::rstest;
use safracafe::{app::App, models::users};
use sea_orm::{EntityTrait, IntoActiveModel};
use serial_test::serial;

use super::prepare_data;

// TODO: see how to dedup / extract this to app-local test utils
// not to framework, because that would require a runtime dep on insta
macro_rules! configure_insta {
    ($($expr:expr),*) => {
        let mut settings = insta::Settings::clone_current();
        settings.set_prepend_module_to_snapshot(false);
        settings.set_snapshot_suffix("auth_request");
        let _guard = settings.bind_to_scope();
    };
}

#[tokio::test]
#[serial]
async fn can_register() {
    configure_insta!();

    request::<App, _, _>(|request, ctx| async move {
        let email = "test@loco.com";
        let payload = serde_json::json!({
            "name": "loco",
            "email": email,
            "password": "12341234"
        });

        let response = request.post("/api/auth/register").json(&payload).await;
        assert_eq!(
            response.status_code(),
            200,
            "Register request should succeed"
        );
        let saved_user = users::Model::find_by_email(&ctx.db, email)
            .await
            .expect("registration should have persisted a user");

        // Snapshot only the fields this test is about, never the whole
        // `Model` — see the note in `tests/models/users.rs`. Anything the
        // snapshot does not cover, assert directly:
        assert_debug_snapshot!((saved_user.email, saved_user.name));

        let deliveries = ctx.mailer.unwrap().deliveries();
        assert_eq!(
            deliveries.count, 1,
            "only the internal admin registration notice should be sent"
        );

        // with_settings!({
        //     filters => cleanup_email()
        // }, {
        //     assert_debug_snapshot!(ctx.mailer.unwrap().deliveries());
        // });
    })
    .await;
}

#[rstest]
#[case("login_with_valid_password", "12341234")]
#[case("login_with_invalid_password", "invalid-password")]
#[tokio::test]
#[serial]
async fn can_login_after_approval(#[case] test_name: &str, #[case] password: &str) {
    configure_insta!();

    request::<App, _, _>(|request, ctx| async move {
        let email = "test@loco.com";
        let register_payload = serde_json::json!({
            "name": "loco",
            "email": email,
            "password": "12341234"
        });

        //Creating a new user
        let register_response = request
            .post("/api/auth/register")
            .json(&register_payload)
            .await;

        assert_eq!(
            register_response.status_code(),
            200,
            "Register request should succeed"
        );

        let user = users::Model::find_by_email(&ctx.db, email).await.unwrap();
        let active = user.into_active_model();
        super::prepare_data::approve_accepting_terms(active, &ctx.db).await;

        //verify user request
        let response = request
            .post("/api/auth/login")
            .json(&serde_json::json!({
                "email": email,
                "password": password
            }))
            .await;

        with_settings!({
            filters => cleanup_user_model()
        }, {
            assert_debug_snapshot!(test_name, (response.status_code(), response.text()));
        });
    })
    .await;
}

#[tokio::test]
#[serial]
async fn login_with_un_existing_email() {
    configure_insta!();

    request::<App, _, _>(|request, _ctx| async move {

        let login_response = request
            .post("/api/auth/login")
            .json(&serde_json::json!({
                "email": "un_existing@loco.rs",
                "password":  "1234"
            }))
            .await;

        assert_eq!(login_response.status_code(), 401, "Login request should return 401");
        login_response.assert_json(&serde_json::json!({"error": "unauthorized", "description": "You do not have permission to access this resource"}));
    })
    .await;
}

#[tokio::test]
#[serial]
async fn can_login_without_verify() {
    configure_insta!();

    request::<App, _, _>(|request, ctx| async move {
        let email = "test@loco.com";
        let password = "12341234";
        let register_payload = serde_json::json!({
            "name": "loco",
            "email": email,
            "password": password
        });

        //Creating a new user
        let register_response = request
            .post("/api/auth/register")
            .json(&register_payload)
            .await;

        assert_eq!(
            register_response.status_code(),
            200,
            "Register request should succeed"
        );

        let user = users::Model::find_by_email(&ctx.db, email).await.unwrap();
        let active = user.into_active_model();
        super::prepare_data::approve_accepting_terms(active, &ctx.db).await;

        //verify user request
        let login_response = request
            .post("/api/auth/login")
            .json(&serde_json::json!({
                "email": email,
                "password": password
            }))
            .await;

        assert_eq!(
            login_response.status_code(),
            200,
            "Login request should succeed"
        );

        with_settings!({
            filters => cleanup_user_model()
        }, {
            assert_debug_snapshot!(login_response.text());
        });
    })
    .await;
}

#[tokio::test]
#[serial]
async fn can_get_current_user() {
    configure_insta!();

    request::<App, _, _>(|request, ctx| async move {
        let user = prepare_data::init_user_login(&request, &ctx).await;

        let (auth_key, auth_value) = prepare_data::auth_header(&user.token);
        let response = request
            .get("/api/auth/current")
            .add_header(auth_key, auth_value)
            .await;

        assert_eq!(
            response.status_code(),
            200,
            "Current request should succeed"
        );

        with_settings!({
            filters => cleanup_user_model()
        }, {
            assert_debug_snapshot!((response.status_code(), response.text()));
        });
    })
    .await;
}

#[tokio::test]
#[serial]
async fn can_export_own_data() {
    request::<App, _, _>(|request, ctx| async move {
        let user = prepare_data::init_user_login(&request, &ctx).await;
        let (auth_key, auth_value) = prepare_data::auth_header(&user.token);

        let farm_res = request
            .post("/farms/api/farms")
            .add_header(auth_key.clone(), auth_value.clone())
            .json(&serde_json::json!({
                "name": "Fazenda LGPD Teste",
                "municipality": "Cachoeiro",
                "total_area": 5.0
            }))
            .await;
        assert_eq!(farm_res.status_code(), 200, "Farm creation should succeed");

        let export_res = request
            .post("/api/auth/export-data")
            .add_header(auth_key, auth_value)
            .json(&serde_json::json!({"password": "1234"}))
            .await;

        assert_eq!(export_res.status_code(), 200, "Export should succeed");

        let body: serde_json::Value = serde_json::from_str(&export_res.text()).unwrap();
        assert_eq!(body["usuario"]["email"].as_str().unwrap(), user.user.email);
        assert_eq!(body["fazendas"][0]["name"], "Fazenda LGPD Teste");
    })
    .await;
}

#[tokio::test]
#[serial]
async fn can_delete_own_account_and_owned_data() {
    let tombstones = prepare_data::set_tombstone_path();
    request::<App, _, _>(|request, ctx| async move {
        let user = prepare_data::init_user_login(&request, &ctx).await;
        let (auth_key, auth_value) = prepare_data::auth_header(&user.token);

        let farm_res = request
            .post("/farms/api/farms")
            .add_header(auth_key.clone(), auth_value.clone())
            .json(&serde_json::json!({
                "name": "Fazenda Para Apagar",
                "municipality": "Cachoeiro",
                "total_area": 3.0
            }))
            .await;
        assert_eq!(farm_res.status_code(), 200);
        let farm_id = serde_json::from_str::<serde_json::Value>(&farm_res.text()).unwrap()["id"]
            .as_i64()
            .unwrap();

        let delete_res = request
            .delete("/api/auth/account")
            .add_header(auth_key.clone(), auth_value.clone())
            .json(&serde_json::json!({"password": "1234", "confirmation": "EXCLUIR"}))
            .await;
        assert_eq!(
            delete_res.status_code(),
            200,
            "Account deletion should succeed"
        );

        // Usuário não existe mais no banco
        assert!(
            users::Model::find_by_email(&ctx.db, &user.user.email)
                .await
                .is_err(),
            "User should no longer exist after account deletion"
        );

        // Fazenda vinculada foi apagada em cascata
        let farm_still_exists = safracafe::models::_entities::farms::Entity::find_by_id(farm_id)
            .one(&ctx.db)
            .await
            .unwrap();
        assert!(
            farm_still_exists.is_none(),
            "Farm should be deleted along with the account"
        );

        // Token antigo não funciona mais (usuário não existe)
        let current_res = request
            .get("/api/auth/current")
            .add_header(auth_key, auth_value)
            .await;
        assert_ne!(
            current_res.status_code(),
            200,
            "Old token should not work after account deletion"
        );
    })
    .await;
    prepare_data::clear_tombstone_path(&tombstones);
}
