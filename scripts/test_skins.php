<?php
// Verificacao das skins do Roundcube por HTTP (sem navegador). Roda DENTRO do container do Roundcube.
$base = 'http://localhost';
$U = getenv('RU');
$P = getenv('RP');
$jar = tempnam('/tmp', 'zz-sk-');

function rq($url, $post = null)
{
    global $jar;
    $ch = curl_init($url);
    curl_setopt_array($ch, [CURLOPT_RETURNTRANSFER => 1, CURLOPT_COOKIEJAR => $jar, CURLOPT_COOKIEFILE => $jar, CURLOPT_TIMEOUT => 30, CURLOPT_FOLLOWLOCATION => 1]);
    if ($post !== null) {
        curl_setopt($ch, CURLOPT_POST, 1);
        curl_setopt($ch, CURLOPT_POSTFIELDS, http_build_query($post));
    }
    $r = curl_exec($ch);
    $c = curl_getinfo($ch, CURLINFO_HTTP_CODE);
    curl_close($ch);
    return [$c, (string) $r];
}
function tok($h)
{
    if (preg_match('/"request_token":"([^"]+)"/', $h, $m)) {
        return $m[1];
    }
    return preg_match('/name="_token" value="([^"]+)"/', $h, $m) ? $m[1] : '';
}

list($c, $h) = rq("$base/?_task=login");
rq("$base/?_task=login", ['_task' => 'login', '_action' => 'login', '_timezone' => 'America/Sao_Paulo', '_url' => '', '_user' => $U, '_pass' => $P, '_token' => tok($h)]);
list($c, $h) = rq("$base/?_task=mail&_mbox=INBOX");
if (strpos($h, 'rcmloginuser') !== false) {
    echo "FALHA: login no webmail nao entrou\n";
    exit(1);
}
$falhas = 0;
foreach (['elastic', 'larry', 'classic', 'elastic2022', 'stretchedelastic', 'workbench'] as $skin) {
    list($c, $h) = rq("$base/?_task=settings&_action=edit-prefs&_section=general&_framed=1");
    $t = tok($h);
    list($c, $h) = rq("$base/?_task=settings&_action=save-prefs", ['_token' => $t, '_section' => 'general', '_skin' => $skin, '_framed' => 1]);
    list($c, $h) = rq("$base/?_task=mail&_mbox=INBOX");
    $usa = preg_match_all('#(?:href|src)="([^"]*skins/' . preg_quote($skin, '#') . '/[^"]+)"#', $h, $m) ? array_unique($m[1]) : [];
    $ruins = [];
    foreach ($usa as $u) {
        $path = preg_replace('/\?.*$/', '', $u);
        list($cc) = rq("$base/" . ltrim($u, '/'));
        if ($cc !== 200) {
            $ruins[] = "$path=$cc";
        }
    }
    $erro = preg_match('/(Fatal error|Parse error|Warning:|Notice:|Uncaught|Whoops)/', $h) ? 'SIM' : 'nao';
    $ok = $c === 200 && count($usa) > 0 && !$ruins && $erro === 'nao';
    if (!$ok) {
        $falhas++;
    }
    echo ($ok ? '[OK]    ' : '[FALHA] ') . "$skin: pagina=$c recursos_da_skin=" . count($usa) . ' quebrados=' . (count($ruins) ? implode(',', array_slice($ruins, 0, 4)) : '0') . " erro_php_na_pagina=$erro\n";
}
// volta ao padrao
list($c, $h) = rq("$base/?_task=settings&_action=edit-prefs&_section=general&_framed=1");
rq("$base/?_task=settings&_action=save-prefs", ['_token' => tok($h), '_section' => 'general', '_skin' => 'elastic', '_framed' => 1]);
list($c, $h) = rq("$base/?_task=mail&_mbox=INBOX");
echo 'skin final: ' . (strpos($h, 'skins/elastic/') !== false ? 'elastic (padrao restaurado)' : 'NAO RESTAURADA') . "\n";
@unlink($jar);
echo "RESUMO falhas=$falhas\n";
exit($falhas ? 1 : 0);
