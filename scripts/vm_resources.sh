#!/usr/bin/env bash
# =============================================================================
# vm_resources.sh — Saúde, Recursos e PRESSÃO DE RAM da VM e2-small
# Captura CPU, RAM detalhada, PSI (Pressure Stall Info), swap, disco,
# page faults, processos mais pesados e Docker stats por container.
#
# Uso:
#   sudo bash scripts/vm_resources.sh               → relatório no terminal
#   sudo bash scripts/vm_resources.sh --json        → JSON puro (para diff)
#   sudo bash scripts/vm_resources.sh --save /tmp/snap_before.json
#   sudo bash scripts/vm_resources.sh --diff /tmp/snap_before.json
# =============================================================================
set -euo pipefail

CYAN="\033[0;36m"
GREEN="\033[0;32m"
YELLOW="\033[0;33m"
RED="\033[0;31m"
BOLD="\033[1m"
RESET="\033[0m"

MODE="display"
SNAP_FILE=""

while [[ $# -gt 0 ]]; do
    case "$1" in
        --json)  MODE="json" ;;
        --save)  MODE="save"; SNAP_FILE="$2"; shift ;;
        --diff)  MODE="diff"; SNAP_FILE="$2"; shift ;;
    esac
    shift
done

# ===========================================================================
# COLETA DE MÉTRICAS
# ===========================================================================
TIMESTAMP=$(date -u +"%Y-%m-%dT%H:%M:%SZ")
UPTIME_RAW=$(uptime -p 2>/dev/null || uptime)
LOAD_RAW=$(cat /proc/loadavg)
LOAD_1=$(echo "$LOAD_RAW" | awk '{print $1}')
LOAD_5=$(echo "$LOAD_RAW" | awk '{print $2}')
LOAD_15=$(echo "$LOAD_RAW" | awk '{print $3}')
NPROC=$(nproc)

# ---------------------------------------------------------------------------
# CPU — medição real de 1 segundo
# ---------------------------------------------------------------------------
read_cpu_stat() {
    awk '/^cpu / {print $2,$3,$4,$5,$6,$7,$8}' /proc/stat
}
CPU_STAT1=$(read_cpu_stat); sleep 1; CPU_STAT2=$(read_cpu_stat)
CPU_USED=$(awk -v a="$CPU_STAT1" -v b="$CPU_STAT2" 'BEGIN {
    split(a,A," "); split(b,B," ")
    idle1=A[4]; total1=A[1]+A[2]+A[3]+A[4]+A[5]+A[6]+A[7]
    idle2=B[4]; total2=B[1]+B[2]+B[3]+B[4]+B[5]+B[6]+B[7]
    d_idle=idle2-idle1; d_total=total2-total1
    printf "%.1f", (1-(d_idle/d_total))*100
}')
CPU_IOWAIT=$(awk -v a="$CPU_STAT1" -v b="$CPU_STAT2" 'BEGIN {
    split(a,A," "); split(b,B," ")
    d_iowait=B[4]-A[4]
    total1=A[1]+A[2]+A[3]+A[4]+A[5]+A[6]+A[7]
    total2=B[1]+B[2]+B[3]+B[4]+B[5]+B[6]+B[7]
    printf "%.1f", (d_iowait/(total2-total1))*100
}')

# ---------------------------------------------------------------------------
# MEMÓRIA — /proc/meminfo completo
# ---------------------------------------------------------------------------
declare -A MI
while IFS=':' read -r k v; do
    key=$(echo "$k" | tr -d ' ')
    val=$(echo "$v" | awk '{print $1}')
    MI["$key"]="$val"
done < /proc/meminfo

MEM_TOTAL_KB=${MI[MemTotal]:-0}
MEM_FREE_KB=${MI[MemFree]:-0}
MEM_AVAIL_KB=${MI[MemAvailable]:-0}
MEM_BUFFERS_KB=${MI[Buffers]:-0}
MEM_CACHED_KB=${MI[Cached]:-0}
MEM_SWAPCACHED_KB=${MI[SwapCached]:-0}
MEM_ACTIVE_KB=${MI[Active]:-0}
MEM_INACTIVE_KB=${MI[Inactive]:-0}
MEM_ACTIVE_ANON_KB=${MI["Active(anon)"]:-0}
MEM_INACTIVE_ANON_KB=${MI["Inactive(anon)"]:-0}
MEM_ACTIVE_FILE_KB=${MI["Active(file)"]:-0}
MEM_INACTIVE_FILE_KB=${MI["Inactive(file)"]:-0}
MEM_DIRTY_KB=${MI[Dirty]:-0}
MEM_WRITEBACK_KB=${MI[Writeback]:-0}
MEM_SLAB_KB=${MI[Slab]:-0}
MEM_KRECLAIMABLE_KB=${MI[KReclaimable]:-0}
MEM_SHMEM_KB=${MI[Shmem]:-0}
MEM_UNEVICTABLE_KB=${MI[Unevictable]:-0}
SWAP_TOTAL_KB=${MI[SwapTotal]:-0}
SWAP_FREE_KB=${MI[SwapFree]:-0}
SWAP_USED_KB=$(( SWAP_TOTAL_KB - SWAP_FREE_KB ))

