#!/usr/bin/env python3
"""Verifica, no transcript real da sessão (JSONL), se todo erro de COMANDO REAL (Bash,
PowerShell, Edit, Write, NotebookEdit — ferramentas que alteram ou executam algo, nunca
clique/screenshot de navegador) foi seguido, ANTES da próxima mensagem do usuário, de uma
gravação em memória (Write/Edit em AGENTS.md ou docs/RUNBOOK.md).

Não trava commit (informativo): erro do passado não dá pra "consertar" retroativamente editando
o transcript. Serve pra medir a contagem e olhar as linhas apontadas quando fizer sentido.

Uso: python scripts/verifica_erro_mesma_resposta.py <caminho_do_transcript.jsonl>
Sempre sai 0 (informativo); imprime a contagem e as primeiras linhas achadas.
Só LEITURA: nunca escreve nada.
"""
import json
import sys

FERRAMENTAS_REAIS = {"Bash", "PowerShell", "Edit", "Write", "NotebookEdit"}


def eh_mensagem_real_do_usuario(obj):
    if obj.get("type") != "user":
        return False
    msg = obj.get("message") or {}
    content = msg.get("content")
    if isinstance(content, str):
        return True
    if isinstance(content, list):
        return not all(
            isinstance(bloco, dict) and bloco.get("type") == "tool_result"
            for bloco in content
        )
    return False


def eh_gravacao_de_memoria(obj):
    if obj.get("type") != "assistant":
        return False
    msg = obj.get("message") or {}
    content = msg.get("content")
    if not isinstance(content, list):
        return False
    for bloco in content:
        if not (isinstance(bloco, dict) and bloco.get("type") == "tool_use"):
            continue
        if bloco.get("name") not in ("Write", "Edit"):
            continue
        caminho = str((bloco.get("input") or {}).get("file_path", "")).replace("\\", "/").upper()
        if caminho.endswith("AGENTS.MD") or caminho.endswith("DOCS/RUNBOOK.MD"):
            return True
    return False


def main():
    if len(sys.argv) != 2:
        print("uso: python scripts/verifica_erro_mesma_resposta.py <transcript.jsonl>")
        return 2
    caminho = sys.argv[1]

    nome_por_tool_use_id = {}
    violacoes = []
    turno_tem_erro_real = False
    turno_tem_gravacao = False
    linha_do_erro = None

    with open(caminho, encoding="utf-8", errors="replace") as f:
        for i, linha in enumerate(f, start=1):
            linha = linha.strip()
            if not linha:
                continue
            try:
                obj = json.loads(linha)
            except json.JSONDecodeError:
                continue

            if obj.get("type") == "assistant":
                msg = obj.get("message") or {}
                for bloco in (msg.get("content") or []):
                    if isinstance(bloco, dict) and bloco.get("type") == "tool_use":
                        nome_por_tool_use_id[bloco.get("id")] = bloco.get("name")

            if eh_mensagem_real_do_usuario(obj):
                if turno_tem_erro_real and not turno_tem_gravacao:
                    violacoes.append(linha_do_erro)
                turno_tem_erro_real = False
                turno_tem_gravacao = False
                linha_do_erro = None

            if obj.get("type") == "user":
                msg = obj.get("message") or {}
                for bloco in (msg.get("content") or []):
                    if not (isinstance(bloco, dict) and bloco.get("type") == "tool_result" and bloco.get("is_error")):
                        continue
                    nome_ferramenta = nome_por_tool_use_id.get(bloco.get("tool_use_id"))
                    if nome_ferramenta in FERRAMENTAS_REAIS and not turno_tem_erro_real:
                        turno_tem_erro_real = True
                        linha_do_erro = i

            if eh_gravacao_de_memoria(obj):
                turno_tem_gravacao = True

        if turno_tem_erro_real and not turno_tem_gravacao:
            violacoes.append(linha_do_erro)

    total = len(violacoes)
    if total == 0:
        print("verifica_erro_mesma_resposta: nenhum erro de comando real sem gravação na mesma resposta")
    else:
        print(f"verifica_erro_mesma_resposta (informativo, não trava): {total} erro(s) de comando real "
              f"sem gravação em AGENTS.md/RUNBOOK.md antes do próximo turno do usuário "
              f"(linhas do transcript: {', '.join(str(v) for v in violacoes[:10])})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
