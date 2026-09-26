<?php
// Auxiliar de scripts/final_validation.sh: troca a senha pela tela do Roundcube (Configuracoes > Senha),
// como o navegador faria. Roda DENTRO do container do Roundcube (php via stdin).
// Env: RU usuario, RL senha do login (padrao: RC), RC senha atual digitada, RN senha nova.
$base = 'http://localhost';
$jar  = '/tmp/zz-rc-cookies.txt';
@unlink($jar);
$user = getenv('RU');
$cur  = getenv('RC');
$new  = getenv('RN');
$login = getenv('RL') ?: $cur;

function rq($url, $post = null)
{
    global $jar;
    $ch = curl_init($url);
    curl_setopt_array($ch, [
        CURLOPT_RETURNTRANSFER => 1,
        CURLOPT_COOKIEJAR      => $jar,
        CURLOPT_COOKIEFILE     => $jar,
        CURLOPT_TIMEOUT        => 30,
    ]);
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
rq("$base/?_task=login", [
    '_task' => 'login', '_action' => 'login', '_timezone' => 'America/Sao_Paulo', '_url' => '',
    '_user' => $user, '_pass' => $login, '_token' => tok($h),
]);
list($c, $h) = rq("$base/?_task=settings&_action=plugin.password");
$tela = strpos($h, '_curpasswd') !== false ? 1 : 0;
list($c, $h) = rq("$base/?_task=settings&_action=plugin.password-save", [
    '_token' => tok($h), '_curpasswd' => $cur, '_newpasswd' => $new, '_confpasswd' => $new,
]);
echo "tela_com_senha_atual=$tela http=$c\n";
@unlink($jar);
