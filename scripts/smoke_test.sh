#!/usr/bin/env bash
# =============================================================================
# smoke_test.sh — Teste de Sobrevivência Interno da VM
# Roda DENTRO da VM após qualquer evento de reboot/restart/deploy.
# Faz snapshot de recursos ANTES e DEPOIS — compara pressão de RAM/CPU.
# Testa: containers, portas locais, conectividade interna entre serviços.
# Uso: sudo bash /home/ronal/SafraCafe/scripts/smoke_test.sh
# =============================================================================
set -euo pipefail

PASS=0
FAIL=0
FAILURES=()

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SNAP_BEFORE="/tmp/vm_snap_before_$(date +%s).json"

# ---------------------------------------------------------------------------
# SNAPSHOT PRÉ-TESTE: saúde e pressão de RAM antes de qualquer teste
# ---------------------------------------------------------------------------
echo ""
echo "════════════════════════════════════════════════════════"
echo "  📸 SNAPSHOT DE RECURSOS — ANTES DOS TESTES"
echo "════════════════════════════════════════════════════════"
bash "$SCRIPT_DIR/vm_resources.sh" --save "$SNAP_BEFORE" || true

GREEN="\033[0;32m"
RED="\033[0;31m"
YELLOW="\033[0;33m"
CYAN="\033[0;36m"
RESET="\033[0m"

check() {
    local label="$1"
    local cmd="$2"
    if eval "$cmd" &>/dev/null; then
        echo -e "  ${GREEN}✅ $label${RESET}"
        ((PASS++)) || true
    else
        echo -e "  ${RED}❌ $label${RESET}"
        FAILURES+=("$label")
        ((FAIL++)) || true
    fi
}

check_http() {
    local label="$1"
    local url="$2"
    local expected="${3:-200}"
    local actual
    actual=$(curl -s -o /dev/null -w "%{http_code}" --max-time 10 "$url" 2>/dev/null || echo "000")
    if [ "$actual" = "$expected" ]; then
        echo -e "  ${GREEN}✅ $label (HTTP $actual)${RESET}"
        ((PASS++)) || true
    else
        echo -e "  ${RED}❌ $label (esperado $expected, obtido $actual)${RESET}"
        FAILURES+=("$label [HTTP $actual != $expected]")
        ((FAIL++)) || true
    fi
}

echo -e "\n${CYAN}=== CONTAINERS (ambos os stacks) ===${RESET}"
for container in \
    "safracafe-saas-caddy-1" \
    "safracafe-saas-safracafe-1" \
    "safracafe-saas-smtp-proxy-1" \
    "safracafe-mail-caddy-mail-1" \
    "safracafe-mail-roundcube-1" \
    "safracafe-mail-stalwart-1" \
    "safracafe-mail-web-1"
do
    check "$container UP e Running" \
        "docker inspect -f '{{.State.Running}}' $container 2>/dev/null | grep -q true"
done

echo -e "\n${CYAN}=== PORTAS PUBLICADAS NO HOST ===${RESET}"
check "Porta 80  (HTTP Caddy SaaS)"        "ss -tlnp | grep -q ':80 '"
check "Porta 443 (HTTPS Caddy SaaS)"       "ss -tlnp | grep -q ':443 '"
check "Porta 9443 (HTTPS Caddy Mail)"      "ss -tlnp | grep -q ':9443 '"
check "Porta 8443 (HTTPS Caddy Mail alt)"  "ss -tlnp | grep -q ':8443 '"
check "Porta 25  (SMTP Inbound)"           "ss -tlnp | grep -q ':25 '"
check "Porta 465 (SMTPS)"                  "ss -tlnp | grep -q ':465 '"
check "Porta 587 (Submission STARTTLS)"    "ss -tlnp | grep -q ':587 '"
check "Porta 993 (IMAPS)"                  "ss -tlnp | grep -q ':993 '"

echo -e "\n${CYAN}=== CONECTIVIDADE INTERNA (container → container) ===${RESET}"
check "SaaS: caddy → safracafe:8080 (HTTP 200)" \
    "docker exec safracafe-saas-caddy-1 wget -q -T5 -O/dev/null http://safracafe:8080"

check "Mail: caddy-mail → roundcube:80 (HTTP 200)" \
    "docker exec safracafe-mail-caddy-mail-1 wget -q -T5 -O/dev/null http://roundcube:80"

check "Mail: caddy-mail → stalwart:8080 disponível" \
    "docker exec safracafe-mail-caddy-mail-1 sh -c 'wget -q -T5 -O/dev/null http://stalwart:8080 || wget -q -T5 -O/dev/null http://stalwart:8080 2>&1 | grep -qv connection'"

