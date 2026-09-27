#!/usr/bin/env bash
# Verificação das regras de código/segurança do AGENTS.md que dá para checar por texto. Pode ser
# rodada à mão: bash scripts/regras_codigo.sh. Só LEITURA. Saída 0 = nenhuma violação.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
FALHAS=0
bad() { echo "REGRA VIOLADA: $1"; FALHAS=$((FALHAS+1)); }

# Rotas Axum 0.8: /{id}, nunca :id
grep -rnE '\.add\("[^"]*/:[a-z_]+' src/controllers >/dev/null 2>&1 && bad "rota com :id (usar /{id}): $(grep -rnE '\.add\("[^"]*/:[a-z_]+' src/controllers | head -2 | tr '\n' ' ')"

# Um só .prefix() por arquivo de controller (o último sobrescreve)
for f in src/controllers/*.rs; do
  [ "$(grep -c '\.prefix(' "$f")" -gt 1 ] && bad "mais de um .prefix() em $f"
done

# Um só impl ActiveModelBehavior por entidade (não em _entities/ E no modelo)
for e in src/models/_entities/*.rs; do
  n=$(basename "$e")
  if grep -q "impl ActiveModelBehavior for ActiveModel" "$e" 2>/dev/null && grep -q "impl ActiveModelBehavior for ActiveModel" "src/models/$n" 2>/dev/null; then
    bad "impl ActiveModelBehavior duplicado em $e e src/models/$n"
  fi
done

# Consulta por PID (UUID) nunca com Column::Pid.eq(...)
grep -rn "Column::Pid\.eq(" src >/dev/null 2>&1 && bad "Column::Pid.eq( (usar find_by_pid): $(grep -rn 'Column::Pid\.eq(' src | head -2 | tr '\n' ' ')"

# X-Forwarded-For: nunca o primeiro valor
grep -rnE "split\(','\)\.next\(\)" src >/dev/null 2>&1 && bad "split(',').next() (usar .next_back() no X-Forwarded-For)"

# Rate limiter: parking_lot, nunca std::sync::Mutex
grep -rn "std::sync::Mutex" src >/dev/null 2>&1 && bad "std::sync::Mutex em src (usar parking_lot::Mutex)"

# YAML: ERB <%= %>, nunca {{ }}
grep -nE "\{\{" config/*.yaml >/dev/null 2>&1 && bad "{{ }} em config/*.yaml (usar <%= get_env(...) %>)"

# JWT: default sem '_' e location explícita
grep -nE 'secret:.*default="[^"]*_[^"]*"' config/*.yaml >/dev/null 2>&1 && bad "segredo JWT com '_' em config/*.yaml"
for y in config/development.yaml config/production.yaml config/test.yaml; do
  grep -q "location:" "$y" || bad "auth.jwt.location ausente em $y"
done

# CORS: nunca origem arbitrária
grep -nE 'allow_origins:.*\*|- *"\*"' config/production.yaml >/dev/null 2>&1 && bad "CORS com origem * em config/production.yaml"

# Docker: nunca root
grep -q "^USER appuser" Dockerfile || bad "Dockerfile sem USER appuser"

# Migrations que recriam tabela precisam checar has_table
for m in migration/src/m*.rs; do
  if grep -q "_new" "$m" && grep -q "DROP TABLE" "$m" && ! grep -q "has_table" "$m"; then bad "migration recria tabela sem has_table: $m"; fi
done

# Memória enxuta: orçamento de tamanho (bytes)
[ "$(wc -c < AGENTS.md)" -le 18000 ] || bad "AGENTS.md passou de 18000 bytes ($(wc -c < AGENTS.md)): enxugar antes de commitar"
[ "$(wc -c < docs/RUNBOOK.md)" -le 44500 ] || bad "docs/RUNBOOK.md passou de 44500 bytes ($(wc -c < docs/RUNBOOK.md)): enxugar antes de commitar"

# Segredos: nenhum valor do .agent-secrets.local no que vai ser commitado (só imprime NOMES de chave)
if [ -f .agent-secrets.local ]; then
  DIFF="$(git diff --cached 2>/dev/null)"
  while IFS= read -r linha; do
    case "$linha" in ""|"#"*) continue ;; esac
    k="${linha%%=*}"; v="${linha#*=}"; v="${v%%[[:space:]]#*}"
    echo "$k" | grep -qiE "PASS|KEY|TOKEN|SECRET" || continue
    [ "${#v}" -ge 6 ] || continue
    if printf '%s' "$DIFF" | grep -qF -- "$v"; then bad "valor do segredo $k aparece no que será commitado"; fi
  done < .agent-secrets.local
fi

# Regressão do bug de hoje: NUNCA autocomplete="one-time-code" nas telas de 2FA
# (liga o recurso de OTP-por-SMS do Chromium/Edge, que rouba o foco de volta)
grep -rnE '^\s*<[a-z]+[^/]*autocomplete="one-time-code"' assets/views >/dev/null 2>&1 && bad "autocomplete=one-time-code em assets/views (rouba foco no Edge, ver AGENTS.md/RUNBOOK)"

# hx-boost no body: todo <form method=...> precisa de hx-disable ou hx-post (senão vira GET silencioso)
for f in assets/views/**/*.html; do
  [ -f "$f" ] || continue
  while IFS= read -r linha; do
    echo "$linha" | grep -q 'hx-disable\|hx-post=' && continue
    bad "form sem hx-disable/hx-post em $f: $(echo "$linha" | head -c 80)"
  done < <(grep -nE '<form[^>]*\bmethod=' "$f" 2>/dev/null)
done

# App::truncate: filhas com FK para users ANTES de "users" (senão 401 fantasma nos testes de auth)
if [ -f src/app.rs ]; then
  ORDEM=$(grep -n 'truncate_table' src/app.rs | sed -E 's/.*truncate_table[^"]*"([a-z_]+)".*/\1/')
  POS_USERS=$(echo "$ORDEM" | grep -n '^users$' | head -1 | cut -d: -f1)
  if [ -n "$POS_USERS" ]; then
    TOTAL=$(echo "$ORDEM" | wc -l)
    [ "$POS_USERS" = "$TOTAL" ] || bad "App::truncate: 'users' não é a última tabela truncada em src/app.rs (deve vir depois das filhas)"
  fi
fi

# Nunca .github/ no repo (GitHub Actions/CI de terceiros proibido)
[ -d .github ] && bad ".github/ existe no repo (CI de terceiros proibido pelo AGENTS.md)"

# Navbar oculta em /login e /register: mecanismo central em base.html (por prefixo de URL)
if [ -f assets/views/layouts/base.html ]; then
  grep -q "path.startsWith('/login')" assets/views/layouts/base.html || bad "base.html não oculta navbar em /login"
  grep -q "path.startsWith('/register')" assets/views/layouts/base.html || bad "base.html não oculta navbar em /register"
fi

# Commit mais recente sem Co-Authored-By como TRAILER real (só com ordem expressa)
# — só conta se a linha começa com "Co-Authored-By:", não se o texto só cita a palavra.
if git rev-parse HEAD >/dev/null 2>&1; then
  git log -1 --format=%B | grep -qiE '^Co-Authored-By:' && bad "commit HEAD tem trailer Co-Authored-By (só com ordem expressa do usuário)"
fi

# Regressão da varredura-antes-de-gravar: nenhum TÍTULO DE REGRA (**Nome** no início da
# linha, formato "- **Nome**: ...") duplicado em AGENTS.md/RUNBOOK.md — datas de changelog
# ("**2026-09-25**") não contam, só cabeçalhos de regra/lição.
for mem in AGENTS.md docs/RUNBOOK.md; do
  [ -f "$mem" ] || continue
  DUP=$(grep -oE '^- \*\*[^*]+\*\*' "$mem" | grep -vE '^\- \*\*[0-9]{4}-[0-9]{2}-[0-9]{2}\*\*' | sort | uniq -d)
  [ -n "$DUP" ] && bad "título de regra duplicado em $mem (gravou sem varrer antes): $(echo "$DUP" | head -3 | tr '\n' ' ')"
done

# Regressão de "limpeza imediata": nenhum container de teste (nome com "teste" ou "-local")
# do agente deve sobrar rodando. No Git Bash (onde este script roda) o docker nativo não
# existe no PATH; nesta VM o docker mora no WSL. Checa os dois, nunca só um (senão a
# checagem vira um "passa de graça" silencioso — foi exatamente o furo achado ao testar).
DOCKER_PS=""
if command -v docker >/dev/null 2>&1; then
  DOCKER_PS="$(docker ps --format '{{.Names}}' 2>/dev/null || true)"
elif command -v wsl.exe >/dev/null 2>&1; then
  DOCKER_PS="$(wsl.exe -d Ubuntu -- docker ps --format '{{.Names}}' 2>/dev/null || true)"
fi
if [ -z "$DOCKER_PS" ] && ! command -v docker >/dev/null 2>&1 && ! command -v wsl.exe >/dev/null 2>&1; then
  bad "não consegui checar containers (nem docker nem wsl.exe no PATH) — checagem de limpeza pulada, não confiar no exit 0 pra essa regra"
fi
SOBRA=$(echo "$DOCKER_PS" | grep -iE 'teste|-local' || true)
[ -n "$SOBRA" ] && bad "container de teste ainda rodando (limpeza não foi imediata): $(echo "$SOBRA" | tr '\n' ' ')"

# "Mostrar texto literal gravado": não dá para checar por arquivo se o agente COLOU o texto
# na resposta (isso não fica salvo em nenhum arquivo — é comportamento da conversa, não
# estado do repo). Mitigação real: sempre que este script roda depois de uma gravação, ele
# IMPRIME o diff exato de AGENTS.md/RUNBOOK.md, forçando o texto literal a aparecer na saída
# que o agente já é obrigado a mostrar (não depende de o agente lembrar de colar à parte).
if git rev-parse HEAD >/dev/null 2>&1; then
  DIFF_MEM=$(git diff --unified=0 -- AGENTS.md docs/RUNBOOK.md 2>/dev/null | grep -E '^\+[^+]' || true)
  if [ -n "$DIFF_MEM" ]; then
    echo "--- texto literal alterado em AGENTS.md/RUNBOOK.md (não commitado ainda) ---"
    echo "$DIFF_MEM"
  fi
fi

# "Gravar erro na mesma resposta": mecanizado em verifica_erro_mesma_resposta.py contra o
# transcript real da sessão (JSONL). NÃO trava commit (é informativo, sobre histórico que já
# passou — testado com dado real: mesmo filtrando só Bash/PowerShell/Edit/Write/NotebookEdit,
# conta toda tentativa de investigação como "erro", não só o que virou lição de fato; é
# julgamento editorial, não presença de erro). Roda só se CLAUDE_TRANSCRIPT_PATH existir.
if [ -n "${CLAUDE_TRANSCRIPT_PATH:-}" ] && [ -f "${CLAUDE_TRANSCRIPT_PATH:-}" ] && command -v python >/dev/null 2>&1; then
  python scripts/verifica_erro_mesma_resposta.py "$CLAUDE_TRANSCRIPT_PATH" 2>/dev/null || true
fi

[ "$FALHAS" = "0" ] && echo "regras de código: nenhuma violação"
exit "$FALHAS"