# Métricas derivadas
MEM_REALLY_USED_KB=$(( MEM_TOTAL_KB - MEM_AVAIL_KB ))
MEM_CACHE_PLUS_BUF_KB=$(( MEM_BUFFERS_KB + MEM_CACHED_KB ))
MEM_ANON_KB=$(( MEM_ACTIVE_ANON_KB + MEM_INACTIVE_ANON_KB ))

kb_to_mb() { echo $(( ${1:-0} / 1024 )); }
kb_pct()   { awk -v a="${1:-0}" -v t="$MEM_TOTAL_KB" 'BEGIN { if(t>0) printf "%.1f", (a/t)*100; else print "0.0" }'; }

MEM_TOTAL_MB=$(kb_to_mb "$MEM_TOTAL_KB")
MEM_AVAIL_MB=$(kb_to_mb "$MEM_AVAIL_KB")
MEM_USED_MB=$(kb_to_mb "$MEM_REALLY_USED_KB")
MEM_CACHE_MB=$(kb_to_mb "$MEM_CACHE_PLUS_BUF_KB")
MEM_ANON_MB=$(kb_to_mb "$MEM_ANON_KB")
MEM_SLAB_MB=$(kb_to_mb "$MEM_SLAB_KB")
MEM_DIRTY_MB=$(kb_to_mb "$MEM_DIRTY_KB")
MEM_SHMEM_MB=$(kb_to_mb "$MEM_SHMEM_KB")
SWAP_TOTAL_MB=$(kb_to_mb "$SWAP_TOTAL_KB")
SWAP_USED_MB=$(kb_to_mb "$SWAP_USED_KB")
SWAP_FREE_MB=$(kb_to_mb "$SWAP_FREE_KB")
SWAPCACHED_MB=$(kb_to_mb "$MEM_SWAPCACHED_KB")

MEM_USED_PCT=$(kb_pct "$MEM_REALLY_USED_KB")
MEM_AVAIL_PCT=$(kb_pct "$MEM_AVAIL_KB")
MEM_ANON_PCT=$(kb_pct "$MEM_ANON_KB")
SWAP_USED_PCT=$(awk -v u="$SWAP_USED_KB" -v t="$SWAP_TOTAL_KB" \
    'BEGIN { if(t>0) printf "%.1f", (u/t)*100; else print "0.0" }')

# ---------------------------------------------------------------------------
# PSI — Pressure Stall Information (kernel ≥ 4.20)
# Mede quanto tempo (%) os processos ficaram PARADOS esperando por memória.
# "some" = pelo menos 1 processo parou; "full" = TODOS pararam (crítico).
# ---------------------------------------------------------------------------
PSI_AVAILABLE=false
PSI_MEM_SOME_10=""
PSI_MEM_SOME_60=""
PSI_MEM_SOME_300=""
PSI_MEM_FULL_10=""
PSI_MEM_FULL_60=""
PSI_MEM_FULL_300=""
PSI_CPU_SOME_10=""
PSI_IO_SOME_10=""
PSI_IO_FULL_10=""

if [ -r /proc/pressure/memory ]; then
    PSI_AVAILABLE=true
    PSI_MEM_RAW=$(cat /proc/pressure/memory)
    PSI_MEM_SOME_10=$(echo  "$PSI_MEM_RAW" | awk '/^some/ {gsub(/avg10=/,"",$2);  print $2}')
    PSI_MEM_SOME_60=$(echo  "$PSI_MEM_RAW" | awk '/^some/ {gsub(/avg60=/,"",$3);  print $3}')
    PSI_MEM_SOME_300=$(echo "$PSI_MEM_RAW" | awk '/^some/ {gsub(/avg300=/,"",$4); print $4}')
    PSI_MEM_FULL_10=$(echo  "$PSI_MEM_RAW" | awk '/^full/ {gsub(/avg10=/,"",$2);  print $2}')
    PSI_MEM_FULL_60=$(echo  "$PSI_MEM_RAW" | awk '/^full/ {gsub(/avg60=/,"",$3);  print $3}')
    PSI_MEM_FULL_300=$(echo "$PSI_MEM_RAW" | awk '/^full/ {gsub(/avg300=/,"",$4); print $4}')
