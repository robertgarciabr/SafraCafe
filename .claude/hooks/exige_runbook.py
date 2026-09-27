#!/usr/bin/env python3
"""PreToolUse (Bash/PowerShell): nega comando de infra ate o RUNBOOK ter sido lido na sessao.

- So atua em comandos de infra: ssh, scp, gcloud, docker, wsl.
- Libera se a transcricao da sessao ja tem uma leitura (ferramenta Read) de docs/RUNBOOK.md.
- Nao pede confirmacao ao usuario: a recusa (exit 2) e uma mensagem para o agente.
- Limite: so prova que o arquivo foi aberto, nao que o conteudo foi usado; apos compactacao
  da conversa a leitura pode ter saido do contexto e ainda constar na transcricao.
"""
import json
import re
import sys

INFRA = re.compile(r"(^|[\s;&|(])(ssh|scp|gcloud|docker|wsl(\.exe)?)(\s|$)", re.I)


def leu_runbook(caminho):
    if not caminho:
        return False
    try:
        with open(caminho, encoding="utf-8", errors="replace") as f:
            for linha in f:
                if "RUNBOOK" not in linha or '"tool_use"' not in linha:
                    continue
                try:
                    o = json.loads(linha)
                except Exception:
                    continue
                msg = o.get("message") or {}
                cont = msg.get("content") if isinstance(msg, dict) else None
                if not isinstance(cont, list):
                    continue
                for it in cont:
                    if (isinstance(it, dict) and it.get("type") == "tool_use"
                            and it.get("name") == "Read"):
                        fp = str((it.get("input") or {}).get("file_path", ""))
                        if fp.replace("\\", "/").lower().endswith("docs/runbook.md"):
                            return True
    except Exception:
        return True   # se nao der para ler a transcricao, nao bloqueia (falha aberta)
    return False


def main():
    try:
        sys.stderr.reconfigure(encoding="utf-8")
    except Exception:
        pass
    try:
        dados = json.load(sys.stdin)
    except Exception:
        return 0
    if dados.get("tool_name") not in ("Bash", "PowerShell"):
        return 0
    cmd = (dados.get("tool_input") or {}).get("command", "")
    if not INFRA.search(cmd):
        return 0
    if leu_runbook(dados.get("transcript_path")):
        return 0
    sys.stderr.write(
        "BLOQUEADO pelo hook do projeto: comando de infra antes de ler o RUNBOOK. "
        "Leia docs/RUNBOOK.md com a ferramenta Read (AGENTS.md: leitura obrigatória antes de infra), "
        "cite na explicação o que ele diz sobre a tarefa e repita o comando.\n"
    )
    return 2


if __name__ == "__main__":
    sys.exit(main())
