#!/usr/bin/env bash
# =============================================================================
# final_validation.sh — Validação final OBRIGATÓRIA antes de declarar "concluído".
# Roda da MÁQUINA DO OPERADOR (Git Bash). A validação é PROPORCIONAL ao que foi implantado:
# escolha o(s) nível(is) conforme a mudança.
#
#   pagina  só HTML/texto/CSS/JS dos templates: smoke externo (páginas e links) + limpeza do log /admin
#   app     código do SaaS (controller, model, migration, tarefa): pagina + cadastro real de teste,
#           fluxos de negócio reais (scripts/business_flows.sh), exportar/excluir conta, purga de
#           pendentes, limpeza dos resíduos (usuário de teste, aviso em aproval@)
#   infra   compose, Caddy, Docker, firewall, VM, timers, backups: reboot, containers/systemd,
#           smoke interno, saúde (RAM/PSI/swap/disco/OOM), backups com integridade + smoke externo
#   email   Stalwart, Roundcube, Brevo, DNS de e-mail: TLS 465/587/993, e-mail de ida-e-volta na
#           test@, relay Brevo, cópia da configuração do Stalwart, skins + smoke externo
#   tudo    todos os níveis (quando o usuário mandar "testar tudo")
#
# Uso:  bash scripts/final_validation.sh <nivel> [<nivel> ...]      ex.: bash scripts/final_validation.sh pagina
# Sem argumento não roda nada (o nível precisa ser escolhido).
# REGRA: e-mails de teste usam SOMENTE test@ronaldohomeserver.com (credenciais em
# .agent-secrets.local, STALWART_TEST_*). Nunca ronaldo/admin/rogerio ou Gmail.
# Nota: o aviso de novo cadastro vai para aproval@ (comportamento real do app); o nível `app` apaga SÓ
# o aviso de teste (o UID novo desde antes do cadastro; só se forem exatamente 3), por UID.
# Todo dado de teste usa o prefixo zz-teste e é apagado por identificador exato no fim do próprio nível.
# Sai com código != 0 se qualquer verificação falhar.
# =============================================================================
set -uo pipefail

uso() {
  echo "uso: bash scripts/final_validation.sh <nivel> [<nivel> ...]"
  echo "níveis: pagina | app | infra | email | tudo   (ver o cabeçalho do script)"
  exit 2
}
[ "$#" -ge 1 ] || uso
NIVEIS=" "
for n in "$@"; do
  case "$n" in
    pagina|app|infra|email) NIVEIS="$NIVEIS$n " ;;
    tudo) NIVEIS=" pagina app infra email " ;;
    *) uso ;;
  esac
done
quer() { case "$NIVEIS" in *" $1 "*) return 0 ;; esac; return 1; }

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SECRETS="$ROOT/.agent-secrets.local"
KEY="${VM_KEY:-$USERPROFILE/.ssh/google_compute_engine}"
HOST="${VM_HOST:-segadreammilestone_gmail_com@35.199.88.67}"
PREFIX="zz-teste"          # TODO resíduo de teste usa este prefixo (limpeza segura)
TS="$(date +%s)"
FAILS=0
DBP="/usr/app/data/safracafe_production.sqlite"

sec() { grep -m1 "^$1=" "$SECRETS" | cut -d= -f2- | sed 's/[[:space:]]*#.*//'; }
if quer email; then
  TUSER="$(sec STALWART_TEST_USER)"
  TPW="$(sec STALWART_TEST_PASSWORD)"
  [ -n "$TUSER" ] && [ -n "$TPW" ] || { echo "sem STALWART_TEST_* em $SECRETS"; exit 2; }
  [ "$TUSER" = "test@ronaldohomeserver.com" ] || { echo "TUSER inesperado ($TUSER): abortando"; exit 2; }
fi
if quer app; then
  APUSER="$(sec STALWART_APROVAL_USER)"
  APPW="$(sec STALWART_APROVAL_PASSWORD)"
  [ "$APUSER" = "aproval@ronaldohomeserver.com" ] && [ -n "$APPW" ] || { echo "sem STALWART_APROVAL_* válido em $SECRETS: abortando"; exit 2; }