fi

if [ -r /proc/pressure/cpu ]; then
    PSI_CPU_SOME_10=$(awk '/^some/ {gsub(/avg10=/,"",$2); print $2}' /proc/pressure/cpu)
fi
if [ -r /proc/pressure/io ]; then
    PSI_IO_SOME_10=$(awk '/^some/ {gsub(/avg10=/,"",$2); print $2}' /proc/pressure/io)
    PSI_IO_FULL_10=$(awk '/^full/ {gsub(/avg10=/,"",$2); print $2}' /proc/pressure/io)
fi

# ---------------------------------------------------------------------------
# PAGE FAULTS / VMSTAT — atividade de paginação (últimos ~1s de diff)
# ---------------------------------------------------------------------------
VMSTAT_RAW=$(vmstat 1 2 2>/dev/null | tail -1 || echo "")
VMSTAT_SI=$(echo "$VMSTAT_RAW" | awk '{print $7}')   # swap-in  (páginas/s)
VMSTAT_SO=$(echo "$VMSTAT_RAW" | awk '{print $8}')   # swap-out (páginas/s)
VMSTAT_BI=$(echo "$VMSTAT_RAW" | awk '{print $9}')   # block-in (kB/s)
VMSTAT_BO=$(echo "$VMSTAT_RAW" | awk '{print $10}')  # block-out
VMSTAT_IN=$(echo "$VMSTAT_RAW" | awk '{print $11}')  # interrupts/s
VMSTAT_CS=$(echo "$VMSTAT_RAW" | awk '{print $12}')  # context-switches/s

# ---------------------------------------------------------------------------
# TOP 5 PROCESSOS por RSS (RAM real)
# ---------------------------------------------------------------------------
TOP_RSS=$(ps -eo pid,rss,comm --sort=-rss 2>/dev/null | head -6 | tail -5 || echo "")

# TOP 5 PROCESSOS por swap (se /proc/<pid>/smaps_rollup disponível)
TOP_SWAP=""
if [ -r /proc/1/smaps_rollup ] 2>/dev/null; then
    TOP_SWAP=$(for pid in $(ls /proc | grep -E '^[0-9]+$' | head -100); do
        swap_kb=$(awk '/^Swap:/ {sum+=$2} END {print sum+0}' /proc/$pid/smaps_rollup 2>/dev/null || echo 0)
        comm=$(cat /proc/$pid/comm 2>/dev/null || echo "?")
        echo "$swap_kb $pid $comm"
    done | sort -rn | head -5)
fi

# ---------------------------------------------------------------------------
# DISCO
# ---------------------------------------------------------------------------
DISK_INFO=$(df -BM / | awk 'NR==2 {print $2, $3, $4, $5}')
DISK_TOTAL=$(echo "$DISK_INFO" | awk '{print $1}')
DISK_USED=$(echo "$DISK_INFO" | awk '{print $2}')
DISK_FREE=$(echo "$DISK_INFO" | awk '{print $3}')
DISK_PCT=$(echo "$DISK_INFO" | awk '{print $4}')

# ---------------------------------------------------------------------------
# DOCKER STATS
# ---------------------------------------------------------------------------
DOCKER_STATS=$(docker stats --no-stream \
    --format "{{.Name}}|{{.CPUPerc}}|{{.MemUsage}}|{{.MemPerc}}|{{.NetIO}}|{{.BlockIO}}" \
    2>/dev/null || echo "")
CONTAINERS_RUNNING=$(docker ps -q 2>/dev/null | wc -l || echo 0)
CONTAINERS_TOTAL=$(docker ps -aq 2>/dev/null | wc -l || echo 0)

# ===========================================================================
# HELPERS
# ===========================================================================
color_pct() {
    local raw="${1//[^0-9.]/}"
    if awk "BEGIN {exit !($raw >= 85)}" 2>/dev/null; then echo -e "${RED}${1}${RESET}"
    elif awk "BEGIN {exit !($raw >= 65)}" 2>/dev/null; then echo -e "${YELLOW}${1}${RESET}"
    else echo -e "${GREEN}${1}${RESET}"
    fi
}

