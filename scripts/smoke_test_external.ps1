# =============================================================================
# smoke_test_external.ps1 — Teste Externo de Todos os Endpoints Públicos
# Roda LOCALMENTE (Windows/PowerShell) — valida o que o mundo enxerga.
# Testa: HTTPS, redirecionamentos, portas de e-mail, spider básico de links.
# Uso: .\scripts\smoke_test_external.ps1
# =============================================================================

$ErrorActionPreference = "Continue"
$pass = 0
$fail = 0
$failures = @()

$GREEN  = "`e[32m"
$RED    = "`e[31m"
$YELLOW = "`e[33m"
$CYAN   = "`e[36m"
$RESET  = "`e[0m"

$CURL = "curl.exe"  # usa o curl nativo do Windows (não o alias do PS)

function Check-Http {
    param(
        [string]$Label,
        [string]$Url,
        [int]$ExpectedStatus = 200,
        [switch]$AllowRedirect  # aceita 2xx e 3xx como sucesso
    )
    $actual = & $CURL -s -o NUL -w "%{http_code}" --max-time 15 --location-trusted $Url 2>$null
    $code = [int]$actual

    $ok = if ($AllowRedirect) { $code -ge 200 -and $code -lt 400 } else { $code -eq $ExpectedStatus }

    if ($ok) {
        Write-Host "  ${GREEN}✅ $Label (HTTP $code)${RESET}"
        $script:pass++
    } else {
        Write-Host "  ${RED}❌ $Label (esperado $ExpectedStatus, obtido $code)${RESET}"
        $script:failures += "$Label [HTTP $code != $ExpectedStatus]"
        $script:fail++
    }
    return $code
}

function Check-HttpNoFollow {
    param([string]$Label, [string]$Url, [int]$ExpectedStatus)
    $actual = & $CURL -s -o NUL -w "%{http_code}" --max-time 15 -A "zz-teste-smoke" $Url 2>$null
    $code = [int]$actual
    if ($code -eq $ExpectedStatus) {
        Write-Host "  ${GREEN}✅ $Label (HTTP $code)${RESET}"
        $script:pass++
    } else {
        Write-Host "  ${RED}❌ $Label (esperado $ExpectedStatus, obtido $code)${RESET}"
        $script:failures += "$Label [HTTP $code != $ExpectedStatus]"
        $script:fail++
    }
}

function Check-Port {
    param([string]$Label, [string]$Target, [int]$Port)
    $tcp = New-Object System.Net.Sockets.TcpClient
    try {
        $tcp.Connect($Target, $Port)
        Write-Host "  ${GREEN}✅ $Label ($Target`:$Port aberto)${RESET}"
        $script:pass++
    } catch {
        Write-Host "  ${RED}❌ $Label ($Target`:$Port inacessível: $($_.Exception.Message))${RESET}"
        $script:failures += "$Label [$Target`:$Port fechado]"
        $script:fail++
    } finally {
        try { $tcp.Close() } catch {}
    }
}

# ---------------------------------------------------------------------------
Write-Host "`n${CYAN}=== HTTPS ENDPOINTS PÚBLICOS ===${RESET}"

Check-Http "SafraCafe SaaS principal"   "https://safracafe.ronaldohomeserver.com"     200
Check-Http "SafraCafe alias /cafe"      "https://cafe.ronaldohomeserver.com"           200
Check-Http "Webmail (Roundcube)"        "https://webmail.ronaldohomeserver.com"        200
Check-Http "Mail Admin (Stalwart)"      "https://mailadmin.ronaldohomeserver.com"      200
Check-Http "Domínio raiz (vitrine)"     "https://ronaldohomeserver.com"               200
Check-Http "SafraCafe /login (público)" "https://safracafe.ronaldohomeserver.com/login" 200

Write-Host "`n${CYAN}=== REDIRECIONAMENTOS ESPERADOS ===${RESET}"
Check-HttpNoFollow "HTTP → HTTPS (Caddy redirect)"    "http://safracafe.ronaldohomeserver.com"       301
Check-HttpNoFollow "SafraCafe /admin → 307 Rick Roll" "https://safracafe.ronaldohomeserver.com/admin" 307

