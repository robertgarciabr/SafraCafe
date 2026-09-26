#!/usr/bin/env bash
# =============================================================================
# final_validation.sh — Validação final OBRIGATÓRIA antes de declarar "concluído"
# Roda da MÁQUINA DO OPERADOR (Git Bash). Faz, em ordem:
#   1. reboot completo da VM e espera voltar
#   2. containers/systemd, smoke interno, saúde (RAM/PSI/swap/disco/OOM)
#   3. cadeia TLS (465/587/993) e e-mail de ida-e-volta na caixa test@
#   4. cadastro real no app (e-mail do cadastrante em test+zz-teste-<ts>@) e backups
#   5. LIMPEZA dos resíduos (apenas prefixo zz-teste, por UID/e-mail exato), inclusive o aviso de cadastro em aproval@
#   6. smoke externo
#   7. LIMPEZA do log /admin (linhas do smoke externo, user_agent zz-teste-*)
# REGRA: e-mails de teste usam SOMENTE test@ronaldohomeserver.com (credenciais em
# .agent-secrets.local, STALWART_TEST_*). Nunca ronaldo/admin/rogerio ou Gmail.
# Nota: o aviso de novo cadastro vai para aproval@ (comportamento real do app); o script apaga SÓ
# o aviso de teste (o UID novo desde antes do cadastro; só se for exatamente 1), por UID. O resto é intocado.
# Sai com código != 0 se qualquer verificação falhar.
# Uso: bash scripts/final_validation.sh
# =============================================================================
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SECRETS="$ROOT/.agent-secrets.local"
KEY="${VM_KEY:-$USERPROFILE/.ssh/google_compute_engine}"
HOST="${VM_HOST:-segadreammilestone_gmail_com@35.199.88.67}"
PREFIX="zz-teste"          # TODO resíduo de teste usa este prefixo (limpeza segura)
TS="$(date +%s)"
FAILS=0

sec() { grep -m1 "^$1=" "$SECRETS" | cut -d= -f2- | sed 's/[[:space:]]*#.*//'; }
TUSER="$(sec STALWART_TEST_USER)"
TPW="$(sec STALWART_TEST_PASSWORD)"
[ -n "$TUSER" ] && [ -n "$TPW" ] || { echo "sem STALWART_TEST_* em $SECRETS"; exit 2; }
[ "$TUSER" = "test@ronaldohomeserver.com" ] || { echo "TUSER inesperado ($TUSER): abortando"; exit 2; }
APUSER="$(sec STALWART_APROVAL_USER)"
APPW="$(sec STALWART_APROVAL_PASSWORD)"
[ "$APUSER" = "aproval@ronaldohomeserver.com" ] && [ -n "$APPW" ] || { echo "sem STALWART_APROVAL_* válido em $SECRETS: abortando"; exit 2; }
vm() { ssh -i "$KEY" -o ConnectTimeout=10 -o StrictHostKeyChecking=no "$HOST" "$@"; }
ok()   { echo "  ✅ $1"; }
bad()  { echo "  ❌ $1"; FAILS=$((FAILS+1)); }
chk()  { if [ "$2" = "0" ]; then ok "$1"; else bad "$1"; fi; }