color_psi() {
    # PSI: >5% = crítico, >1% = atenção, <=1% = ok
    local raw="${1//[^0-9.]/}"
    if awk "BEGIN {exit !($raw >= 5)}" 2>/dev/null; then echo -e "${RED}${1}%${RESET}"
    elif awk "BEGIN {exit !($raw >= 1)}" 2>/dev/null; then echo -e "${YELLOW}${1}%${RESET}"
    else echo -e "${GREEN}${1}%${RESET}"
    fi
}

color_swap_io() {
    local val="${1:-0}"
    if [ "$val" -gt 10 ] 2>/dev/null; then echo -e "${RED}${val}${RESET}"
    elif [ "$val" -gt 0 ] 2>/dev/null; then echo -e "${YELLOW}${val}${RESET}"
    else echo -e "${GREEN}${val}${RESET}"
    fi
}

# ===========================================================================
# MODO JSON
# ===========================================================================
emit_json() {
cat <<JSON
{
  "timestamp": "$TIMESTAMP",
  "uptime": "$UPTIME_RAW",
  "load_1m": $LOAD_1,
  "load_5m": $LOAD_5,
  "load_15m": $LOAD_15,
  "nproc": $NPROC,
  "cpu_used_pct": $CPU_USED,
  "cpu_iowait_pct": $CPU_IOWAIT,
  "mem_total_mb": $MEM_TOTAL_MB,
  "mem_used_mb": $MEM_USED_MB,
  "mem_avail_mb": $MEM_AVAIL_MB,
  "mem_used_pct": $MEM_USED_PCT,
  "mem_anon_mb": $MEM_ANON_MB,
  "mem_cache_mb": $MEM_CACHE_MB,
  "mem_slab_mb": $MEM_SLAB_MB,
  "mem_dirty_mb": $MEM_DIRTY_MB,
  "mem_shmem_mb": $MEM_SHMEM_MB,
  "swap_total_mb": $SWAP_TOTAL_MB,
  "swap_used_mb": $SWAP_USED_MB,
  "swap_free_mb": $SWAP_FREE_MB,
  "swap_cached_mb": $SWAPCACHED_MB,
  "swap_used_pct": $SWAP_USED_PCT,
  "psi_available": $PSI_AVAILABLE,
  "psi_mem_some_avg10": "${PSI_MEM_SOME_10:-N/A}",
  "psi_mem_some_avg60": "${PSI_MEM_SOME_60:-N/A}",
  "psi_mem_some_avg300": "${PSI_MEM_SOME_300:-N/A}",
  "psi_mem_full_avg10": "${PSI_MEM_FULL_10:-N/A}",
  "psi_mem_full_avg60": "${PSI_MEM_FULL_60:-N/A}",
  "psi_mem_full_avg300": "${PSI_MEM_FULL_300:-N/A}",
  "psi_cpu_some_avg10": "${PSI_CPU_SOME_10:-N/A}",
  "psi_io_some_avg10": "${PSI_IO_SOME_10:-N/A}",
  "psi_io_full_avg10": "${PSI_IO_FULL_10:-N/A}",
  "vmstat_swap_in": ${VMSTAT_SI:-0},
  "vmstat_swap_out": ${VMSTAT_SO:-0},
  "vmstat_block_in": ${VMSTAT_BI:-0},
  "vmstat_block_out": ${VMSTAT_BO:-0},
  "vmstat_interrupts": ${VMSTAT_IN:-0},
  "vmstat_ctx_switches": ${VMSTAT_CS:-0},
  "disk_used": "$DISK_USED",
  "disk_total": "$DISK_TOTAL",
  "disk_free": "$DISK_FREE",
  "disk_used_pct": "$DISK_PCT",
  "containers_running": $CONTAINERS_RUNNING,
  "containers_total": $CONTAINERS_TOTAL
}
JSON
}

