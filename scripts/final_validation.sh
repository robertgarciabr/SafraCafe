#!/usr/bin/env bash
# Despachante fino: só interpreta o nível e chama o arquivo certo em scripts/validation/. Nenhuma
# checagem mora aqui (evita rodar um mundo de código pra uma simples edição de página). Sem sudo/docker
# na VM em nenhum nível; root na VM foi autorizado para deploy (ver AGENTS.md). Reboot de VM é script separado e manual
# (scripts/validation/swap_pressure.sh), nunca parte automática de nível nenhum.
#
#   pagina  smoke externo + limpeza do log /admin
#   app     cadastro real de teste, fluxos de negócio, LGPD, purga de pendentes, limpeza
#   email   TLS, ida-e-volta na test@, relay Brevo (via mailbkp)
#   infra   backup com integridade + restauração no boot — REINICIA O CONTAINER safracafe, pede
#           confirmação interativa; NUNCA entra em "tudo" sozinho
#   tudo    pagina + app + email (infra fica de fora: exige confirmação explícita, chame separado)
#
# Uso: bash scripts/final_validation.sh <nivel> [<nivel> ...]
set -uo pipefail
DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/validation"

uso() {
  echo "uso: bash scripts/final_validation.sh <nivel> [<nivel> ...]"
  echo "níveis: pagina | app | email | infra | tudo"
  exit 2
}
[ "$#" -ge 1 ] || uso

NIVEIS=()
for n in "$@"; do
  case "$n" in
    pagina|app|email|infra) NIVEIS+=("$n") ;;
    tudo) NIVEIS=(pagina app email) ;;
    *) uso ;;
  esac
done

TOTAL_FAILS=0
for n in "${NIVEIS[@]}"; do
  echo "###### NÍVEL: $n ######"
  bash "$DIR/$n.sh"
  TOTAL_FAILS=$((TOTAL_FAILS + $?))
done

echo "=================================================="
if [ "$TOTAL_FAILS" -eq 0 ]; then echo "🟢 VALIDAÇÃO FINAL (${NIVEIS[*]}): TUDO OK"; else echo "🔴 VALIDAÇÃO FINAL (${NIVEIS[*]}): $TOTAL_FAILS FALHA(S)"; fi
exit "$TOTAL_FAILS"