# IMAP seguro na caixa test@: NUNCA em lote; só UIDs achados por busca do prefixo, um a um.
imap_uids() {
  vm "TUSER='$TUSER' TPW='$TPW' bash -s" <<EOF
curl -sk imaps://localhost:993/INBOX -u "\$TUSER:\$TPW" -X "UID SEARCH OR SUBJECT $PREFIX TO $PREFIX" | tr -d '\r' | sed -n 's/^\* SEARCH//p'
EOF
}
imap_clean() {
  vm "TUSER='$TUSER' TPW='$TPW' bash -s" <<EOF
for id in \$(curl -sk imaps://localhost:993/INBOX -u "\$TUSER:\$TPW" -X "UID SEARCH OR SUBJECT $PREFIX TO $PREFIX" | tr -d '\r' | sed -n 's/^\* SEARCH//p'); do
  curl -sk imaps://localhost:993/INBOX -u "\$TUSER:\$TPW" -X "UID STORE \$id +FLAGS (\\\\Deleted)" >/dev/null
  curl -sk imaps://localhost:993/INBOX -u "\$TUSER:\$TPW" -X "UID EXPUNGE \$id" >/dev/null
done
EOF
}

# aproval@ (caixa real do operador): SÓ o aviso de cadastro de teste, achado por UID novo, apagado por UID.
# Nunca em lote, nunca outra mensagem.
aproval_uids() {
  vm "U='$APUSER' P='$APPW' bash -s" <<EOF
curl -sk imaps://localhost:993/INBOX -u "\$U:\$P" -X "UID SEARCH ALL" | tr -d '\r' | sed -n 's/^\* SEARCH//p'
EOF
}
# O aviso não leva mais dados do cadastrante (LGPD), então o de teste é o UID novo desde APBASE.
# Só apaga se houver EXATAMENTE 1 UID novo; com mais de 1 pode haver cadastro real e nada é apagado.
aproval_new_uids() {
  for id in $(aproval_uids); do case " $APBASE " in *" $id "*) ;; *) echo "$id";; esac; done
}
aproval_clean() {
  vm "U='$APUSER' P='$APPW' bash -s" <<EOF
for id in $1; do
  curl -sk imaps://localhost:993/INBOX -u "\$U:\$P" -X "UID STORE \$id +FLAGS (\\\\Deleted)" >/dev/null
  curl -sk imaps://localhost:993/INBOX -u "\$U:\$P" -X "UID EXPUNGE \$id" >/dev/null
done
EOF
}

echo "== 1. REBOOT COMPLETO"
vm 'sudo reboot' >/dev/null 2>&1; sleep 90
for _ in $(seq 1 30); do vm 'true' 2>/dev/null && break; sleep 8; done
sleep 45
vm 'true' 2>/dev/null; chk "VM voltou por SSH" $?

echo "== 2. CONTAINERS / SYSTEMD / SMOKE INTERNO / SAUDE"
N=$(vm 'sudo docker ps -q | wc -l'); [ "$N" = "7" ]; chk "7 containers no ar (tem $N)" $?
F=$(vm 'systemctl --failed --no-legend | wc -l'); [ "$F" = "0" ]; chk "0 units systemd com falha (tem $F)" $?
T=$(vm 'systemctl list-timers --no-legend "safracafe-*" | wc -l'); [ "$T" -ge 3 ]; chk "3 timers safracafe ativos (tem $T)" $?
R=$(vm 'for c in $(sudo docker ps -q); do sudo docker inspect -f "{{.RestartCount}} {{.State.OOMKilled}}" $c; done | grep -vc "^0 false"'); [ "$R" = "0" ]; chk "0 containers com restart/OOM" $?
SM=$(vm 'sudo bash /home/ronal/SafraCafe/scripts/smoke_test.sh 2>&1 | sed "s/\x1b\[[0-9;]*m//g"')
echo "$SM" | grep -E "RESULTADO|❌|Usada \(real\)|Swap usado|mem FULL" | head -8
echo "$SM" | grep -q "TUDO SAUDÁVEL"; chk "smoke interno (verde)" $?
D=$(vm "df / | awk 'NR==2{gsub(\"%\",\"\",\$5);print \$5}'"); [ "$D" -lt 80 ]; chk "disco < 80% (${D}%)" $?
O=$(vm 'sudo dmesg 2>/dev/null | grep -ci "out of memory"'); [ "$O" = "0" ]; chk "0 OOM no kernel" $?
S=$(vm "free -m | awk '/Swap/{print \$3}'"); [ "$S" -le 200 ]; chk "swap <= 200MB (${S}MB)" $?

echo "== 3. TLS + E-MAIL DE IDA-E-VOLTA (somente test@)"
for p in 465 993; do
  echo | openssl s_client -connect mail.ronaldohomeserver.com:$p -servername mail.ronaldohomeserver.com -verify_hostname mail.ronaldohomeserver.com 2>&1 | grep -q "Verify return code: 0"; chk "TLS válido :$p" $?
