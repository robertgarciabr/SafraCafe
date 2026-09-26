#!/usr/bin/env bash
# Fluxos de negócio REAIS do SaaS, pelo HTTPS público. Roda NA VM, chamado pelo final_validation.sh, que
# passa o token do usuário de teste (zz-teste) em TOK. Cria só dados desse usuário: a exclusão da conta,
# feita no fim do final_validation.sh, apaga tudo em cascata. Saída: "PASS|texto" ou "FAIL|texto" por linha.
set -u
B="https://safracafe.ronaldohomeserver.com"
T="$(mktemp)"
trap 'rm -f "$T"' EXIT

# call METODO CAMINHO [CORPO_JSON] -> imprime o código HTTP; o corpo da resposta fica em $T
call() {
  if [ -n "${3:-}" ]; then
    curl -s -o "$T" -w '%{http_code}' -X "$1" -H "Authorization: Bearer $TOK" -H 'Content-Type: application/json' -d "$3" "$B$2"
  else
    curl -s -o "$T" -w '%{http_code}' -X "$1" -H "Authorization: Bearer $TOK" "$B$2"
  fi
}
rid() { sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p' "$T" | head -1; }
eq() { if [ "$2" = "$3" ]; then echo "PASS|$1 ($3)"; else echo "FAIL|$1 (esperado $2, obtido $3)"; fi; }
has() {
  if grep -q -- "$2" "$T"; then echo "PASS|$1"; else echo "FAIL|$1 (não achei '$2' na resposta)"; fi
}

eq "sem login, POST /farms/api/farms é recusado" 401 "$(curl -s -o /dev/null -w '%{http_code}' -X POST -H 'Content-Type: application/json' -d '{}' "$B/farms/api/farms")"

# ---- cadeia de posse: fazenda > talhão > colheita > venda
c=$(call POST /farms/api/farms '{"name":"Zz Fazenda","municipality":"Alegre","total_area":30.0}'); eq "cria fazenda" 200 "$c"; F=$(rid)
c=$(call POST /plots/api/plots "{\"name\":\"Zz Talhao\",\"area\":5.0,\"variety\":\"Conilon\",\"farm_id\":${F:-0}}"); eq "cria talhão" 200 "$c"; P=$(rid)
c=$(call POST /harvests/api/harvests "{\"plot_id\":${P:-0},\"year\":\"2024\",\"bags_harvested\":100}"); eq "cria colheita (100 sacas)" 200 "$c"; H=$(rid)
c=$(call POST /costs/api/costs "{\"category\":\"Insumo\",\"amount\":500.0,\"date\":\"2024-01-01\",\"farm_id\":${F:-0},\"plot_id\":null}"); eq "cria custo (sem talhão)" 200 "$c"
c=$(call POST /costs/api/costs "{\"category\":\"Insumo\",\"amount\":10.0,\"date\":\"2024-01-02\",\"farm_id\":${F:-0},\"plot_id\":0}"); eq "custo com talhão inexistente é recusado" 404 "$c"
c=$(call POST /api/buyers '{"name":"Zz Comprador","buyer_type":"Cooperativa","contact":"Zz","municipality":"Alegre"}'); eq "cria comprador" 201 "$c"; BY=$(rid)
c=$(call POST /api/sales "{\"bags_sold\":50,\"price\":1200.0,\"date\":\"2024-06-01\",\"harvest_id\":${H:-0},\"buyer_id\":${BY:-0}}"); eq "cria venda (50 de 100 sacas)" 201 "$c"; S=$(rid)

# ---- regras de negócio e validação no backend
c=$(call POST /api/sales "{\"bags_sold\":60,\"price\":1200.0,\"date\":\"2024-06-02\",\"harvest_id\":${H:-0},\"buyer_id\":${BY:-0}}"); eq "venda acima do saldo (50+60 > 100) é recusada" 400 "$c"
c=$(call POST /api/sales "{\"bags_sold\":0,\"price\":1200.0,\"date\":\"2024-06-02\",\"harvest_id\":${H:-0},\"buyer_id\":${BY:-0}}"); eq "venda com 0 sacas é recusada" 400 "$c"
c=$(call POST /api/sales "{\"bags_sold\":1,\"price\":-5.0,\"date\":\"2024-06-02\",\"harvest_id\":${H:-0},\"buyer_id\":${BY:-0}}"); eq "venda com preço negativo é recusada" 400 "$c"
c=$(call POST /api/sales "{\"bags_sold\":\"abc\",\"price\":1200.0,\"date\":\"2024-06-02\",\"harvest_id\":${H:-0},\"buyer_id\":${BY:-0}}"); eq "venda com texto no campo numérico é recusada" 422 "$c"

# ---- leituras e relatórios
c=$(call GET /api/sales); eq "lista vendas" 200 "$c"; has "a venda criada aparece na lista" '1200'
c=$(call GET /api/sales/summary); eq "resumo de vendas" 200 "$c"
c=$(call GET /api/buyers); eq "lista compradores" 200 "$c"; has "o comprador criado aparece" 'Zz Comprador'
c=$(call GET /api/dashboard/metrics); eq "métricas do painel" 200 "$c"; has "métricas trazem custo médio por saca" 'avg_cost_per_bag'
c=$(call GET /api/reports/costs.csv); eq "CSV de custos" 200 "$c"; has "CSV de custos traz o custo criado" 'Insumo'
c=$(call GET /api/reports/sales.csv); eq "CSV de vendas" 200 "$c"; has "CSV de vendas traz o cabeçalho" 'id,data,colheita_id'
c=$(call GET /api/reports/harvests.csv); eq "CSV de colheitas" 200 "$c"
c=$(call GET /api/reports/lcdpr.txt); eq "relatório LCDPR" 200 "$c"
c=$(call GET '/api/price-quotes/history?days=30'); eq "histórico de cotações" 200 "$c"

# ---- agronomia (cálculos com resultado conhecido)
c=$(call POST /api/agronomy/calagem '{"v1_percent":35.0,"ctc_t":8.0,"target_v2_percent":60.0,"prnt_percent":85.0,"area_ha":3.0}'); eq "calagem" 200 "$c"; has "calagem: 2,35 t/ha" '2.35'
c=$(call POST /api/agronomy/adubacao '{"coffee_type":"Conilon","expected_bags_ha":60.0,"p_soil_mg_dm3":15.0,"k_soil_mg_dm3":85.0}'); eq "adubação" 200 "$c"; has "adubação: Café Conilon" 'Café Conilon'

# ---- páginas do produtor
for p in / /farms /farms/new /plots /plots/new /harvests /harvests/new /costs /costs/new /sales /pickings /reports /agronomy /conta; do
  c=$(call GET "$p"); eq "página $p abre" 200 "$c"
done
c=$(call GET /farms); has "a fazenda criada aparece na página /farms" 'Zz Fazenda'

# ---- apagar a venda e conferir
c=$(call DELETE "/api/sales/${S:-0}"); eq "apaga a venda criada" 204 "$c"
c=$(call GET "/api/sales/${S:-0}"); eq "a venda apagada não existe mais" 404 "$c"
