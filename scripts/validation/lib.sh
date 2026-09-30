#!/usr/bin/env bash
# Helpers comuns aos scripts de scripts/validation/*.sh. Sem sudo/docker na VM durante a validação
# (root foi autorizado para deploy; ver AGENTS.md). O que antes era `docker exec sqlite3` agora é HTTP nos endpoints /qa/* do próprio app
# (token X-Qa-Token, bloqueados fora de teste/homologação — ver src/controllers/qa.rs).
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SECRETS="$ROOT/.agent-secrets.local"
BASE_URL="${SAFRACAFE_URL:-https://safracafe.ronaldohomeserver.com}"
PREFIX="zz-teste"
TS="$(date +%s)"
FAILS=0

sec() { grep -m1 "^$1=" "$SECRETS" | cut -d= -f2- | sed 's/[[:space:]]*#.*//'; }
QA_TOKEN="$(sec QA_TOKEN)"
QA_INFRA_TOKEN="$(sec QA_INFRA_TOKEN)"

ok()  { echo "  ✅ $1"; }
bad() { echo "  ❌ $1"; FAILS=$((FAILS+1)); }
chk() { if [ "$2" = "0" ]; then ok "$1"; else bad "$1"; fi; }

# "+" no e-mail (test+zz-teste-...) vira espaço em query string sem escapar: sempre passar o e-mail por
# aqui antes de montar a URL de um GET.
urlenc_email() { printf '%s' "$1" | sed 's/+/%2B/g'; }

# GET/POST em /qa/* (LEITURA quando GET, ALTERA quando POST — sempre teste, nunca dado real)
qa_get()  { curl -s -H "X-Qa-Token: $QA_TOKEN" "$BASE_URL$1"; }
qa_post() { curl -s -H "X-Qa-Token: $QA_TOKEN" -H "Content-Type: application/json" -d "$2" "$BASE_URL$1"; }
qa_infra_post() {
  [ -n "$QA_INFRA_TOKEN" ] || { echo "QA_INFRA_TOKEN ausente em $SECRETS" >&2; return 1; }
  curl -s -H "X-Qa-Infra-Token: $QA_INFRA_TOKEN" -H "Content-Type: application/json" -d "$2" "$BASE_URL$1"
}

resumo() {
  echo "=================================================="
  if [ "$FAILS" -eq 0 ]; then echo "🟢 $1: TUDO OK"; else echo "🔴 $1: $FAILS FALHA(S)"; fi
  exit "$FAILS"
}