done
echo | openssl s_client -connect mail.ronaldohomeserver.com:587 -starttls smtp -servername mail.ronaldohomeserver.com -verify_hostname mail.ronaldohomeserver.com 2>&1 | grep -q "Verify return code: 0"; chk "TLS válido :587 (STARTTLS)" $?
imap_clean   # começa limpo: só mensagens zz-teste da caixa test@
SENT=$(vm "TUSER='$TUSER' TPW='$TPW' bash -s" <<EOF
printf 'From: %s\nTo: %s\nSubject: ${PREFIX}-final-$TS\n\nvalidacao\n' "\$TUSER" "\$TUSER" > /tmp/${PREFIX}.eml
curl -s --ssl-reqd --url smtp://localhost:587 --mail-from "\$TUSER" --mail-rcpt "\$TUSER" --user "\$TUSER:\$TPW" -T /tmp/${PREFIX}.eml -k; echo \$?
rm -f /tmp/${PREFIX}.eml
EOF
)
[ "$(echo "$SENT" | tail -1)" = "0" ]; chk "SMTP 587 autenticado aceitou o e-mail (test@ -> test@)" $?
sleep 6
NU=$(imap_uids | wc -w); [ "$NU" -ge 1 ]; chk "e-mail chegou na caixa test@ (IMAPS): $NU mensagem(ns)" $?
BADLOGIN=$(vm "curl -sk imaps://localhost:993/ -u '$TUSER:senha-errada' -o /dev/null -w '%{http_code}'"); [ "$BADLOGIN" != "200" ]; chk "login com senha errada é rejeitado" $?

echo "== 4. CADASTRO REAL NO APP + ENTREGA + BACKUPS"
REG="test+${PREFIX}-$TS@ronaldohomeserver.com"
APBASE=$(aproval_uids | tr '\n' ' ')
CODE=$(vm "echo '{\"name\":\"Zz Teste\",\"email\":\"$REG\",\"password\":\"SenhaTeste12345\"}' > /tmp/${PREFIX}.json; curl -s -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' -d @/tmp/${PREFIX}.json https://safracafe.ronaldohomeserver.com/api/auth/register")
[ "$CODE" = "200" ]; chk "POST /api/auth/register = 200 (obtido $CODE)" $?
REG2="test+${PREFIX}-old-$TS@ronaldohomeserver.com"
CODE2=$(vm "echo '{\"name\":\"Zz Teste Antigo\",\"email\":\"$REG2\",\"password\":\"SenhaTeste12345\"}' > /tmp/${PREFIX}-old.json; curl -s -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' -d @/tmp/${PREFIX}-old.json https://safracafe.ronaldohomeserver.com/api/auth/register; rm -f /tmp/${PREFIX}-old.json")
[ "$CODE2" = "200" ]; chk "segundo cadastro de teste (será envelhecido) = 200 (obtido $CODE2)" $?
sleep 20
NR=$(imap_uids | wc -w); [ "$NR" = "1" ]; chk "cadastro não envia e-mail ao cadastrante (só a mensagem do teste de ida e volta em test@: $NR)" $?
ME=$(vm 'sudo docker logs --since 5m safracafe-saas-safracafe-1 2>&1 | grep -ci "mailer error"'); [ "$ME" = "0" ]; chk "0 'mailer error' no app" $?
RL=$(vm 'sudo docker exec safracafe-mail-stalwart-1 sh -c "cat /var/lib/stalwart/logs/stalwart.* 2>/dev/null" | grep -a delivery.delivered | grep -ac smtp-relay.brevo.com'); [ "${RL:-0}" -ge 1 ]; chk "relay de saída: já houve entrega real via smtp-relay.brevo.com (Brevo) nos logs ($RL)" $?
BK=$(vm 'sudo systemctl start safracafe-backup-db.service safracafe-backup-mail.service; echo $?'); [ "$BK" = "0" ]; chk "backups db+mail executaram" $?
BI=$(vm 'cd /home/ronal/backups; bad=0; for f in $(sudo find . -name "*.tar.gz" -mmin -3); do sudo tar -tzf $f >/dev/null || bad=1; done; sudo gunzip -c $(ls -t safracafe/*.sqlite.gz | head -1) > /tmp/zz-bk.sqlite; r=$(sqlite3 /tmp/zz-bk.sqlite "pragma integrity_check;"); rm -f /tmp/zz-bk.sqlite; echo "$bad $r"')
[ "$BI" = "0 ok" ]; chk "backups íntegros (tar + sqlite integrity_check): $BI" $?

