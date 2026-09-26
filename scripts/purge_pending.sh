#!/usr/bin/env bash
# Apaga cadastros PENDENTES criados ha mais de 30 dias (LGPD: minimizacao). Nunca toca em aprovados
# ou suspensos. Roda no container do app pela tarefa `users:purge_pending`.
# Instalado como safracafe-purge-pending.timer (diario, 03:45).
set -euo pipefail
DAYS="${1:-30}"
sudo docker exec safracafe-saas-safracafe-1 /usr/app/safracafe task users:purge_pending "days:${DAYS}"
