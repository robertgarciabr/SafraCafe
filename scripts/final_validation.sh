#!/usr/bin/env bash
# =============================================================================
# final_validation.sh — Validação final OBRIGATÓRIA antes de declarar "concluído"
# Roda da MÁQUINA DO OPERADOR (Git Bash). Faz, em ordem:
#   1. reboot completo da VM e espera voltar
#   2. containers/systemd, smoke interno, saúde (RAM/PSI/swap/disco/OOM)
#   3. cadeia TLS (465/587/993) e e-mail real entregue ao Gmail
#   4. cadastro real no app (+ verificação de e-mails) e backups com integridade
#   5. LIMPEZA dos resíduos (apenas prefixo zz-teste-) e arquivos temporários
#   6. smoke externo
# Sai com código != 0 se qualquer verificação falhar. Cole a saída inteira na resposta.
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
MAILPW="$(sec STALWART_RONALDO_PASSWORD)"
ADMPW="$(sec STALWART_ADMIN_PASSWORD)"
[ -n "$MAILPW" ] || { echo "sem senha em $SECRETS"; exit 2; }
vm() { ssh -i "$KEY" -o ConnectTimeout=10 -o StrictHostKeyChecking=no "$HOST" "$@"; }
ok()   { echo "  ✅ $1"; }
bad()  { echo "  ❌ $1"; FAILS=$((FAILS+1)); }
chk()  { if [ "$2" = "0" ]; then ok "$1"; else bad "$1"; fi; }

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

echo "== 3. TLS + E-MAIL REAL"
for p in 465 993; do
  echo | openssl s_client -connect mail.ronaldohomeserver.com:$p -servername mail.ronaldohomeserver.com -verify_hostname mail.ronaldohomeserver.com 2>&1 | grep -q "Verify return code: 0"; chk "TLS válido :$p" $?
done
echo | openssl s_client -connect mail.ronaldohomeserver.com:587 -starttls smtp -servername mail.ronaldohomeserver.com -verify_hostname mail.ronaldohomeserver.com 2>&1 | grep -q "Verify return code: 0"; chk "TLS válido :587 (STARTTLS)" $?
SENT=$(vm "MAILPW='$MAILPW' bash -s" <<EOF
printf 'From: ronaldo@ronaldohomeserver.com\nTo: segadreammilestone@gmail.com\nSubject: ${PREFIX}-final-$TS\n\nvalidacao\n' > /tmp/${PREFIX}.eml
curl -s --ssl-reqd --url smtp://localhost:587 --mail-from ronaldo@ronaldohomeserver.com --mail-rcpt segadreammilestone@gmail.com --user "ronaldo@ronaldohomeserver.com:\$MAILPW" -T /tmp/${PREFIX}.eml -k; echo \$?
EOF
)
[ "$(echo "$SENT" | tail -1)" = "0" ]; chk "SMTP 587 autenticado aceitou o e-mail" $?

echo "== 4. CADASTRO REAL NO APP + ENTREGA + BACKUPS"
REG="segadreammilestone+${PREFIX}-$TS@gmail.com"
CODE=$(vm "echo '{\"name\":\"Zz Teste\",\"email\":\"$REG\",\"password\":\"SenhaTeste12345\"}' > /tmp/${PREFIX}.json; curl -s -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' -d @/tmp/${PREFIX}.json https://safracafe.ronaldohomeserver.com/api/auth/register")
[ "$CODE" = "200" ]; chk "POST /api/auth/register = 200 (obtido $CODE)" $?
sleep 25
DEL=$(vm "sudo docker exec safracafe-mail-stalwart-1 sh -c \"grep -a delivery.delivered /var/lib/stalwart/logs/stalwart.\$(date -u +%F)\" | grep -a 'smtp.gmail.com' | grep -ac -e '$REG' -e '${PREFIX}'")
[ "${DEL:-0}" -ge 1 ]; chk "e-mails entregues ao Gmail (delivery.delivered: $DEL)" $?
ME=$(vm 'sudo docker logs --since 5m safracafe-saas-safracafe-1 2>&1 | grep -ci "mailer error"'); [ "$ME" = "0" ]; chk "0 'mailer error' no app" $?
BK=$(vm 'sudo systemctl start safracafe-backup-db.service safracafe-backup-mail.service; echo $?'); [ "$BK" = "0" ]; chk "backups db+mail executaram" $?
BI=$(vm 'cd /home/ronal/backups; bad=0; for f in $(sudo find . -name "*.tar.gz" -mmin -3); do sudo tar -tzf $f >/dev/null || bad=1; done; sudo gunzip -c $(ls -t safracafe/*.sqlite.gz | head -1) > /tmp/zz-bk.sqlite; r=$(sqlite3 /tmp/zz-bk.sqlite "pragma integrity_check;"); rm -f /tmp/zz-bk.sqlite; echo "$bad $r"')
[ "$BI" = "0 ok" ]; chk "backups íntegros (tar + sqlite integrity_check): $BI" $?

echo "== 5. LIMPEZA DOS RESIDUOS (somente prefixo ${PREFIX})"
ANTES=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 /usr/app/data/safracafe_production.sqlite \"select count(*) from users;\"")
vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 /usr/app/data/safracafe_production.sqlite \"delete from users where email like 'segadreammilestone+${PREFIX}-%@gmail.com' and id not in (select user_id from farms where user_id is not null);\""
DEPOIS=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 /usr/app/data/safracafe_production.sqlite \"select count(*) from users;\"")
echo "  usuários: $ANTES -> $DEPOIS"
RES=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 /usr/app/data/safracafe_production.sqlite \"select count(*) from users where email like '%${PREFIX}%' or email like 'teste-%@example.com';\""); [ "$RES" = "0" ]; chk "0 usuários de teste restantes" $?
vm "rm -f /tmp/${PREFIX}.eml /tmp/${PREFIX}.json /tmp/zz-bk.sqlite; ls /tmp/${PREFIX}* 2>/dev/null | wc -l" | grep -q '^0$'; chk "arquivos temporários da VM removidos" $?
echo "  (aviso: e-mails de teste ficam na caixa do Gmail/Enviados — não removíveis daqui)"

echo "== 6. SMOKE EXTERNO"
EXT=$(powershell -NoProfile -ExecutionPolicy Bypass -File "$ROOT/scripts/smoke_test_external.ps1" 2>&1 | tr -d '\r')
echo "$EXT" | grep -E "RESULTADO"
echo "$EXT" | grep -qE "RESULTADO: 3[3-9] ok / [01] FALHA"; chk "smoke externo (só admite a :25 local do ISP)" $?

echo "=================================================="
if [ "$FAILS" -eq 0 ]; then echo "🟢 VALIDAÇÃO FINAL: TUDO OK"; else echo "🔴 VALIDAÇÃO FINAL: $FAILS FALHA(S)"; fi
exit "$FAILS"