# ===========================================================================
# RELATÓRIO DISPLAY
# ===========================================================================
display_report() {
echo -e "\n${BOLD}${CYAN}╔════════════════════════════════════════════════════════╗${RESET}"
echo -e "${BOLD}${CYAN}║   SAÚDE DA VM e2-small  —  $TIMESTAMP   ║${RESET}"
echo -e "${BOLD}${CYAN}╚════════════════════════════════════════════════════════╝${RESET}"

# ── Sistema ─────────────────────────────────────────────
echo -e "\n${CYAN}── Sistema ──${RESET}"
echo -e "  Uptime       : ${UPTIME_RAW}"
echo -e "  Load avg     : ${LOAD_1} / ${LOAD_5} / ${LOAD_15}  (1m/5m/15m, ${NPROC} vCPU)"
echo -e "  CPU usado    : $(color_pct "${CPU_USED}%")  |  I/O wait: $(color_pct "${CPU_IOWAIT}%")"

# ── Memória — Visão Geral ────────────────────────────────
echo -e "\n${CYAN}── Memória — Visão Geral (${MEM_TOTAL_MB}MB total) ──${RESET}"
printf "  %-18s %6sMB  %6s%%\n" "Usada (real)"    "$MEM_USED_MB"   "$MEM_USED_PCT"
printf "  %-18s %6sMB  %6s%%\n" "Disponível"      "$MEM_AVAIL_MB"  "$MEM_AVAIL_PCT"
printf "  %-18s %6sMB\n"        "Cache+Buffers"   "$MEM_CACHE_MB"
printf "  %-18s %6sMB  %6s%%  ${YELLOW}← memória anonima (processos reais)${RESET}\n" \
                                 "Anônima (RSS)"   "$MEM_ANON_MB"   "$MEM_ANON_PCT"
printf "  %-18s %6sMB\n"        "Slab (kernel)"   "$MEM_SLAB_MB"
printf "  %-18s %6sMB\n"        "Shared/tmpfs"    "$MEM_SHMEM_MB"
printf "  %-18s %6sMB  ${YELLOW}← páginas modificadas ainda não gravadas${RESET}\n" \
                                 "Dirty"           "$MEM_DIRTY_MB"

# ── Swap — Detalhe de Pressão ─────────────────────────────
echo -e "\n${CYAN}── Swap / Pagefile — Pressão de RAM ──${RESET}"
if [ "$SWAP_TOTAL_MB" -eq 0 ]; then
    echo -e "  ${YELLOW}⚠  Swap DESABILITADO na VM — sem folga de emergência!${RESET}"
else
    printf "  %-22s %6sMB / %sMB  (%s%%)\n" \
        "Swap usado" "$SWAP_USED_MB" "$SWAP_TOTAL_MB" "$SWAP_USED_PCT"
    printf "  %-22s %6sMB  ${YELLOW}← páginas em swap que voltaram pra RAM${RESET}\n" \
        "SwapCached" "$SWAPCACHED_MB"
fi

echo -e "\n  ${CYAN}Atividade de paginação (último 1s):${RESET}"
echo -e "  Swap-in  (si): $(color_swap_io "${VMSTAT_SI:-0}") páginas/s  ${YELLOW}← dados lidos do swap p/ RAM${RESET}"
echo -e "  Swap-out (so): $(color_swap_io "${VMSTAT_SO:-0}") páginas/s  ${YELLOW}← dados expulsos da RAM p/ swap${RESET}"
echo -e "  Block-in (bi): ${VMSTAT_BI:-0} kB/s  |  Block-out (bo): ${VMSTAT_BO:-0} kB/s"
echo -e "  Interrupts   : ${VMSTAT_IN:-0}/s  |  Context-switches: ${VMSTAT_CS:-0}/s"

if [ "${VMSTAT_SO:-0}" -gt 0 ] 2>/dev/null; then
    echo -e "\n  ${RED}🔴 SWAP-OUT ATIVO — processos estão sendo expulsos da RAM para disco!${RESET}"
    echo -e "  ${RED}   Em e2-small com 2GB, isso causa degradação severa de latência.${RESET}"
elif [ "${VMSTAT_SI:-0}" -gt 0 ] 2>/dev/null; then
    echo -e "\n  ${YELLOW}⚠  Swap-in detectado — conteúdo sendo recuperado do swap para RAM.${RESET}"
fi

# ── PSI — Pressure Stall Information ─────────────────────
echo -e "\n${CYAN}── PSI — Pressure Stall Information (métrica de pressão do kernel) ──${RESET}"
echo -e "  ${YELLOW}Legenda: tempo (%) em que processos ficaram PARADOS esperando por recursos${RESET}"
echo -e "  ${YELLOW}'some' = ≥1 processo parou  |  'full' = TODOS pararam (situção crítica)${RESET}"
echo ""
if $PSI_AVAILABLE; then
    printf "  %-12s  %12s  %12s  %12s\n" "RECURSO" "10s (atual)" "60s (1min)" "300s (5min)"
    printf "  %-12s  %12s  %12s  %12s\n" "-------" "-----------" "----------" "-----------"
    printf "  %-12s  %12s  %12s  %12s\n" "mem some" \
        "$(color_psi "${PSI_MEM_SOME_10:-0}")" \
        "$(color_psi "${PSI_MEM_SOME_60:-0}")" \
        "$(color_psi "${PSI_MEM_SOME_300:-0}")"
    printf "  %-12s  %12s  %12s  %12s\n" "mem FULL" \
        "$(color_psi "${PSI_MEM_FULL_10:-0}")" \
        "$(color_psi "${PSI_MEM_FULL_60:-0}")" \
        "$(color_psi "${PSI_MEM_FULL_300:-0}")"
    [ -n "$PSI_CPU_SOME_10" ] && \
    printf "  %-12s  %12s\n" "cpu some" "$(color_psi "${PSI_CPU_SOME_10}")"
    [ -n "$PSI_IO_SOME_10" ] && \
    printf "  %-12s  %12s  %12s\n" "io some" \
        "$(color_psi "${PSI_IO_SOME_10}")" "(full: $(color_psi "${PSI_IO_FULL_10:-0}"))"

    # Interpretação automática do PSI de memória
    PSI_FULL_VAL="${PSI_MEM_FULL_10:-0}"
    PSI_SOME_VAL="${PSI_MEM_SOME_10:-0}"
    echo ""
    if awk "BEGIN {exit !($PSI_FULL_VAL >= 5)}" 2>/dev/null; then
        echo -e "  ${RED}🔴 PRESSÃO CRÍTICA: mem.full avg10=${PSI_FULL_VAL}% — TODOS os processos pausados por RAM!${RESET}"
        echo -e "  ${RED}   OOM killer pode disparar a qualquer momento.${RESET}"
    elif awk "BEGIN {exit !($PSI_FULL_VAL >= 1)}" 2>/dev/null; then
        echo -e "  ${YELLOW}⚠  PRESSÃO MODERADA: mem.full avg10=${PSI_FULL_VAL}% — alguns ciclos perdidos por falta de RAM.${RESET}"
    elif awk "BEGIN {exit !($PSI_SOME_VAL >= 5)}" 2>/dev/null; then
        echo -e "  ${YELLOW}⚠  PRESSÃO LEVE: mem.some avg10=${PSI_SOME_VAL}% — 1+ processos esperando por RAM frequentemente.${RESET}"
    else
        echo -e "  ${GREEN}✅ Sem pressão de memória detectada pelo kernel (PSI).${RESET}"
    fi
else
    echo -e "  ${YELLOW}⚠  /proc/pressure/memory não disponível (kernel < 4.20 ou CONFIG_PSI não compilado).${RESET}"
fi

# ── Top processos por RSS ──────────────────────────────────
echo -e "\n${CYAN}── Top 5 Processos por RAM (RSS) ──${RESET}"
printf "  %6s  %8s  %s\n" "PID" "RSS(MB)" "COMANDO"
echo "$TOP_RSS" | while read -r pid rss comm; do
    printf "  %6s  %8.1f  %s\n" "$pid" "$(echo "$rss/1024" | bc -l 2>/dev/null || echo $((rss/1024)))" "$comm"
done

# ── Top processos por Swap ────────────────────────────────
if [ -n "$TOP_SWAP" ]; then
    echo -e "\n${CYAN}── Top 5 Processos por Swap usado ──${RESET}"
    printf "  %8s  %6s  %s\n" "SWAP(MB)" "PID" "COMANDO"
    echo "$TOP_SWAP" | while read -r swap_kb pid comm; do
        if [ "$swap_kb" -gt 0 ] 2>/dev/null; then
            printf "  %8.1f  %6s  %s\n" "$(echo "$swap_kb/1024" | bc -l 2>/dev/null || echo $((swap_kb/1024)))" "$pid" "$comm"
        fi
    done
fi

# ── Disco ─────────────────────────────────────────────────
echo -e "\n${CYAN}── Disco (/) ──${RESET}"
echo -e "  Usado: ${DISK_USED} / ${DISK_TOTAL}  livre: ${DISK_FREE}  $(color_pct "${DISK_PCT}")"

echo -e "\n${CYAN}── Volumes Docker (uso real) ──${RESET}"
docker system df -v 2>/dev/null | awk '
    /^VOLUME NAME/ { in_vol=1; next }
    in_vol && /^$/ { in_vol=0; next }
    in_vol && NF >= 3 { printf "  %-45s %s\n", $1, $NF }
' | grep -E "safracafe|mail|roundcube|caddy" || echo "  (nenhum volume gerenciado encontrado)"

# ── Docker Stats ──────────────────────────────────────────
echo -e "\n${CYAN}── Containers — Uso de CPU e RAM ──${RESET}"
printf "  %-42s %8s  %22s  %6s\n" "NOME" "CPU%" "MEMÓRIA" "MEM%"
printf "  %-42s %8s  %22s  %6s\n" "----" "----" "-------" "----"
if [ -n "$DOCKER_STATS" ]; then
    while IFS='|' read -r name cpu mem memperc netio block; do
        cpu_v="${cpu//[^0-9.]/}"
        mem_v="${memperc//[^0-9.]/}"
        cpu_c=$(awk "BEGIN {if($cpu_v>=50) print \"$RED\"; else if($cpu_v>=20) print \"$YELLOW\"; else print \"$GREEN\"}")
        mem_c=$(awk "BEGIN {if($mem_v>=80) print \"$RED\"; else if($mem_v>=60) print \"$YELLOW\"; else print \"$GREEN\"}")
        printf "  %-42s %s%8s%s  %22s  %s%6s%s\n" \
            "$name" "$cpu_c" "$cpu" "$RESET" "$mem" "$mem_c" "$memperc" "$RESET"
    done <<< "$DOCKER_STATS"
else
    echo -e "  ${YELLOW}(sem containers em execução ou Docker indisponível)${RESET}"
fi

echo -e "\n  Containers: ${CONTAINERS_RUNNING} rodando / ${CONTAINERS_TOTAL} total"

# ── Alertas ───────────────────────────────────────────────
echo -e "\n${CYAN}── Alertas Automáticos ──${RESET}"
ALERTS=0

awk "BEGIN {exit !($CPU_USED>=85)}" 2>/dev/null && {
    echo -e "  ${RED}⚠️  CPU ≥ 85% (${CPU_USED}%) — burst esgotado no e2-small${RESET}"; ((ALERTS++)) || true
}
awk "BEGIN {exit !($MEM_USED_PCT>=85)}" 2>/dev/null && {
    echo -e "  ${RED}⚠️  RAM ≥ 85% (${MEM_USED_PCT}% de ${MEM_TOTAL_MB}MB) — risco de OOM killer${RESET}"; ((ALERTS++)) || true
}
awk "BEGIN {exit !($MEM_USED_PCT>=70)}" 2>/dev/null && awk "BEGIN {exit ($MEM_USED_PCT>=85)}" 2>/dev/null && {
    echo -e "  ${YELLOW}⚠️  RAM ≥ 70% (${MEM_USED_PCT}%) — monitorar: VM tem apenas 2GB${RESET}"; ((ALERTS++)) || true
}
[ "$SWAP_USED_MB" -gt 200 ] 2>/dev/null && {
    echo -e "  ${RED}⚠️  Swap em ${SWAP_USED_MB}MB — pressão de RAM em andamento${RESET}"; ((ALERTS++)) || true
} || { [ "$SWAP_USED_MB" -gt 50 ] 2>/dev/null && {
    echo -e "  ${YELLOW}⚠️  Swap em ${SWAP_USED_MB}MB — RAM já recorreu ao pagefile${RESET}"; ((ALERTS++)) || true
}; }
[ "${VMSTAT_SO:-0}" -gt 0 ] 2>/dev/null && {
    echo -e "  ${RED}⚠️  Swap-OUT ativo (${VMSTAT_SO} pág/s) — RAM insuficiente para carga atual${RESET}"; ((ALERTS++)) || true
}
DISK_NUM="${DISK_PCT//%/}"
awk "BEGIN {exit !($DISK_NUM>=80)}" 2>/dev/null && {
    echo -e "  ${RED}⚠️  Disco ≥ 80% (${DISK_PCT}) — limpar imagens/logs Docker${RESET}"; ((ALERTS++)) || true
}

[ "$ALERTS" -eq 0 ] && echo -e "  ${GREEN}✅ Nenhum alerta — VM dentro dos limites normais para e2-small.${RESET}"

echo ""
}