check "Mail: roundcube → stalwart IMAPS:993 (TLS handshake)" \
    "docker exec safracafe-mail-roundcube-1 sh -c \
     'echo QUIT | openssl s_client -connect stalwart:993 2>&1 | grep -q \"BEGIN CERTIFICATE\"'"

# Valida que o handshake TLS entrega certificado (nao depende do emissor:
# autoassinado/rcgen ou Let's Encrypt). Roundcube tem openssl; o smtp-proxy
# (alpine/socat) NAO tem, entao 465 e testado a partir do roundcube (mesma
# rede mailnet). O teste definitivo de 465 e o envio real do app (registro).
check "Mail: roundcube → stalwart SMTP:587 (STARTTLS)" \
    "docker exec safracafe-mail-roundcube-1 sh -c \
     'echo QUIT | openssl s_client -connect stalwart:587 -starttls smtp 2>&1 | grep -q \"BEGIN CERTIFICATE\"'"

check "Mail: roundcube → stalwart SMTPS:465 (TLS handshake)" \
    "docker exec safracafe-mail-roundcube-1 sh -c \
     'echo QUIT | openssl s_client -connect stalwart:465 2>&1 | grep -q \"BEGIN CERTIFICATE\"'"

echo -e "\n${CYAN}=== HTTP INTERNO (respostas esperadas) ===${RESET}"
# Testa via rede interna Docker usando o próprio Caddy como proxy
check_http "SafraCafe via Caddy-SaaS (HTTP interno)" \
    "http://localhost" "308"   # Caddy redireciona HTTP->HTTPS com 308 (permanente, preserva metodo)

check "Stalwart saudável (healthcheck Docker)" \
    "docker inspect --format='{{.State.Health.Status}}' safracafe-mail-stalwart-1 2>/dev/null | grep -qE 'healthy|starting'"

echo -e "\n${CYAN}=== HONEYPOT /admin ===${RESET}"
# Via HTTP puro o Caddy redireciona para HTTPS antes (308). O 307 real do
# honeypot (Rick Roll) e validado por HTTPS em smoke_test_external.ps1.
check_http "SafraCafe /admin (HTTP→HTTPS 308; honeypot 307 no teste externo)" \
    "http://localhost/admin" "308"

echo -e "\n${CYAN}=== VOLUMES PERSISTENTES ===${RESET}"
check "Volume app_data montado (SQLite existe)" \
    "docker exec safracafe-saas-safracafe-1 test -f /usr/app/data/safracafe_production.sqlite"

check "Volume mail_data montado (Stalwart data dir)" \
    "docker exec safracafe-mail-stalwart-1 test -d /opt/stalwart-mail"

check "Volume roundcube_db montado" \
    "docker exec safracafe-mail-roundcube-1 test -d /var/roundcube/db"

echo -e "\n${CYAN}=== LOGS: últimas anomalias ===${RESET}"
echo -e "${YELLOW}  [SafraCafe app — últimas 5 linhas de log]:${RESET}"
docker logs --tail 5 safracafe-saas-safracafe-1 2>&1 | sed 's/^/    /'

echo -e "${YELLOW}  [Roundcube — últimas 5 linhas de log]:${RESET}"
docker logs --tail 5 safracafe-mail-roundcube-1 2>&1 | sed 's/^/    /'

# ---------------------------------------------------------------------------
echo ""
echo "============================================="
if [ "$FAIL" -eq 0 ]; then
    echo -e "${GREEN}🟢 RESULTADO: $PASS verificações OK — TUDO SAUDÁVEL${RESET}"
else
    echo -e "${RED}🔴 RESULTADO: $PASS ok / $FAIL FALHAS:${RESET}"
    for f in "${FAILURES[@]}"; do
        echo -e "  ${RED}• $f${RESET}"
    done
fi
echo "============================================="

# ---------------------------------------------------------------------------
# SNAPSHOT PÓS-TESTE: comparativo de recursos antes vs depois
# ---------------------------------------------------------------------------
echo ""
echo "════════════════════════════════════════════════════════"
echo "  📸 SNAPSHOT DE RECURSOS — DEPOIS DOS TESTES"
echo "════════════════════════════════════════════════════════"
bash "$SCRIPT_DIR/vm_resources.sh" --diff "$SNAP_BEFORE" || true

# Limpar snapshot temporário
rm -f "$SNAP_BEFORE" 2>/dev/null || true

exit "$FAIL"