echo "== 5. LIMPEZA DOS RESIDUOS (somente prefixo ${PREFIX}, por e-mail/UID exato)"
imap_clean
NU2=$(imap_uids | wc -w); [ "$NU2" = "0" ]; chk "0 mensagens ${PREFIX} restantes na caixa test@" $?
NEWU=$(aproval_new_uids | tr '\n' ' '); NA=$(echo $NEWU | wc -w)
[ "$NA" -ge 1 ]; chk "aviso de cadastro desta rodada chegou em aproval@ ($NA novo)" $?
[ "$NA" = "2" ]; chk "exatamente 2 avisos novos em aproval@ (um por cadastro de teste; com mais, nada é apagado)" $?
[ "$NA" = "2" ] && aproval_clean "$NEWU"
NA2=$(aproval_new_uids | wc -w); [ "$NA2" = "0" ]; chk "0 avisos de teste restantes em aproval@" $?
# Exclusão pela rota real do botão "Excluir minha conta": aprova o usuário de teste (e-mail exato), entra e apaga com senha + EXCLUIR
DBP="/usr/app/data/safracafe_production.sqlite"
vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"update users set created_at=datetime('now','-40 days') where email='$REG2';\""
PG=$(vm "bash /home/ronal/SafraCafe/scripts/purge_pending.sh 30 2>&1 | tail -1"); echo "  $PG"
G2=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users where email='$REG2';\""); [ "$G2" = "0" ]; chk "limpeza de pendentes: cadastro de teste com 40 dias foi apagado" $?
G1=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users where email='$REG';\""); [ "$G1" = "1" ]; chk "limpeza de pendentes: cadastro recente continua" $?
vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"update users set approval_status='s_2b91c7a' where email='$REG';\""
TOK=$(vm "echo '{\"email\":\"$REG\",\"password\":\"SenhaTeste12345\"}' > /tmp/${PREFIX}-login.json; curl -s -H 'Content-Type: application/json' -d @/tmp/${PREFIX}-login.json https://safracafe.ronaldohomeserver.com/api/auth/login | sed -n 's/.*\"token\":\"\([^\"]*\)\".*/\1/p'; rm -f /tmp/${PREFIX}-login.json")
[ -n "$TOK" ]; chk "usuário de teste entrou (login) para excluir a conta" $?
# fluxos de negócio reais (fazenda, talhão, colheita, custo, venda, relatórios, agronomia, páginas); só dados deste usuário
FLOWS=$(vm "TOK='$TOK' bash -s" < "$ROOT/scripts/business_flows.sh")
while IFS='|' read -r st msg; do
  case "$st" in PASS) ok "$msg" ;; FAIL) bad "$msg" ;; esac