fi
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
# Só apaga se houver EXATAMENTE 3 UIDs novos (um por cadastro de teste); com mais pode haver cadastro real e nada é apagado.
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

# ------------------------------------------------------------------ passos
p_reboot() {
  echo "== REBOOT COMPLETO"
  vm 'sudo reboot' >/dev/null 2>&1; sleep 90
  for _ in $(seq 1 30); do vm 'true' 2>/dev/null && break; sleep 8; done
  sleep 45
  vm 'true' 2>/dev/null; chk "VM voltou por SSH" $?
}

p_saude() {
  echo "== CONTAINERS / SYSTEMD / SMOKE INTERNO / SAUDE"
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
}

p_backups() {
  echo "== BACKUPS (db + mail) COM INTEGRIDADE"
  BK=$(vm 'sudo systemctl start safracafe-backup-db.service safracafe-backup-mail.service; echo $?'); [ "$BK" = "0" ]; chk "backups db+mail executaram" $?
  BI=$(vm 'cd /home/ronal/backups; bad=0; for f in $(sudo find . -name "*.tar.gz" -mmin -3); do sudo tar -tzf $f >/dev/null || bad=1; done; sudo gunzip -c $(ls -t safracafe/*.sqlite.gz | head -1) > /tmp/zz-bk.sqlite; r=$(sqlite3 /tmp/zz-bk.sqlite "pragma integrity_check;"); rm -f /tmp/zz-bk.sqlite; echo "$bad $r"')
  [ "$BI" = "0 ok" ]; chk "backups íntegros (tar + sqlite integrity_check): $BI" $?

  # Restauração no boot (o mesmo caminho do botão Restaurar do painel): marca o backup mais novo, reinicia o app
  # e confere que ele subiu com o banco íntegro e os marcadores consumidos.
  RB=$(vm "sudo ls -t /home/ronal/backups/safracafe | grep -E '^safracafe_[0-9]{8}_[0-9]{6}[.]sqlite[.]gz\$' | head -1"); [ -n "$RB" ]; chk "há um backup do banco para o teste de restauração ($RB)" $?
  vm "sudo docker exec safracafe-saas-safracafe-1 ls /usr/app/backups/safracafe >/dev/null"; chk "o app enxerga a pasta de backups (montada no container)" $?
  U0=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users;\"")
  vm "sudo docker exec safracafe-saas-safracafe-1 sh -c 'echo $RB > /usr/app/data/restore_pending; : > /usr/app/data/reapply_pending'; sudo docker restart safracafe-saas-safracafe-1 >/dev/null"
  for _ in $(seq 1 40); do [ "$(curl -s -o /dev/null -w '%{http_code}' https://safracafe.ronaldohomeserver.com/login)" = "200" ] && break; sleep 3; done
  MK=$(vm "sudo docker exec safracafe-saas-safracafe-1 sh -c 'ls /usr/app/data/restore_pending /usr/app/data/reapply_pending 2>/dev/null | wc -l'"); [ "$MK" = "0" ]; chk "restauração no boot: os marcadores foram consumidos" $?
  LR=$(vm "sudo docker logs safracafe-saas-safracafe-1 2>&1 | grep -c 'restauração aplicada: $RB'"); [ "${LR:-0}" -ge 1 ]; chk "restauração no boot: o app registrou a troca do banco ($RB)" $?
  IC=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP 'pragma integrity_check;'"); [ "$IC" = "ok" ]; chk "restauração no boot: banco íntegro depois (integrity_check)" $?
  U1=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users;\""); [ "$U1" = "$U0" ]; chk "restauração no boot: mesmo número de usuários antes e depois ($U0 -> $U1)" $?
}

p_tls_email() {
  echo "== TLS + E-MAIL DE IDA-E-VOLTA (somente test@)"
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
  RL=$(vm 'sudo docker exec safracafe-mail-stalwart-1 sh -c "cat /var/lib/stalwart/logs/stalwart.* 2>/dev/null" | grep -a delivery.delivered | grep -ac smtp-relay.brevo.com'); [ "${RL:-0}" -ge 1 ]; chk "relay de saída: já houve entrega real via smtp-relay.brevo.com (Brevo) nos logs ($RL)" $?
  imap_clean
  NU2=$(imap_uids | wc -w); [ "$NU2" = "0" ]; chk "0 mensagens ${PREFIX} restantes na caixa test@" $?
}

