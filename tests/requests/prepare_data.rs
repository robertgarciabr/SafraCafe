use axum::http::{HeaderName, HeaderValue};
use loco_rs::{app::AppContext, TestServer};
use safracafe::{models::users, views::auth::LoginResponse};
use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};

const USER_EMAIL: &str = "test@loco.com";
const USER_PASSWORD: &str = "1234";

pub struct LoggedInUser {
    pub user: users::Model,
    pub token: String,
}

pub async fn init_user_login(request: &TestServer, ctx: &AppContext) -> LoggedInUser {
    let register_payload = serde_json::json!({
        "name": "loco",
        "email": USER_EMAIL,
        "password": USER_PASSWORD
    });

    //Creating a new user
    request
        .post("/api/auth/register")
        .json(&register_payload)
        .await;
    let user = users::Model::find_by_email(&ctx.db, USER_EMAIL)
        .await
        .unwrap();

    let active = user.into_active_model();
    approve_accepting_terms(active, &ctx.db).await;

    let response = request
        .post("/api/auth/login")
        .json(&serde_json::json!({
            "email": USER_EMAIL,
            "password": USER_PASSWORD
        }))
        .await;

    let login_response: LoginResponse = serde_json::from_str(&response.text()).unwrap();

    LoggedInUser {
        user: users::Model::find_by_email(&ctx.db, USER_EMAIL)
            .await
            .unwrap(),
        token: login_response.token,
    }
}

pub fn auth_header(token: &str) -> (HeaderName, HeaderValue) {
    let auth_header_value = HeaderValue::from_str(&format!("Bearer {}", token)).unwrap();

    (HeaderName::from_static("authorization"), auth_header_value)
}

pub fn set_tombstone_path() -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("zz-teste-deleted-{}.log", uuid::Uuid::new_v4()));
    std::env::set_var("DELETED_PIDS_FILE", &path);
    path
}

pub fn clear_tombstone_path(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
    std::env::remove_var("DELETED_PIDS_FILE");
}

/// Aprova o produtor e registra o aceite da Política e dos Termos (para os testes que só precisam de um produtor logado).
pub async fn approve_accepting_terms(
    active: users::ActiveModel,
    db: &sea_orm::DatabaseConnection,
) -> users::Model {
    let user = active.approve(db, 1).await.unwrap();
    let mut a = user.into_active_model();
    a.terms_accepted_at = Set(Some(chrono::Utc::now().into()));
    a.terms_version = Set(Some(users::LEGAL_VERSION.to_string()));
    a.update(db).await.unwrap()
}
