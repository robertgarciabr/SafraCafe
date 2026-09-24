#!/bin/bash
set -euo pipefail

# ==============================================================================
# SAFRACAFÉ - BACKUP DOS VOLUMES DA STACK DE MAIL (Stalwart + Roundcube)
#
# NAO para o container stalwart antes do tar. Motivo (2026-09-24): qualquer
# stop/restart/recreate do container stalwart deixa o painel mailadmin
# inacessivel (Connection reset by peer na camada HTTP, causa raiz nao
# identificada - ver RUNBOOK) e NENHUM restart subsequente resolve. Parar
# o container pro backup e pior que o risco de um snapshot do RocksDB
# levemente inconsistente (o proprio WAL do RocksDB se recupera de cortes
# a quente na proxima abertura, igual o SQLite faz). Backup a frio (com
# stop) so deve ser feito manualmente, avaliando o trade-off, nunca no job
# automatico noturno.
# ==============================================================================

BACKUP_DIR="/home/ronal/backups/safracafe-mail"
DATE_STR=$(date +%Y%m%d_%H%M%S)
RETENTION_DAYS=14

VOLUMES=(
  "safracafe_mail_db"
  "safracafe_mail_config"
  "safracafe_mail_data"
  "safracafe_roundcube_db"
  "safracafe_roundcube_config"
)

mkdir -p "${BACKUP_DIR}"

echo "[$(date)] Iniciando backup da stack de mail (a quente, sem parar containers)..."

for VOL in "${VOLUMES[@]}"; do
  ARCHIVE="${BACKUP_DIR}/${VOL}_${DATE_STR}.tar.gz"
  echo "[$(date)] Backup do volume ${VOL}..."
  sudo docker run --rm \
    -v "${VOL}:/data:ro" \
    -v "${BACKUP_DIR}:/backup" \
    alpine tar czf "/backup/$(basename "${ARCHIVE}")" -C /data .
  chmod 600 "${ARCHIVE}"
done

echo "[$(date)] Aplicando política de retenção (${RETENTION_DAYS} dias)..."
find "${BACKUP_DIR}" -name "*.tar.gz" -type f -mtime "+${RETENTION_DAYS}" -delete

TOTAL_SIZE=$(du -sh "${BACKUP_DIR}" | cut -f1)
echo "[$(date)] Backup da stack de mail concluído. Tamanho total em disco: ${TOTAL_SIZE}"