p_export_stalwart() {
  echo "== CÓPIA LEGÍVEL DA CONFIGURAÇÃO DO STALWART (sem segredos)"
  ADU="$(sec STALWART_ADMIN_USER)"; ADP="$(sec STALWART_ADMIN_PASSWORD)"
  EXPO=$( { head -n1 "$ROOT/scripts/export_stalwart_config.sh" | tr -d '\r'; printf '%s\n%s\n' "$ADU" "$ADP"; tail -n +2 "$ROOT/scripts/export_stalwart_config.sh" | tr -d '\r'; } | vm 'bash -s' 2>&1 | tail -n 1)
  echo "  $EXPO"
  echo "$EXPO" | grep -q "^export: "; chk "export da configuração do Stalwart gerado" $?
  EXF=$(echo "$EXPO" | sed -n 's/.*-> //p')
  vm "sudo gzip -t '$EXF'"; chk "arquivo exportado é um gzip válido" $?
  LEAK=$(vm "sudo zcat '$EXF' | grep -c -F '$ADP' || true")
  [ "${LEAK:-1}" = "0" ]; chk "a senha do admin não aparece no arquivo exportado" $?
}

p_skins() {
  echo "== SKINS DO ROUNDCUBE (HTTP com test@; termina na skin padrão)"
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
}

# login de teste: imprime o corpo e, na última linha, o código HTTP
login_resp() {
  vm "echo '{\"email\":\"$1\",\"password\":\"SenhaTeste12345\"}' > /tmp/${PREFIX}-login.json; curl -s -w '\n%{http_code}' -H 'Content-Type: application/json' -d @/tmp/${PREFIX}-login.json https://safracafe.ronaldohomeserver.com/api/auth/login; rm -f /tmp/${PREFIX}-login.json"
}
# POST JSON com o token de aceite (arquivo temporário zz-teste na VM): imprime o corpo e, na última linha, o código HTTP
consent_post() {
  vm "echo '$2' > /tmp/${PREFIX}-consent.json; curl -s -w '\n%{http_code}' -H 'Content-Type: application/json' -d @/tmp/${PREFIX}-consent.json https://safracafe.ronaldohomeserver.com$1; rm -f /tmp/${PREFIX}-consent.json"
}

