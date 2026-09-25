//! O login do painel administrativo vive em `/coffee` (e não em `/coffee/login`).

use loco_rs::testing::prelude::*;
use safracafe::app::App;

#[tokio::test]
#[serial_test::serial]
async fn coffee_root_shows_login_form() {
    request::<App, _, _>(|req, _ctx| async move {
        let res = req.get("/coffee").await;
        assert_eq!(res.status_code().as_u16(), 200);
        assert!(res.text().contains(r#"action="/coffee""#));
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn coffee_login_old_path_redirects_to_root() {
    request::<App, _, _>(|req, _ctx| async move {
        let res = req.get("/coffee/login").await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert_eq!(res.header("location").to_str().unwrap(), "/coffee");
    })
    .await;
}

#[tokio::test]
#[serial_test::serial]
async fn coffee_dashboard_without_session_goes_to_root() {
    request::<App, _, _>(|req, _ctx| async move {
        let res = req.get("/coffee/dashboard").await;
        assert_eq!(res.status_code().as_u16(), 303);
        assert_eq!(res.header("location").to_str().unwrap(), "/coffee");
    })
    .await;
}
