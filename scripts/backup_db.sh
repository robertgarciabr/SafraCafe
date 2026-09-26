#!/bin/bash
set -euo pipefail

# ==============================================================================
# SAFRACAFÉ - SCRIPT AUTOMATIZADO DE BACKUP DA BASE DE DADOS SQLITE (WAL)
# Executa snapshot online consistente (.backup) e compactação com gzip
# ==============================================================================

BACKUP_DIR="/home/ronal/backups/safracafe"
DATA_DIR="/home/ronal/SafraCafe"
CONTAINER_NAME="safracafe-saas-safracafe-1"
DB_PATH="/usr/app/data/safracafe_production.sqlite"
DATE_STR=$(date +%Y%m%d_%H%M%S)
BACKUP_FILE="${BACKUP_DIR}/safracafe_${DATE_STR}.sqlite"
GZ_FILE="${BACKUP_FILE}.gz"
RETENTION_DAYS=14

mkdir -p "${BACKUP_DIR}"

echo "[$(date)] Iniciando backup do banco de dados SafraCafé..."

# Executa o backup consistente a quente via sqlite3 dentro do container ou via sqlite3 local
if sudo docker ps --format '{{.Names}}' | grep -q "${CONTAINER_NAME}"; then
    echo "[$(date)] Realizando .backup atômico online via container..."
    sudo docker exec "${CONTAINER_NAME}" sqlite3 "${DB_PATH}" ".backup '/tmp/backup_temp.sqlite'"
    sudo docker cp "${CONTAINER_NAME}:/tmp/backup_temp.sqlite" "${BACKUP_FILE}"
    sudo docker exec "${CONTAINER_NAME}" rm -f /tmp/backup_temp.sqlite
else
    # Fallback se executado no host com acesso direto ao volume docker
    VOLUME_FILE=$(sudo find /var/lib/docker/volumes/ -name "safracafe_production.sqlite" 2>/dev/null | head -n 1 || true)
    if [ -n "${VOLUME_FILE}" ] && [ -f "${VOLUME_FILE}" ]; then
        echo "[$(date)] Realizando backup direto a partir do volume host..."
        sqlite3 "${VOLUME_FILE}" ".backup '${BACKUP_FILE}'"
    else
        echo "[$(date)] ERRO: Não foi possível localizar a base de dados para backup!" >&2
        exit 1
    fi
fi

# Compacta com gzip nível 9
echo "[$(date)] Compactando snapshot do banco com gzip -9..."
gzip -9 "${BACKUP_FILE}"

# Permissões restritas
chmod 600 "${GZ_FILE}"
# O painel admin (usuário 10001 do container do app) lista, apaga e restaura estes backups
chown 10001:10001 "${GZ_FILE}"

# Remove backups com mais de RETENTION_DAYS dias
echo "[$(date)] Aplicando política de retenção (${RETENTION_DAYS} dias)..."
find "${BACKUP_DIR}" -name "safracafe_*.sqlite.gz" -type f -mtime +${RETENTION_DAYS} -delete

BACKUP_SIZE=$(ls -lh "${GZ_FILE}" | awk '{print $5}')
echo "[$(date)] Backup concluído com sucesso: ${GZ_FILE} (${BACKUP_SIZE})"