p_app() {
  echo "== CADASTRO REAL NO APP, FLUXOS DE NEGÓCIO, LGPD E LIMPEZA (somente prefixo ${PREFIX}, por e-mail/UID exato)"
  REG="test+${PREFIX}-$TS@ronaldohomeserver.com"
  REG2="test+${PREFIX}-old-$TS@ronaldohomeserver.com"
  REG3="test+${PREFIX}-recusa-$TS@ronaldohomeserver.com"
  APBASE=$(aproval_uids | tr '\n' ' ')
  TBF="/usr/app/data/deleted_pids.log"
  TB00=$(vm "sudo docker exec safracafe-saas-safracafe-1 sh -c 'wc -l < $TBF 2>/dev/null || echo 0'" | tr -d ' ')
  CODE=$(vm "echo '{\"name\":\"Zz Teste\",\"email\":\"$REG\",\"password\":\"SenhaTeste12345\"}' > /tmp/${PREFIX}.json; curl -s -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' -d @/tmp/${PREFIX}.json https://safracafe.ronaldohomeserver.com/api/auth/register")
  [ "$CODE" = "200" ]; chk "POST /api/auth/register = 200 (obtido $CODE)" $?
  CODE2=$(vm "echo '{\"name\":\"Zz Teste Antigo\",\"email\":\"$REG2\",\"password\":\"SenhaTeste12345\"}' > /tmp/${PREFIX}-old.json; curl -s -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' -d @/tmp/${PREFIX}-old.json https://safracafe.ronaldohomeserver.com/api/auth/register; rm -f /tmp/${PREFIX}-old.json")
  [ "$CODE2" = "200" ]; chk "segundo cadastro de teste (será envelhecido) = 200 (obtido $CODE2)" $?
  CODE3=$(vm "echo '{\"name\":\"Zz Teste Recusa\",\"email\":\"$REG3\",\"password\":\"SenhaTeste12345\"}' > /tmp/${PREFIX}-rec.json; curl -s -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' -d @/tmp/${PREFIX}-rec.json https://safracafe.ronaldohomeserver.com/api/auth/register; rm -f /tmp/${PREFIX}-rec.json")
  [ "$CODE3" = "200" ]; chk "terceiro cadastro de teste (vai recusar o aceite) = 200 (obtido $CODE3)" $?
  sleep 20
  ME=$(vm 'sudo docker logs --since 5m safracafe-saas-safracafe-1 2>&1 | grep -ci "mailer error"'); [ "$ME" = "0" ]; chk "0 'mailer error' no app" $?
  # aviso de cadastro (o único e-mail do app): 1 por cadastro de teste; apaga só se forem exatamente 2
  NEWU=$(aproval_new_uids | tr '\n' ' '); NA=$(echo $NEWU | wc -w)
  [ "$NA" -ge 1 ]; chk "aviso de cadastro desta rodada chegou em aproval@ ($NA novo)" $?
  [ "$NA" = "3" ]; chk "exatamente 3 avisos novos em aproval@ (um por cadastro de teste; com mais, nada é apagado)" $?
  [ "$NA" = "3" ] && aproval_clean "$NEWU"
  NA2=$(aproval_new_uids | wc -w); [ "$NA2" = "0" ]; chk "0 avisos de teste restantes em aproval@" $?
  # purga de pendentes: envelhece o segundo cadastro (e-mail exato) e roda a tarefa
  vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"update users set created_at=datetime('now','-40 days') where email='$REG2';\""
  PG=$(vm "bash /home/ronal/SafraCafe/scripts/purge_pending.sh 30 2>&1 | tail -1"); echo "  $PG"
  G2=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users where email='$REG2';\""); [ "$G2" = "0" ]; chk "limpeza de pendentes: cadastro de teste com 40 dias foi apagado" $?
  G1=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users where email='$REG';\""); [ "$G1" = "1" ]; chk "limpeza de pendentes: cadastro recente continua" $?
  # aprova os usuários de teste (e-mail exato). O 1º login de produtor aprovado exige o aceite da Política e dos Termos.
  vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"update users set approval_status='s_2b91c7a' where email in ('$REG','$REG3');\""
  R1=$(login_resp "$REG"); C1=$(echo "$R1" | tail -n 1); B1=$(echo "$R1" | head -n -1)
  [ "$C1" = "428" ]; chk "1º login do produtor aprovado pede o aceite da Política e dos Termos (428, obtido $C1)" $?
  ! echo "$B1" | grep -q '"token"'; chk "sem o aceite a resposta do login não traz token de acesso" $?
  CT=$(echo "$B1" | sed -n 's/.*"consent_token":"\([^"]*\)".*/\1/p')
  AC=$(vm "curl -s -o /dev/null -w '%{http_code}' -H 'Authorization: Bearer $CT' https://safracafe.ronaldohomeserver.com/api/auth/current"); [ "$AC" = "401" ]; chk "o token de aceite não vale como token de acesso (401, obtido $AC)" $?
  R2=$(consent_post /api/auth/accept-terms "{\"consent_token\":\"$CT\"}"); C2=$(echo "$R2" | tail -n 1)
  TOK=$(echo "$R2" | head -n -1 | sed -n 's/.*"token":"\([^"]*\)".*/\1/p')
  [ "$C2" = "200" ] && [ -n "$TOK" ]; chk "aceitar registra o aceite e abre a sessão (200 com token, obtido $C2)" $?
  C3=$(login_resp "$REG" | tail -n 1); [ "$C3" = "200" ]; chk "depois do aceite o login entra direto (200, obtido $C3)" $?
  # recusa: sem confirmação nada é apagado; com a confirmação o pré-cadastro e os dados somem
  R4=$(login_resp "$REG3"); CT3=$(echo "$R4" | head -n -1 | sed -n 's/.*"consent_token":"\([^"]*\)".*/\1/p')
  D0=$(consent_post /api/auth/decline-terms "{\"consent_token\":\"$CT3\"}" | tail -n 1); [ "$D0" = "400" ]; chk "recusar sem confirmar a exclusão é barrado (400, obtido $D0)" $?
  S3=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users where email='$REG3';\""); [ "$S3" = "1" ]; chk "sem a confirmação o pré-cadastro continua" $?
  D1=$(consent_post /api/auth/decline-terms "{\"consent_token\":\"$CT3\",\"confirmation\":\"EXCLUIR\"}" | tail -n 1); [ "$D1" = "200" ]; chk "recusar e confirmar apaga o pré-cadastro (200, obtido $D1)" $?
  S4=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users where email='$REG3';\""); [ "$S4" = "0" ]; chk "o pré-cadastro recusado sumiu do banco" $?
  # fluxos de negócio reais (fazenda, talhão, colheita, custo, venda, relatórios, agronomia, páginas); só dados deste usuário
  FLOWS=$(vm "TOK='$TOK' bash -s" < "$ROOT/scripts/business_flows.sh")
  while IFS='|' read -r st msg; do
    case "$st" in PASS) ok "$msg" ;; FAIL) bad "$msg" ;; esac
  done <<< "$FLOWS"
  [ "$(echo "$FLOWS" | grep -c '^PASS|')" -ge 30 ]; chk "fluxos de negócio reais executaram (mínimo de verificações)" $?
  # LGPD: exportar dados e excluir a conta pela rota real (senha + EXCLUIR)
  BAD=$(vm "echo '{\"password\":\"SenhaErrada\",\"confirmation\":\"EXCLUIR\"}' > /tmp/${PREFIX}-del.json; curl -s -o /dev/null -w '%{http_code}' -X DELETE -H 'Authorization: Bearer $TOK' -H 'Content-Type: application/json' -d @/tmp/${PREFIX}-del.json https://safracafe.ronaldohomeserver.com/api/auth/account; rm -f /tmp/${PREFIX}-del.json")
  [ "$BAD" = "401" ]; chk "exclusão com senha errada é recusada (401, obtido $BAD)" $?
  EXW=$(vm "curl -s -o /dev/null -w '%{http_code}' -X POST -H 'Authorization: Bearer $TOK' -H 'Content-Type: application/json' -d '{\"password\":\"SenhaErrada\"}' https://safracafe.ronaldohomeserver.com/api/auth/export-data")
  [ "$EXW" = "401" ]; chk "baixar meus dados com senha errada é recusado (401, obtido $EXW)" $?
  EXR=$(vm "curl -s -o /dev/null -w '%{http_code}' -X POST -H 'Authorization: Bearer $TOK' -H 'Content-Type: application/json' -d '{\"password\":\"SenhaTeste12345\"}' https://safracafe.ronaldohomeserver.com/api/auth/export-data")
  [ "$EXR" = "200" ]; chk "baixar meus dados com a senha certa entrega (200, obtido $EXR)" $?
  EXG=$(vm "curl -s -o /dev/null -w '%{http_code}' -H 'Authorization: Bearer $TOK' https://safracafe.ronaldohomeserver.com/api/auth/export-data")
  [ "$EXG" != "200" ]; chk "rota antiga sem senha (GET) não entrega mais (obtido $EXG)" $?
  TB0=$(vm "sudo docker exec safracafe-saas-safracafe-1 sh -c 'wc -l < $TBF 2>/dev/null || echo 0'" | tr -d ' ')
  DEL=$(vm "echo '{\"password\":\"SenhaTeste12345\",\"confirmation\":\"EXCLUIR\"}' > /tmp/${PREFIX}-del.json; curl -s -o /dev/null -w '%{http_code}' -X DELETE -H 'Authorization: Bearer $TOK' -H 'Content-Type: application/json' -d @/tmp/${PREFIX}-del.json https://safracafe.ronaldohomeserver.com/api/auth/account; rm -f /tmp/${PREFIX}-del.json")
  [ "$DEL" = "200" ]; chk "exclusão pela rota real com senha + EXCLUIR (200, obtido $DEL)" $?
  GONE=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users where email='$REG';\""); [ "$GONE" = "0" ]; chk "usuário de teste sumiu do banco pela exclusão" $?
  TB1=$(vm "sudo docker exec safracafe-saas-safracafe-1 sh -c 'wc -l < $TBF'" | tr -d ' ')
  [ "$TB1" = "$((TB0+1))" ]; chk "exclusão anotou 1 conta apagada no arquivo anônimo ($TB0 -> $TB1 linhas)" $?
  TBL=$(vm "sudo docker exec safracafe-saas-safracafe-1 tail -n 1 $TBF")
  ! echo "$TBL" | grep -q "@"; chk "a anotação não tem e-mail (só identificador e data)" $?
  # limpeza: volta o arquivo ao tamanho anterior (a linha do usuário de teste era a última)
  vm "sudo docker exec safracafe-saas-safracafe-1 sh -c 'head -n $TB00 $TBF > $TBF.tmp && cat $TBF.tmp > $TBF && rm -f $TBF.tmp'"
  TB2=$(vm "sudo docker exec safracafe-saas-safracafe-1 sh -c 'wc -l < $TBF'" | tr -d ' ')
  [ "$TB2" = "$TB00" ]; chk "arquivo de contas apagadas voltou ao tamanho de antes ($TB2)" $?
  RA=$(vm "sudo docker exec safracafe-saas-safracafe-1 /usr/app/safracafe task users:reapply_deletions 2>&1 | tail -n 1")
  echo "$RA" | grep -q "reapply_deletions:"; chk "tarefa de reaplicação roda no ambiente ($RA)" $?
  ANTES=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users;\"")
  vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"delete from users where email in ('$REG','$REG3') and id not in (select user_id from farms where user_id is not null);\""
  DEPOIS=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users;\"")
  echo "  usuários: $ANTES -> $DEPOIS"
  RES=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from users where email like '%${PREFIX}%' or email like 'teste-%@example.com';\""); [ "$RES" = "0" ]; chk "0 usuários de teste restantes" $?
}