Write-Host "`n${CYAN}=== PORTAS DE E-MAIL (acessíveis do mundo) ===${RESET}"
Check-Port "SMTP Inbound :25"     "mail.ronaldohomeserver.com" 25
Check-Port "SMTPS :465"           "mail.ronaldohomeserver.com" 465
Check-Port "Submission :587"      "mail.ronaldohomeserver.com" 587
Check-Port "IMAPS :993"           "mail.ronaldohomeserver.com" 993

Write-Host "`n${CYAN}=== SPIDER — links das páginas públicas ===${RESET}"
$pagesToSpider = @(
    "https://safracafe.ronaldohomeserver.com",
    "https://safracafe.ronaldohomeserver.com/login",
    "https://safracafe.ronaldohomeserver.com/register",
    "https://webmail.ronaldohomeserver.com",
    "https://ronaldohomeserver.com"
)

$spideredUrls = @{}

foreach ($page in $pagesToSpider) {
    Write-Host "  ${YELLOW}↳ Spiderando: $page${RESET}"
    $html = & $CURL -s --max-time 15 -L $page 2>$null

    # Extrai todos os hrefs absolutos e relativos
    $hrefs = [regex]::Matches($html, 'href=["\x27]([^"\x27#?]+)["\x27]') |
             ForEach-Object { $_.Groups[1].Value } |
             Sort-Object -Unique

    $base = ([uri]$page).GetLeftPart([System.UriPartial]::Authority)

    foreach ($href in $hrefs) {
        # Ignora âncoras, mailto, javascript, logout
        if ($href -match '^(mailto:|javascript:|#|tel:)') { continue }
        if ($href -match '(logout|signout|delete|destroy)') { continue }

        $fullUrl = if ($href -match '^https?://') { $href } else { "$base$href" }

        # Só testa URLs do mesmo domínio (não externas)
        if ($fullUrl -notmatch 'ronaldohomeserver\.com') { continue }
        if ($spideredUrls.ContainsKey($fullUrl)) { continue }
        $spideredUrls[$fullUrl] = $true

        $code = & $CURL -s -o NUL -w "%{http_code}" --max-time 10 $fullUrl 2>$null
        $code = [int]$code

        # Aceita 2xx e 3xx (redirecionamento para /login é esperado em rotas autenticadas)
        if ($code -ge 200 -and $code -lt 400) {
            Write-Host "    ${GREEN}✅ $href ($code)${RESET}"
            $script:pass++
        } elseif ($code -eq 401 -or $code -eq 403) {
            # Auth required = comportamento correto para rotas protegidas
            Write-Host "    ${YELLOW}🔒 $href ($code — auth required, esperado)${RESET}"
            $script:pass++
        } else {
            Write-Host "    ${RED}❌ $href ($code)${RESET}"
            $script:failures += "Spider: $fullUrl [HTTP $code]"
            $script:fail++
        }
    }
}

Write-Host "`n${CYAN}=== TLS/CERTIFICADOS ===${RESET}"
$tlsDomains = @(
    "safracafe.ronaldohomeserver.com",
    "webmail.ronaldohomeserver.com",
    "mailadmin.ronaldohomeserver.com",
    "ronaldohomeserver.com"
)
foreach ($domain in $tlsDomains) {
    $result = & $CURL -s -o NUL -w "%{ssl_verify_result}" --max-time 10 "https://$domain" 2>$null
    if ($result -eq "0") {
        Write-Host "  ${GREEN}✅ TLS válido: $domain${RESET}"
        $script:pass++
    } else {
        Write-Host "  ${RED}❌ TLS inválido/expirado: $domain (ssl_verify_result=$result)${RESET}"
        $script:failures += "TLS: $domain"
        $script:fail++
    }
}

# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "=============================================" -ForegroundColor $(if ($fail -eq 0) { "Green" } else { "Red" })
if ($fail -eq 0) {
    Write-Host "🟢 RESULTADO: $pass verificações OK — TUDO SAUDÁVEL" -ForegroundColor Green
} else {
    Write-Host "🔴 RESULTADO: $pass ok / $fail FALHAS:" -ForegroundColor Red
    foreach ($f in $failures) {
        Write-Host "  • $f" -ForegroundColor Red
    }
}
Write-Host "=============================================" -ForegroundColor $(if ($fail -eq 0) { "Green" } else { "Red" })

exit $fail
