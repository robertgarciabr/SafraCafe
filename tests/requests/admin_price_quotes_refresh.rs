//! O botão "Sincronizar Mercado" no painel admin chamava `/api/price-quotes/refresh`, uma
//! rota do login de PRODUTOR (`auth_token`); o admin só tem `coffee_auth_session` e sempre
//! recebia 401 (achado real do usuário). Agora existe `/coffee/price-quotes/refresh`,
//! protegida pelo login do admin. Este teste cobre a fronteira de autorização: sem sessão
//! de admin, nunca chega a chamar o worker (que bate numa fonte de mercado externa).

use axum::http::header;
use loco_rs::testing::prelude::*;
use safracafe::app::App;

#[tokio::test]
#[serial_test::serial]
async fn refresh_market_needs_an_admin_session() {
    request::<App, _, _>(|req, _ctx| async move {
        // Sem cookie nenhum: deve redirecionar pro login, não dar 500 nem seguir em frente.
        let res = req.post("/coffee/price-quotes/refresh").await;
        assert_eq!(res.status_code(), 303, "sem sessão deve redirecionar (303)");
        assert_eq!(res.header(header::LOCATION.as_str()), "/coffee");
    })
    .await;
}
