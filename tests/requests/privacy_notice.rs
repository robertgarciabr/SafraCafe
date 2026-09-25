//! Minimização de dados (LGPD art. 6º, III): o aviso interno de novo cadastro só avisa que HÁ um
//! pedido para análise; não leva nome nem e-mail de quem se cadastrou.

use loco_rs::testing::prelude::*;
use safracafe::app::App;
use serde_json::json;

#[tokio::test]
#[serial_test::serial]
async fn registration_notice_carries_no_personal_data() {
    request::<App, _, _>(|req, ctx| async move {
        let res = req
            .post("/api/auth/register")
            .json(&json!({
                "name": "Fulana Privada",
                "email": "fulana.privada@exemplo.test",
                "password": "SenhaForte12345"
            }))
            .await;
        assert_eq!(res.status_code(), 200);

        let messages = ctx.mailer.unwrap().deliveries().messages;
        let aviso = messages
            .iter()
            .find(|m| m.contains("aproval@ronaldohomeserver.com"))
            .expect("o aviso deve ser enviado para aproval@");

        assert!(!aviso.contains("Fulana"), "o aviso não pode conter o nome");
        assert!(
            !aviso.to_lowercase().contains("fulana.privada"),
            "o aviso não pode conter o e-mail do cadastrante"
        );
        assert!(aviso.contains("/coffee"), "o aviso deve apontar o painel");
    })
    .await;
}
