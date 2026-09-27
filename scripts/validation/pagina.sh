#!/usr/bin/env bash
# Nível "pagina": só HTML/texto/CSS/JS dos templates — smoke externo (páginas e links) + limpeza do log
# /admin. 100% local (PC do operador) + HTTP público; nenhum SSH/VM aqui.
set -uo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

echo "== SMOKE EXTERNO"
EXT=$(powershell -NoProfile -ExecutionPolicy Bypass -File "$ROOT/scripts/smoke_test_external.ps1" 2>&1 | tr -d '\r')
echo "$EXT" | grep -E "RESULTADO"
echo "$EXT" | grep -qE "RESULTADO: 3[3-9] ok / [01] FALHA"; chk "smoke externo (só admite a :25 local do ISP)" $?

echo "== LIMPEZA DO LOG /admin (somente user_agent ${PREFIX}-*, via /qa)"
LG=$(qa_get "/qa/admin-log/count?prefix=${PREFIX}-" | sed -n 's/.*"count":\([0-9]*\).*/\1/p')
[ "${LG:-0}" -ge 1 ]; chk "smoke externo deixou linha marcada no log /admin ($LG)" $?
qa_post "/qa/admin-log/clear" "{\"prefix\":\"${PREFIX}-\"}" >/dev/null
LG2=$(qa_get "/qa/admin-log/count?prefix=${PREFIX}-" | sed -n 's/.*"count":\([0-9]*\).*/\1/p')
[ "$LG2" = "0" ]; chk "0 linhas ${PREFIX} restantes no log /admin" $?

resumo "VALIDAÇÃO pagina"