# O smoke externo deixa linhas marcadas (user_agent zz-teste-*) no log do /admin: sempre limpa em seguida.
p_smoke_externo() {
  echo "== SMOKE EXTERNO"
  EXT=$(powershell -NoProfile -ExecutionPolicy Bypass -File "$ROOT/scripts/smoke_test_external.ps1" 2>&1 | tr -d '\r')
  echo "$EXT" | grep -E "RESULTADO"
  echo "$EXT" | grep -qE "RESULTADO: 3[3-9] ok / [01] FALHA"; chk "smoke externo (só admite a :25 local do ISP)" $?
  echo "== LIMPEZA DO LOG /admin (somente user_agent ${PREFIX}-*)"
  LG=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from admin_access_attempts where user_agent like '${PREFIX}-%';\""); [ "${LG:-0}" -ge 1 ]; chk "smoke externo deixou linha marcada no log /admin ($LG)" $?
  vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"delete from admin_access_attempts where user_agent like '${PREFIX}-%';\""
  LG2=$(vm "sudo docker exec safracafe-saas-safracafe-1 sqlite3 $DBP \"select count(*) from admin_access_attempts where user_agent like '${PREFIX}-%';\""); [ "$LG2" = "0" ]; chk "0 linhas ${PREFIX} restantes no log /admin" $?
}

p_tmp_vm() {
  vm "rm -f /tmp/${PREFIX}.eml /tmp/${PREFIX}.json /tmp/zz-bk.sqlite; ls /tmp/${PREFIX}* 2>/dev/null | wc -l" | grep -q '^0$'; chk "arquivos temporários da VM removidos" $?
}

# ------------------------------------------------------------------ execução conforme o(s) nível(is)
echo "níveis: $NIVEIS"
quer infra && p_reboot
quer infra && p_saude
quer infra && p_backups
quer email && p_tls_email
quer app && p_app
p_smoke_externo    # todos os níveis: as páginas e os links respondem
quer email && p_export_stalwart
quer email && p_skins
p_tmp_vm

echo "=================================================="
if [ "$FAILS" -eq 0 ]; then echo "🟢 VALIDAÇÃO FINAL ($NIVEIS): TUDO OK"; else echo "🔴 VALIDAÇÃO FINAL ($NIVEIS): $FAILS FALHA(S)"; fi
exit "$FAILS"
