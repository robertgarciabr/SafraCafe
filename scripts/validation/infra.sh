#!/usr/bin/env bash
# Nível "infra": backup do banco com integridade + restauração no boot. AVISO: este nível REINICIA O
# CONTAINER `safracafe` (não a VM, não outros containers, não via docker exec — o próprio app pede pra
# sair e o `restart: always` do compose sobe ele de novo, igual o botão "Restaurar" do painel). Nunca
# roda dentro de "tudo" nem de nenhum outro nível: só quando chamado por nome, e só se você autorizar.
set -uo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

echo "== BACKUP COM INTEGRIDADE"
CR=$(qa_infra_post "/qa/backups/create" "")
echo "  $CR"
echo "$CR" | grep -q '"ok":true'; chk "backup criado (via /qa/backups/create)" $?
NOME=$(echo "$CR" | sed -n 's/.*"nome":"\([^"]*\)".*/\1/p')
[ -n "$NOME" ]; chk "nome do backup recebido ($NOME)" $?

VR=$(qa_get "/qa/backups/verify?name=$NOME")
echo "  $VR"
echo "$VR" | grep -q '"ok":true'; chk "integridade do backup (abre + integrity_check + tabela users)" $?

echo "== RESTAURAÇÃO NO BOOT (REINICIA O CONTAINER safracafe)"
echo -n "Confirma reiniciar o container safracafe agora pra testar a restauração? [s/N] "
read -r CONF
if [ "${CONF,,}" != "s" ]; then
  echo "cancelado pelo operador; nível infra incompleto (sem o teste de restauração)"
  resumo "VALIDAÇÃO infra (parcial, restauração pulada)"
fi

RS=$(qa_infra_post "/qa/backups/restore" "{\"name\":\"$NOME\"}")
echo "  $RS"
echo "$RS" | grep -q '"ok":true'; chk "restauração marcada e reinício disparado" $?
echo "aguardando o app voltar..."
for _ in $(seq 1 40); do
  [ "$(curl -s -o /dev/null -w '%{http_code}' "$BASE_URL/login")" = "200" ] && break
  sleep 3
done
ST=$(qa_get "/qa/status")
echo "$ST" | grep -q '"ok":true'; chk "app voltou depois da restauração" $?

resumo "VALIDAÇÃO infra"
