#!/usr/bin/env bash
# Nível "app": cadastro real de teste, fluxos de negócio, LGPD, purga de pendentes, limpeza. Tudo via
# HTTPS público (curl, do PC do operador) ou /qa/* (endpoints de teste do próprio app); nenhum SSH/sudo
# na VM durante a validação; root na VM está autorizado para deploy (AGENTS.md).
set -uo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

APUSER="$(sec STALWART_APROVAL_USER)"
APPW="$(sec STALWART_APROVAL_PASSWORD)"
[ "$APUSER" = "aproval@ronaldohomeserver.com" ] && [ -n "$APPW" ] || { echo "sem STALWART_APROVAL_* válido em $SECRETS: abortando"; exit 2; }

# IMAP direto na porta pública 993 (mail.ronaldohomeserver.com), sem SSH/VM: só leitura da caixa aproval@.
aproval_uids() { curl -sk "imaps://mail.ronaldohomeserver.com:993/INBOX" -u "$APUSER:$APPW" -X "UID SEARCH ALL" | tr -d '\r' | sed -n 's/^\* SEARCH//p'; }
aproval_new_uids() { for id in $(aproval_uids); do case " $APBASE " in *" $id "*) ;; *) echo "$id";; esac; done; }
aproval_clean() {
  for id in $1; do
    curl -sk "imaps://mail.ronaldohomeserver.com:993/INBOX" -u "$APUSER:$APPW" -X "UID STORE $id +FLAGS (\\Deleted)" >/dev/null
    curl -sk "imaps://mail.ronaldohomeserver.com:993/INBOX" -u "$APUSER:$APPW" -X "UID EXPUNGE $id" >/dev/null
  done
}

login_resp() { curl -s -w '\n%{http_code}' -H 'Content-Type: application/json' -d "{\"email\":\"$1\",\"password\":\"SenhaTeste12345\"}" "$BASE_URL/api/auth/login"; }
consent_post() { curl -s -w '\n%{http_code}' -H 'Content-Type: application/json' -d "$2" "$BASE_URL$1"; }

echo "== CADASTRO REAL NO APP, FLUXOS DE NEGÓCIO, LGPD E LIMPEZA (prefixo ${PREFIX})"
REG="test+${PREFIX}-$TS@ronaldohomeserver.com"
REG2="test+${PREFIX}-old-$TS@ronaldohomeserver.com"
REG3="test+${PREFIX}-recusa-$TS@ronaldohomeserver.com"
APBASE=$(aproval_uids | tr '\n' ' ')

