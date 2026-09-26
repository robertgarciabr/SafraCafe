#!/usr/bin/env bash
# CHECAGEM DE FECHAMENTO: rodar ANTES de dizer que algo está feito (ordem do usuário: testes de
# regressão, limpeza do lixo, varredura das sobras, memória atualizada, dívidas abertas).
# Só LEITURA: não altera nada. Saída != 0 = há pendência que impede dizer "feito".
# Uso (Git Bash da máquina do operador): bash scripts/fechamento.sh
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
KEY="${VM_KEY:-$USERPROFILE/.ssh/google_compute_engine}"
HOST="${VM_HOST:-segadreammilestone_gmail_com@35.199.88.67}"
FALHAS=0
ok()  { echo "  ✅ $1"; }
bad() { echo "  ❌ $1"; FALHAS=$((FALHAS+1)); }
chk() { if [ "$2" = "0" ]; then ok "$1"; else bad "$1"; fi; }

echo "== 1. GIT"
SUJO=$(git status --short | grep -v '^?? .claude/' | wc -l)
[ "$SUJO" = "0" ]; chk "árvore limpa (sem alteração solta): $SUJO arquivo(s)" $?
NAOENV=$(git log origin/main..HEAD --oneline | wc -l)
[ "$NAOENV" = "0" ]; chk "tudo enviado ao GitHub: $NAOENV commit(s) pendente(s)" $?

echo "== 2. CÓDIGO SEM SOBRAS (compila testes sem aviso de código/import sem uso)"
AV=$(cargo build --tests 2>&1 | grep -c "^warning: ")
[ "$AV" = "0" ]; chk "avisos do compilador: $AV" $?

echo "== 3. REFERÊNCIAS A COISAS JÁ REMOVIDAS (lista em scripts/fechamento_obsoletos.txt)"
ACH=0
while IFS= read -r padrao; do
  case "$padrao" in ""|"#"*) continue ;; esac
  N=$(grep -rnE "$padrao" src tests assets config scripts docs README.md AGENTS.md 2>/dev/null \
      | grep -v "scripts/fechamento_obsoletos.txt\|scripts/fechamento.sh\|docs/RUNBOOK.md" | wc -l)
  if [ "$N" != "0" ]; then bad "ainda há $N referência(s) a: $padrao"; ACH=1; fi
done < scripts/fechamento_obsoletos.txt
[ "$ACH" = "0" ] && ok "nenhuma referência a itens removidos"

echo "== 4. MEMÓRIA EM DIA"
ULT_COD=$(git log -1 --format=%h -- src assets config migration Cargo.toml Dockerfile)
if grep -q "$ULT_COD" docs/RUNBOOK.md; then ok "último commit de código ($ULT_COD) está no RUNBOOK"; else bad "último commit de código ($ULT_COD) NÃO está no RUNBOOK (registrar o deploy)"; fi

echo "== 5. VM E RESÍDUOS"
R=$(ssh -i "$KEY" -o ConnectTimeout=10 -o StrictHostKeyChecking=no "$HOST" 'echo "$(sudo docker ps -q | wc -l) $(systemctl --failed --no-legend | wc -l) $(sudo docker images -f dangling=true -q | wc -l) $(ls /tmp | grep -ci zz)"' 2>/dev/null)
set -- $R
[ "${1:-x}" = "7" ]; chk "containers no ar: ${1:-?} (esperado 7)" $?
[ "${2:-x}" = "0" ]; chk "units systemd com falha: ${2:-?}" $?
[ "${3:-x}" = "0" ]; chk "imagens Docker sem tag: ${3:-?}" $?
[ "${4:-x}" = "0" ]; chk "arquivos zz em /tmp da VM: ${4:-?}" $?

echo "== 6. DÍVIDAS TÉCNICAS ABERTAS (seção do RUNBOOK)"
awk '/^## Dívidas técnicas abertas/{f=1;next} /^## /{f=0} f && NF' docs/RUNBOOK.md | sed 's/^/  /'

echo "== 7. LEMBRETE (não dá para checar por script)"
echo "  - rodou cargo test? rodou scripts/final_validation.sh após mudança de código/infra?"
echo "  - mostrou ao usuário o texto que gravou na memória? apagou o lixo do PC (pasta de trabalho, %TEMP%)?"

echo "=================================================="
if [ "$FALHAS" -eq 0 ]; then echo "🟢 FECHAMENTO: SEM PENDÊNCIA"; else echo "🔴 FECHAMENTO: $FALHAS PENDÊNCIA(S)"; fi
exit "$FALHAS"
