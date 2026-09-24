#!/bin/bash
set -euo pipefail

# ==============================================================================
# SAFRACAFÉ - LIMPEZA DE LOGS DO STALWART (retencao, evita encher o disco)
# O tracer roda dentro do container, escrevendo em /var/lib/stalwart/logs
# (volume mail_db, persistente). Um arquivo novo por dia (rotacao "Daily").
# ==============================================================================

RETENTION_DAYS=14
CONTAINER_NAME="safracafe-mail-stalwart-1"
LOG_DIR="/var/lib/stalwart/logs"

echo "[$(date)] Limpando logs do Stalwart com mais de ${RETENTION_DAYS} dias..."

sudo docker exec "${CONTAINER_NAME}" find "${LOG_DIR}" -type f -mtime "+${RETENTION_DAYS}" -delete

SIZE=$(sudo docker exec "${CONTAINER_NAME}" du -sh "${LOG_DIR}" 2>/dev/null | cut -f1)
echo "[$(date)] Limpeza concluída. Tamanho atual: ${SIZE}"
