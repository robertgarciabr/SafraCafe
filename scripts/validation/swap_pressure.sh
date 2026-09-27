#!/usr/bin/env bash
# ISOLADO, NUNCA automático: reboot da VM só pra testar pressão de memória/swap depois. Não encadeia com
# checagem de container, backup ou restauração (isso era o "pacote espaguete" antigo). Reboot pelo
# `gcloud` LOCAL (API do Google) — nenhum sudo dentro da VM. Chamar só quando um deploy exigir reiniciar
# containers/docker, nunca como parte de rotina de validação (ordem do usuário).
set -uo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

GCLOUD="${GCLOUD_BIN:-C:\\Users\\ronal\\AppData\\Local\\Google\\Cloud SDK\\google-cloud-sdk\\bin\\gcloud.cmd}"
PROJECT="$(sec GCP_PROJECT)"
ZONE="$(sec GCP_ZONE)"
INSTANCE="$(sec GCP_INSTANCE)"
[ -n "$PROJECT" ] && [ -n "$ZONE" ] && [ -n "$INSTANCE" ] || { echo "sem GCP_PROJECT/GCP_ZONE/GCP_INSTANCE em $SECRETS"; exit 2; }

echo "== RESET DA VM (gcloud, local — sem sudo na VM)"
"$GCLOUD" compute instances reset "$INSTANCE" --project "$PROJECT" --zone "$ZONE" --quiet
chk "gcloud compute instances reset aceito" $?

echo "== aguardando a VM voltar (HTTPS público)"
for _ in $(seq 1 40); do
  [ "$(curl -s -o /dev/null -w '%{http_code}' "$BASE_URL/login")" = "200" ] && break
  sleep 5
done
[ "$(curl -s -o /dev/null -w '%{http_code}' "$BASE_URL/login")" = "200" ]; chk "app respondeu depois do reboot" $?

echo "== pressão de memória/swap (SSH sem sudo — free não precisa de root)"
KEY="${VM_KEY:-$USERPROFILE/.ssh/google_compute_engine}"
HOST="${VM_HOST:-segadreammilestone_gmail_com@35.199.88.67}"
FREE_OUT=$(ssh -i "$KEY" -o ConnectTimeout=10 -o StrictHostKeyChecking=no "$HOST" "free -m")
echo "$FREE_OUT" | sed 's/^/  /'
SWAP=$(echo "$FREE_OUT" | awk '/^Swap:/{print $3}')
[ -n "$SWAP" ] && [ "$SWAP" -le 200 ]; chk "swap <= 200MB logo após o reboot (${SWAP:-?}MB)" $?

resumo "SWAP/MEMÓRIA APÓS REBOOT"