# ===========================================================================
# COMPARATIVO ANTES vs DEPOIS
# ===========================================================================
diff_snapshots() {
    local before_file="$1"
    [ ! -f "$before_file" ] && { echo "Snapshot anterior não encontrado: $before_file" >&2; return 1; }

    get_val() { grep "\"${1}\"" "$before_file" | grep -oP '[\d.]+' | head -1; }

    B_CPU=$(get_val "cpu_used_pct")
    B_MEM=$(get_val "mem_used_mb")
    B_MEM_PCT=$(get_val "mem_used_pct")
    B_ANON=$(get_val "mem_anon_mb")
    B_SWAP=$(get_val "swap_used_mb")
    B_SWAP_PCT=$(get_val "swap_used_pct")
    B_SI=$(get_val "vmstat_swap_in")
    B_SO=$(get_val "vmstat_swap_out")
    B_PSI_SOME=$(grep '"psi_mem_some_avg10"' "$before_file" | grep -oP '"[\d.]+"' | tr -d '"' | head -1)
    B_PSI_FULL=$(grep '"psi_mem_full_avg10"' "$before_file" | grep -oP '"[\d.]+"' | tr -d '"' | head -1)

    echo -e "\n${BOLD}${CYAN}══ COMPARATIVO: Antes → Depois dos Testes ══${RESET}"
    printf "  %-24s  %10s  %10s  %12s\n" "MÉTRICA"             "ANTES"    "DEPOIS"   "DELTA"
    printf "  %-24s  %10s  %10s  %12s\n" "-------"             "-----"    "------"   "-----"
    printf "  %-24s  %10s  %10s  %12s\n" "CPU usado"           "${B_CPU:-?}%"     "${CPU_USED}%"     "$(awk -v a="${B_CPU:-0}" -v b="$CPU_USED" 'BEGIN {printf "%+.1f%%", b-a}')"
    printf "  %-24s  %10s  %10s  %12s\n" "RAM usada"           "${B_MEM:-?}MB"    "${MEM_USED_MB}MB" "$(awk -v a="${B_MEM:-0}" -v b="$MEM_USED_MB" 'BEGIN {printf "%+dMB", b-a}')"
    printf "  %-24s  %10s  %10s  %12s\n" "RAM usada %"         "${B_MEM_PCT:-?}%" "${MEM_USED_PCT}%" "$(awk -v a="${B_MEM_PCT:-0}" -v b="$MEM_USED_PCT" 'BEGIN {printf "%+.1f%%", b-a}')"
    printf "  %-24s  %10s  %10s  %12s\n" "RAM anônima (proc)"  "${B_ANON:-?}MB"   "${MEM_ANON_MB}MB" "$(awk -v a="${B_ANON:-0}" -v b="$MEM_ANON_MB" 'BEGIN {printf "%+dMB", b-a}')"
    printf "  %-24s  %10s  %10s  %12s\n" "Swap usado"          "${B_SWAP:-?}MB"   "${SWAP_USED_MB}MB" "$(awk -v a="${B_SWAP:-0}" -v b="$SWAP_USED_MB" 'BEGIN {printf "%+dMB", b-a}')"
    printf "  %-24s  %10s  %10s  %12s\n" "Swap %"              "${B_SWAP_PCT:-?}%" "${SWAP_USED_PCT}%" "$(awk -v a="${B_SWAP_PCT:-0}" -v b="$SWAP_USED_PCT" 'BEGIN {printf "%+.1f%%", b-a}')"
    printf "  %-24s  %10s  %10s\n"       "PSI mem.some avg10"  "${B_PSI_SOME:-N/A}%" "${PSI_MEM_SOME_10:-N/A}%"
    printf "  %-24s  %10s  %10s\n"       "PSI mem.full avg10"  "${B_PSI_FULL:-N/A}%" "${PSI_MEM_FULL_10:-N/A}%"
    printf "  %-24s  %10s  %10s\n"       "Swap-in (si)"        "${B_SI:-0} pág/s"  "${VMSTAT_SI:-0} pág/s"
    printf "  %-24s  %10s  %10s\n"       "Swap-out (so)"       "${B_SO:-0} pág/s"  "${VMSTAT_SO:-0} pág/s"
    echo ""
}

# ===========================================================================
# EXECUÇÃO
# ===========================================================================
case "$MODE" in
    json)
        emit_json
        ;;
    save)
        display_report
        emit_json > "$SNAP_FILE"
        echo -e "\n${GREEN}📸 Snapshot salvo em: $SNAP_FILE${RESET}"
        ;;
    diff)
        display_report
        diff_snapshots "$SNAP_FILE"
        ;;
    *)
        display_report
        ;;
esac