CODE=$(curl -s -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' -d "{\"name\":\"Zz Teste\",\"email\":\"$REG\",\"password\":\"SenhaTeste12345\"}" "$BASE_URL/api/auth/register")
[ "$CODE" = "200" ]; chk "POST /api/auth/register = 200 (obtido $CODE)" $?
CODE2=$(curl -s -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' -d "{\"name\":\"Zz Teste Antigo\",\"email\":\"$REG2\",\"password\":\"SenhaTeste12345\"}" "$BASE_URL/api/auth/register")
[ "$CODE2" = "200" ]; chk "segundo cadastro (será envelhecido) = 200 (obtido $CODE2)" $?
CODE3=$(curl -s -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' -d "{\"name\":\"Zz Teste Recusa\",\"email\":\"$REG3\",\"password\":\"SenhaTeste12345\"}" "$BASE_URL/api/auth/register")
[ "$CODE3" = "200" ]; chk "terceiro cadastro (vai recusar o aceite) = 200 (obtido $CODE3)" $?
sleep 10

NEWU=$(aproval_new_uids | tr '\n' ' '); NA=$(echo $NEWU | wc -w)
[ "$NA" -ge 1 ]; chk "aviso de cadastro chegou em aproval@ ($NA novo)" $?
[ "$NA" = "3" ]; chk "exatamente 3 avisos novos em aproval@ (um por cadastro; com mais, nada é apagado)" $?
[ "$NA" = "3" ] && aproval_clean "$NEWU"
NA2=$(aproval_new_uids | wc -w); [ "$NA2" = "0" ]; chk "0 avisos de teste restantes em aproval@" $?

qa_post "/qa/users/age" "{\"email\":\"$REG2\",\"days\":40}" >/dev/null
PG=$(qa_post "/qa/tasks/purge-pending" "{\"email\":\"$REG2\",\"days\":30}"); echo "  $PG"
G2=$(qa_get "/qa/users/count?email=$(urlenc_email "$REG2")" | sed -n 's/.*"count":\([0-9]*\).*/\1/p'); [ "$G2" = "0" ]; chk "purga: cadastro com 40 dias foi apagado" $?
G1=$(qa_get "/qa/users/count?email=$(urlenc_email "$REG")" | sed -n 's/.*"count":\([0-9]*\).*/\1/p'); [ "$G1" = "1" ]; chk "purga: cadastro recente continua" $?

qa_post "/qa/users/approve" "{\"email\":\"$REG\"}" >/dev/null
qa_post "/qa/users/approve" "{\"email\":\"$REG3\"}" >/dev/null

R1=$(login_resp "$REG"); C1=$(echo "$R1" | tail -n 1); B1=$(echo "$R1" | head -n -1)
[ "$C1" = "428" ]; chk "1º login do produtor aprovado pede aceite da Política/Termos (428, obtido $C1)" $?
! echo "$B1" | grep -q '"token"'; chk "sem o aceite a resposta não traz token de acesso" $?
CT=$(echo "$B1" | sed -n 's/.*"consent_token":"\([^"]*\)".*/\1/p')
AC=$(curl -s -o /dev/null -w '%{http_code}' -H "Authorization: Bearer $CT" "$BASE_URL/api/auth/current"); [ "$AC" = "401" ]; chk "token de aceite não vale como token de acesso (401, obtido $AC)" $?
R2=$(consent_post /api/auth/accept-terms "{\"consent_token\":\"$CT\"}"); C2=$(echo "$R2" | tail -n 1)
TOK=$(echo "$R2" | head -n -1 | sed -n 's/.*"token":"\([^"]*\)".*/\1/p')
[ "$C2" = "200" ] && [ -n "$TOK" ]; chk "aceitar registra o aceite e abre a sessão (200 com token, obtido $C2)" $?
C3=$(login_resp "$REG" | tail -n 1); [ "$C3" = "200" ]; chk "depois do aceite o login entra direto (200, obtido $C3)" $?

WX=$(curl -s -w '\n%{http_code}' -H "Authorization: Bearer $TOK" "$BASE_URL/api/weather/forecast")
WXC=$(echo "$WX" | tail -n 1); WXB=$(echo "$WX" | head -n -1)
[ "$WXC" = "200" ]; chk "previsão climática autenticada responde 200 (obtido $WXC)" $?
if echo "$WXB" | grep -q '"spray_window_level":"favorable"'; then
  echo "$WXB" | grep -q '"spray_condition":"🌱 Janela favorável agora"'; chk "janela favorável agora também aparece no card de hoje" $?
elif echo "$WXB" | grep -q '"spray_window_level":"avoid"'; then
  echo "$WXB" | grep -q '"spray_window_status":"Não aplicar agora"'; chk "condição atual desfavorável aparece no aviso principal" $?
  ! echo "$WXB" | grep -q '"spray_condition":"🌱 Janela favorável agora"'; chk "card de hoje não contradiz o aviso atual" $?
else
  bad "previsão climática real indisponível ou sem classificação válida"
fi

R4=$(login_resp "$REG3"); CT3=$(echo "$R4" | head -n -1 | sed -n 's/.*"consent_token":"\([^"]*\)".*/\1/p')
D0=$(consent_post /api/auth/decline-terms "{\"consent_token\":\"$CT3\"}" | tail -n 1); [ "$D0" = "400" ]; chk "recusar sem confirmar é barrado (400, obtido $D0)" $?
S3=$(qa_get "/qa/users/count?email=$(urlenc_email "$REG3")" | sed -n 's/.*"count":\([0-9]*\).*/\1/p'); [ "$S3" = "1" ]; chk "sem a confirmação o pré-cadastro continua" $?
D1=$(consent_post /api/auth/decline-terms "{\"consent_token\":\"$CT3\",\"confirmation\":\"EXCLUIR\"}" | tail -n 1); [ "$D1" = "200" ]; chk "recusar e confirmar apaga o pré-cadastro (200, obtido $D1)" $?
S4=$(qa_get "/qa/users/count?email=$(urlenc_email "$REG3")" | sed -n 's/.*"count":\([0-9]*\).*/\1/p'); [ "$S4" = "0" ]; chk "o pré-cadastro recusado sumiu do banco" $?

FLOWS=$(TOK="$TOK" BASE_URL="$BASE_URL" bash "$ROOT/scripts/business_flows.sh")
while IFS='|' read -r st msg; do case "$st" in PASS) ok "$msg" ;; FAIL) bad "$msg" ;; esac; done <<< "$FLOWS"
[ "$(echo "$FLOWS" | grep -c '^PASS|')" -ge 30 ]; chk "fluxos de negócio reais executaram (mínimo de verificações)" $?

BAD=$(curl -s -o /dev/null -w '%{http_code}' -X DELETE -H "Authorization: Bearer $TOK" -H 'Content-Type: application/json' -d '{"password":"SenhaErrada","confirmation":"EXCLUIR"}' "$BASE_URL/api/auth/account")
[ "$BAD" = "401" ]; chk "exclusão com senha errada é recusada (401, obtido $BAD)" $?
EXW=$(curl -s -o /dev/null -w '%{http_code}' -X POST -H "Authorization: Bearer $TOK" -H 'Content-Type: application/json' -d '{"password":"SenhaErrada"}' "$BASE_URL/api/auth/export-data")
[ "$EXW" = "401" ]; chk "baixar meus dados com senha errada é recusado (401, obtido $EXW)" $?
EXR=$(curl -s -o /dev/null -w '%{http_code}' -X POST -H "Authorization: Bearer $TOK" -H 'Content-Type: application/json' -d '{"password":"SenhaTeste12345"}' "$BASE_URL/api/auth/export-data")
[ "$EXR" = "200" ]; chk "baixar meus dados com a senha certa entrega (200, obtido $EXR)" $?
EXG=$(curl -s -o /dev/null -w '%{http_code}' -H "Authorization: Bearer $TOK" "$BASE_URL/api/auth/export-data")
[ "$EXG" != "200" ]; chk "rota antiga sem senha (GET) não entrega mais (obtido $EXG)" $?

TB0=$(qa_get "/qa/deleted-pids/tail" | sed -n 's/.*"total_linhas":\([0-9]*\).*/\1/p')
DEL=$(curl -s -o /dev/null -w '%{http_code}' -X DELETE -H "Authorization: Bearer $TOK" -H 'Content-Type: application/json' -d '{"password":"SenhaTeste12345","confirmation":"EXCLUIR"}' "$BASE_URL/api/auth/account")
[ "$DEL" = "200" ]; chk "exclusão pela rota real com senha + EXCLUIR (200, obtido $DEL)" $?
GONE=$(qa_get "/qa/users/count?email=$(urlenc_email "$REG")" | sed -n 's/.*"count":\([0-9]*\).*/\1/p'); [ "$GONE" = "0" ]; chk "usuário de teste sumiu do banco pela exclusão" $?
TB1=$(qa_get "/qa/deleted-pids/tail" | sed -n 's/.*"total_linhas":\([0-9]*\).*/\1/p')
[ "$TB1" = "$((TB0+1))" ]; chk "exclusão anotou 1 conta apagada no arquivo anônimo ($TB0 -> $TB1 linhas)" $?
TBL=$(qa_get "/qa/deleted-pids/tail" | sed -n 's/.*"ultima_linha":"\([^"]*\)".*/\1/p')
! echo "$TBL" | grep -q "@"; chk "a anotação não tem e-mail (só identificador e data)" $?
RA=$(qa_infra_post "/qa/tasks/reapply-deletions" ""); echo "  $RA"
echo "$RA" | grep -q '"removidos"'; chk "tarefa de reaplicação roda no ambiente" $?

resumo "VALIDAÇÃO app"