done <<< "$FLOWS"
[ "$(echo "$FLOWS" | grep -c '^PASS|')" -ge 30 ]; chk "fluxos de negócio reais executaram (mínimo de verificações)" $?
BAD=$(vm "echo '{\"password\":\"SenhaErrada\",\"confirmation\":\"EXCLUIR\"}' > /tmp/${PREFIX}-del.json; curl -s -o /dev/null -w '%{http_code}' -X DELETE -H 'Authorization: Bearer $TOK' -H 'Content-Type: application/json' -d @/tmp/${PREFIX}-del.json https://safracafe.ronaldohomeserver.com/api/auth/account; rm -f /tmp/${PREFIX}-del.json")
[ "$BAD" = "401" ]; chk "exclusão com senha errada é recusada (401, obtido $BAD)" $?
EXW=$(vm "curl -s -o /dev/null -w '%{http_code}' -X POST -H 'Authorization: Bearer $TOK' -H 'Content-Type: application/json' -d '{\"password\":\"SenhaErrada\"}' https://safracafe.ronaldohomeserver.com/api/auth/export-data")
[ "$EXW" = "401" ]; chk "baixar meus dados com senha errada é recusado (401, obtido $EXW)" $?
EXR=$(vm "curl -s -o /dev/null -w '%{http_code}' -X POST -H 'Authorization: Bearer $TOK' -H 'Content-Type: application/json' -d '{\"password\":\"SenhaTeste12345\"}' https://safracafe.ronaldohomeserver.com/api/auth/export-data")
[ "$EXR" = "200" ]; chk "baixar meus dados com a senha certa entrega (200, obtido $EXR)" $?
EXG=$(vm "curl -s -o /dev/null -w '%{http_code}' -H 'Authorization: Bearer $TOK' https://safracafe.ronaldohomeserver.com/api/auth/export-data")
[ "$EXG" != "200" ]; chk "rota antiga sem senha (GET) não entrega mais (obtido $EXG)" $?
TBF="/usr/app/data/deleted_pids.log"
TB0=$(vm "sudo docker exec safracafe-saas-safracafe-1 sh -c 'wc -l < $TBF 2>/dev/null || echo 0'" | tr -d ' ')
DEL=$(vm "echo '{\"password\":\"SenhaTeste12345\",\"confirmation\":\"EXCLUIR\"}' > /tmp/${PREFIX}-del.json; curl -s -o /dev/null -w '%{http_code}' -X DELETE -H 'Authorization: Bearer $TOK' -H 'Content-Type: application/json' -d @/tmp/${PREFIX}-del.json https://safracafe.ronaldohomeserver.com/api/auth/account; rm -f /tmp/${PREFIX}-del.json")
[ "$DEL" = "200" ]; chk "exclusão pela rota real com senha + EXCLUIR (200, obtido $DEL)" $?
GONE=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users where email='$REG';\""); [ "$GONE" = "0" ]; chk "usuário de teste sumiu do banco pela exclusão" $?
TB1=$(vm "sudo docker exec safracafe-saas-safracafe-1 sh -c 'wc -l < $TBF'" | tr -d ' ')
[ "$TB1" = "$((TB0+1))" ]; chk "exclusão anotou 1 conta apagada no arquivo anônimo ($TB0 -> $TB1 linhas)" $?
TBL=$(vm "sudo docker exec safracafe-saas-safracafe-1 tail -n 1 $TBF")
! echo "$TBL" | grep -q "@"; chk "a anotação não tem e-mail (só identificador e data)" $?
# limpeza: volta o arquivo ao tamanho anterior (a linha do usuário de teste era a última)
vm "sudo docker exec safracafe-saas-safracafe-1 sh -c 'head -n $TB0 $TBF > $TBF.tmp && cat $TBF.tmp > $TBF && rm -f $TBF.tmp'"
TB2=$(vm "sudo docker exec safracafe-saas-safracafe-1 sh -c 'wc -l < $TBF'" | tr -d ' ')
[ "$TB2" = "$TB0" ]; chk "arquivo de contas apagadas voltou ao tamanho de antes ($TB2)" $?
RA=$(vm "sudo docker exec safracafe-saas-safracafe-1 /usr/app/safracafe task users:reapply_deletions 2>&1 | tail -n 1")
echo "$RA" | grep -q "reapply_deletions:"; chk "tarefa de reaplicação roda no ambiente ($RA)" $?
ANTES=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 /usr/app/data/safracafe_production.sqlite \"select count(*) from users;\"")
vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 /usr/app/data/safracafe_production.sqlite \"delete from users where email = '$REG' and id not in (select user_id from farms where user_id is not null);\""
DEPOIS=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 /usr/app/data/safracafe_production.sqlite \"select count(*) from users;\"")
echo "  usuários: $ANTES -> $DEPOIS"
RES=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 /usr/app/data/safracafe_production.sqlite \"select count(*) from users where email like '%${PREFIX}%' or email like 'teste-%@example.com';\""); [ "$RES" = "0" ]; chk "0 usuários de teste restantes" $?
vm "rm -f /tmp/${PREFIX}.eml /tmp/${PREFIX}.json /tmp/zz-bk.sqlite; ls /tmp/${PREFIX}* 2>/dev/null | wc -l" | grep -q '^0$'; chk "arquivos temporários da VM removidos" $?

