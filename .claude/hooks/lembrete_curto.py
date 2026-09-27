#!/usr/bin/env python3
"""UserPromptSubmit: junta ao contexto do agente, a cada mensagem do usuario, o lembrete da regra
"respostas SEMPRE CURTAS". Custa poucos tokens e age ANTES de o agente escrever (nao reescreve nada)."""
print("LEMBRETE DO USUARIO: resposta final em ate 3 frases (500 caracteres), fato principal primeiro, sem lista de fechamento. Termine com 'Pendencias:'. Pendencia e SO pedido do usuario ainda nao cumprido (liste so a primeira; as demais quando ela for resolvida). Se nao houver, escreva 'Pendencias: nenhuma'. Aviso sem efeito, limitacao ou ideia sua NAO e pendencia. Alteracao so com ordem expressa (o guarda de escopo nega o resto).")
