#!/usr/bin/env bash
# Nível "email": TLS, ida-e-volta na test@, relay Brevo, export da config do Stalwart, skins. Tudo via
# portas públicas (465/587/993) direto do PC do operador, ou via mailbkp (HTTPS); nenhum SSH/sudo na VM.
set -uo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

MAIL_HOST="mail.ronaldohomeserver.com"
MAILBKP_URL="${MAILBKP_URL:-https://mailbkp.ronaldohomeserver.com}"
TUSER="$(sec STALWART_TEST_USER)"
TPW="$(sec STALWART_TEST_PASSWORD)"
[ -n "$TUSER" ] && [ -n "$TPW" ] || { echo "sem STALWART_TEST_* em $SECRETS"; exit 2; }
[ "$TUSER" = "test@ronaldohomeserver.com" ] || { echo "TUSER inesperado ($TUSER): abortando"; exit 2; }

imap_uids()  { curl -sk "imaps://$MAIL_HOST:993/INBOX" -u "$TUSER:$TPW" -X "UID SEARCH OR SUBJECT $PREFIX TO $PREFIX" | tr -d '\r' | sed -n 's/^\* SEARCH//p'; }
imap_clean() {
  for id in $(imap_uids); do
    curl -sk "imaps://$MAIL_HOST:993/INBOX" -u "$TUSER:$TPW" -X "UID STORE $id +FLAGS (\\Deleted)" >/dev/null
    curl -sk "imaps://$MAIL_HOST:993/INBOX" -u "$TUSER:$TPW" -X "UID EXPUNGE $id" >/dev/null
  done
}

echo "== TLS"
for p in 465 993; do
  echo | openssl s_client -connect "$MAIL_HOST:$p" -servername "$MAIL_HOST" -verify_hostname "$MAIL_HOST" 2>&1 | grep -q "Verify return code: 0"; chk "TLS válido :$p" $?
done
echo | openssl s_client -connect "$MAIL_HOST:587" -starttls smtp -servername "$MAIL_HOST" -verify_hostname "$MAIL_HOST" 2>&1 | grep -q "Verify return code: 0"; chk "TLS válido :587 (STARTTLS)" $?

echo "== E-MAIL DE IDA-E-VOLTA (somente test@)"
imap_clean
EML="$(mktemp)"; printf 'From: %s\nTo: %s\nSubject: %s-final-%s\n\nvalidacao\n' "$TUSER" "$TUSER" "$PREFIX" "$TS" > "$EML"
curl -s --ssl-reqd --url "smtp://$MAIL_HOST:587" --mail-from "$TUSER" --mail-rcpt "$TUSER" --user "$TUSER:$TPW" -T "$EML" -k; SENT=$?
rm -f "$EML"
[ "$SENT" = "0" ]; chk "SMTP 587 autenticado aceitou o e-mail (test@ -> test@)" $?
sleep 8
NU=$(imap_uids | wc -w); [ "$NU" -ge 1 ]; chk "e-mail chegou na caixa test@ (IMAPS): $NU mensagem(ns)" $?
BADLOGIN=$(curl -sk "imaps://$MAIL_HOST:993/" -u "$TUSER:senha-errada" -o /dev/null -w '%{http_code}'); [ "$BADLOGIN" != "200" ]; chk "login com senha errada é rejeitado" $?
imap_clean
NU2=$(imap_uids | wc -w); [ "$NU2" = "0" ]; chk "0 mensagens ${PREFIX} restantes na caixa test@" $?

echo "== RELAY BREVO (via mailbkp, sem docker exec)"
RL=$(curl -s -H "X-Qa-Token: $QA_TOKEN" "$MAILBKP_URL/qa/relay-count?dominio=smtp-relay.brevo.com" | sed -n 's/.*"count":\([0-9]*\).*/\1/p')
[ "${RL:-0}" -ge 1 ]; chk "relay de saída: já houve entrega real via smtp-relay.brevo.com nos logs ($RL)" $?

echo "== EXPORT DA CONFIGURAÇÃO DO STALWART (mascarada, via mailbkp)"
echo "  (POST /exportar-config no painel mailbkp exige sessão logada + senha do admin; feito manualmente pelo painel, não por este script — nunca guarda a senha do admin em arquivo/segredo do script)"

resumo "VALIDAÇÃO email"