echo "== 6. SMOKE EXTERNO"
EXT=$(powershell -NoProfile -ExecutionPolicy Bypass -File "$ROOT/scripts/smoke_test_external.ps1" 2>&1 | tr -d '\r')
echo "$EXT" | grep -E "RESULTADO"
echo "$EXT" | grep -qE "RESULTADO: 3[3-9] ok / [01] FALHA"; chk "smoke externo (só admite a :25 local do ISP)" $?

echo "== 7. LIMPEZA DO LOG /admin (somente user_agent ${PREFIX}-*)"
DB="/usr/app/data/safracafe_production.sqlite"
LG=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DB \"select count(*) from admin_access_attempts where user_agent like '${PREFIX}-%';\""); [ "${LG:-0}" -ge 1 ]; chk "smoke externo deixou linha marcada no log /admin ($LG)" $?
vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DB \"delete from admin_access_attempts where user_agent like '${PREFIX}-%';\""
LG2=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DB \"select count(*) from admin_access_attempts where user_agent like '${PREFIX}-%';\""); [ "$LG2" = "0" ]; chk "0 linhas ${PREFIX} restantes no log /admin" $?

echo "== 8. CÓPIA LEGÍVEL DA CONFIGURAÇÃO DO STALWART (sem segredos)"
ADU="$(sec STALWART_ADMIN_USER)"; ADP="$(sec STALWART_ADMIN_PASSWORD)"
EXPO=$( { head -n1 "$ROOT/scripts/export_stalwart_config.sh" | tr -d '\r'; printf '%s\n%s\n' "$ADU" "$ADP"; tail -n +2 "$ROOT/scripts/export_stalwart_config.sh" | tr -d '\r'; } | vm 'bash -s' 2>&1 | tail -n 1)
echo "  $EXPO"
echo "$EXPO" | grep -q "^export: "; chk "export da configuração do Stalwart gerado" $?
EXF=$(echo "$EXPO" | sed -n 's/.*-> //p')
vm "sudo gzip -t '$EXF'"; chk "arquivo exportado é um gzip válido" $?
LEAK=$(vm "sudo zcat '$EXF' | grep -c -F '$ADP' || true")
[ "${LEAK:-1}" = "0" ]; chk "a senha do admin não aparece no arquivo exportado" $?

echo "== 9. SKINS DO ROUNDCUBE (HTTP com test@; termina na skin padrão)"
vm "cat > /tmp/${PREFIX}-skins.php" < "$ROOT/scripts/test_skins.php"
SKN=$(vm "sudo docker cp /tmp/${PREFIX}-skins.php safracafe-mail-roundcube-1:/tmp/${PREFIX}-skins.php; rm -f /tmp/${PREFIX}-skins.php; sudo docker exec -e RU='$TUSER' -e RP='$TPW' safracafe-mail-roundcube-1 php /tmp/${PREFIX}-skins.php; echo EXIT=\$?; sudo docker exec safracafe-mail-roundcube-1 rm -f /tmp/${PREFIX}-skins.php")
while IFS= read -r l; do
  case "$l" in
    "[OK]"*) ok "${l#\[OK\]    }" ;;
    "[FALHA]"*) bad "${l#\[FALHA\] }" ;;
    "skin final:"*) echo "  $l" ;;
  esac
done <<< "$SKN"
echo "$SKN" | grep -q '^EXIT=0$'; chk "skins do Roundcube: todas carregam e test@ voltou à skin padrão" $?

echo "=================================================="
if [ "$FAILS" -eq 0 ]; then echo "🟢 VALIDAÇÃO FINAL: TUDO OK"; else echo "🔴 VALIDAÇÃO FINAL: $FAILS FALHA(S)"; fi
exit "$FAILS"
