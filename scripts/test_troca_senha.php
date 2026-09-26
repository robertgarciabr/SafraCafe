<?php
// Teste da troca de senha pelo Roundcube (driver JMAP). Chamado por scripts/final_validation.sh; roda DENTRO do
// container do Roundcube (php via stdin). SO na conta test@: cada caso termina com a senha original de volta.
// Env: RU usuario (test@), RP senha original, AU/AP admin (so para recuperar a conta se um caso a deixar estranha).
// Saida: uma linha [OK]/[FALHA] por caso e "RESUMO falhas=N". Exit 0 ok, 1 falhas, 2 senha original NAO restaurada.
$U    = getenv('RU');
$ORIG = getenv('RP');
$AU   = getenv('AU');
$AP   = getenv('AP');
if ($U !== 'test@ronaldohomeserver.com' || !$ORIG) {
    fwrite(STDERR, "usuario inesperado: abortando\n");
    exit(2);
}
$BASE   = 'http://localhost';
$STAL   = 'https://stalwart';
$JARS   = [];
$FALHAS = 0;
register_shutdown_function(function () use (&$JARS) {
    foreach ($JARS as $j) {
        @unlink($j);
    }
});

function http($url, $opts = [])
{
    $ch = curl_init($url);
    $o = [CURLOPT_RETURNTRANSFER => 1, CURLOPT_TIMEOUT => 40, CURLOPT_SSL_VERIFYPEER => false, CURLOPT_SSL_VERIFYHOST => 0] + $opts;
    curl_setopt_array($ch, $o);
    $r = curl_exec($ch);
    $c = curl_errno($ch) ? 0 : (int) curl_getinfo($ch, CURLINFO_HTTP_CODE);
    curl_close($ch);

    return [$c, (string) $r];
}

// A senha vale no Stalwart? (login HTTP Basic no JMAP, aceita qualquer caractere)
function works($u, $p)
{
    global $STAL;
    if (strpos($u . $p, "\0") !== false) {
        return false; // o cURL nem monta a requisicao com byte nulo
    }
    list($c) = http("$STAL/.well-known/jmap", [CURLOPT_USERPWD => "$u:$p", CURLOPT_HTTPAUTH => CURLAUTH_BASIC, CURLOPT_FOLLOWLOCATION => 1]);

    return $c === 200;
}

function rq($jar, $url, $post = null)
{
    $o = [CURLOPT_COOKIEJAR => $jar, CURLOPT_COOKIEFILE => $jar];
    if ($post !== null) {
        $o[CURLOPT_POST] = 1;
        $o[CURLOPT_POSTFIELDS] = http_build_query($post);
    }

    return http($url, $o);
}

function tok($h)
{
    if (preg_match('/"request_token":"([^"]+)"/', $h, $m)) {
        return $m[1];
    }

    return preg_match('/name="_token" value="([^"]+)"/', $h, $m) ? $m[1] : '';
}

// Login no Roundcube pela tela. Devolve o arquivo de cookies (sessao) ou null. Com limite de tentativas, espera e repete.
function web_login($u, $p, $tries = 4)
{
    global $BASE, $JARS;
    for ($try = 0; $try < $tries; $try++) {
        $jar = tempnam('/tmp', 'zz-rc-');
        $JARS[] = $jar;
        list($c, $h) = rq($jar, "$BASE/?_task=login");
        rq($jar, "$BASE/?_task=login", [
            '_task' => 'login', '_action' => 'login', '_timezone' => 'America/Sao_Paulo', '_url' => '',
            '_user' => $u, '_pass' => $p, '_token' => tok($h),
        ]);
        list($c, $h) = rq($jar, "$BASE/?_task=mail&_mbox=INBOX");
        if ($c === 200 && strpos($h, 'rcmloginuser') === false) {
            return $jar;
        }
        sleep(25);
    }

    return null;
}

// Tela de senha + envio do formulario, como o navegador. Devolve [http, mensagem].
function web_change($jar, $cur, $new, $conf = null, $token = null)
{
    global $BASE;
    list($c, $h) = rq($jar, "$BASE/?_task=settings&_action=plugin.password");
    $t = $token ?? tok($h);
    list($c, $h) = rq($jar, "$BASE/?_task=settings&_action=plugin.password-save", [
        '_token' => $t, '_curpasswd' => $cur, '_newpasswd' => $new, '_confpasswd' => $conf ?? $new,
    ]);
    $msg = preg_match('/display_message\("((?:[^"\\\\]|\\\\.)*)","(\w+)"/', $h, $m) ? "{$m[2]}: " . stripslashes($m[1]) : 'sem mensagem';

    return [$c, $msg];
}

// Recuperação do test@ pelo admin (só se algo deixar a conta com senha desconhecida).
function admin_reset($pw)
{
    global $STAL, $AU, $AP;
    if (!$AU || !$AP) {
        return false;
    }
    $body = json_encode([
        'using'       => ['urn:ietf:params:jmap:core', 'urn:stalwart:jmap'],
        'methodCalls' => [['x:Account/set', ['accountId' => 'b', 'update' => ['g' => ['credentials/0/secret' => $pw]]], '0']],
    ]);
    list($c, $r) = http("$STAL/jmap/", [
        CURLOPT_USERPWD => "$AU:$AP", CURLOPT_HTTPAUTH => CURLAUTH_BASIC, CURLOPT_POST => 1, CURLOPT_POSTFIELDS => $body,
        CURLOPT_HTTPHEADER => ['Content-Type: application/json'],
    ]);

    return $c === 200 && strpos($r, '"updated"') !== false;
}

function linha($ok, $nome, $txt)
{
    global $FALHAS;
    if (!$ok) {
        $FALHAS++;
    }
    echo ($ok ? '[OK]    ' : '[FALHA] ') . $nome . ': ' . $txt . "\n";
}

function ver($s)
{
    return json_encode($s, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES);
}

// Garante que a senha original vale; senão recupera pelo admin.
function restaurar_orig($cands = [])
{
    global $U, $ORIG;
    if (works($U, $ORIG)) {
        return 'ok';
    }
    foreach ($cands as $c) {
        if ($c !== '' && works($U, $c)) {
            $jar = web_login($U, $c);
            if ($jar) {
                web_change($jar, $c, $ORIG);
            }
            if (works($U, $ORIG)) {
                return 'ok (pela tela)';
            }
        }
    }

    return admin_reset($ORIG) && works($U, $ORIG) ? 'RECUPERADA PELO ADMIN' : 'FALHOU';
}

// ---------- sessao principal (um login só: o Roundcube limita tentativas de login) ----------
$S = web_login($U, $ORIG);
linha($S !== null, 'login no Roundcube com a senha original', $S ? 'entrou' : 'nao entrou');
if (!$S) {
    echo "RESUMO falhas=$FALHAS\n";
    exit(1);
}

// nome, nova, expect (change|reject|either), confirmacao, testar-login-web-com-a-nova, senha-atual-digitada
$casos = [
    ['caracteres especiais ascii', 'Aa1!@#$%^&*()_+-=[]{};\':",./<>?\\|~`', 'change', null, true, null],
    ['aspas, barra e json', '"\'"\'\\"{"secret":"x"}\u0041 Aa1', 'change', null, true, null],
    ['espacos no meio', 'Aa1 senha com espacos no meio', 'change', null, false, null],
    ['espacos nas bordas', '  Aa1 bordas  ', 'either', null, false, null],
    ['acentos e emoji', 'Sênha-çãõ-Ünï-Aa1-日本語-😀', 'change', null, true, null],
    ['128 caracteres fortes', hash('sha512', 'zz-teste'), 'change', null, true, null],
    ['129 caracteres (acima do limite)', hash('sha512', 'zz-teste') . 'a', 'reject', null, false, null, 'at most 128'],
    ['200 caracteres repetidos', str_repeat('Aa1x', 50), 'reject', null, false, null],
    ['senha fraca (repeticao)', 'abcabcabcabc', 'reject', null, false, null, 'weak'],
    ['dois-pontos', '::a:b::Aa1::', 'change', null, false, null],
    ['codificacao de formulario', '100%&a=b+c d Aa1;x%41%42', 'change', null, false, null],
    ['html e sql', '<script>alert(1)</script>\';DROP TABLE users;--Aa1', 'change', null, false, null],
    ['quebra de linha', "Aa1\nBb2-linha2", 'either', null, true, null],
    ['cr lf', "Aa1\r\nBb2xx", 'either', null, false, null],
    ['tabulacao', "Aa1\tBb2-tab-xx", 'either', null, false, null],
    ['byte nulo', "Aa1\0Bb2-nulo-xx", 'either', null, false, null],
    ['so espacos (8)', '        ', 'either', null, false, null],
    ['8 caracteres aleatorios (fraca pela politica do Stalwart)', 'q7#Zk!9v', 'reject', null, false, null, 'weak'],
    ['7 caracteres (curta)', 'Aa1-xY9', 'reject', null, false, null],
    ['nova vazia', '', 'reject', null, false, null],
    ['confirmacao diferente', 'Aa1-Valida-xx', 'reject', 'Aa1-Outra-xxxx', false, null],
    ['igual a atual', $ORIG, 'either', null, false, null],
    ['senha atual errada', 'Aa1-Valida-xx', 'reject', null, false, 'senha-atual-errada-zz'],
];

foreach ($casos as $cs) {
    list($nome, $cand, $expect, $conf, $webLogin, $curDigitada) = $cs;
    $deve = $cs[6] ?? null;
    $cur = $curDigitada ?? $ORIG;
    list($http, $msg) = web_change($S, $cur, $cand, $conf);
    $o = works($U, $ORIG);
    $c = ($cand === '' ? false : works($U, $cand));
    $extra = '';
    if ($c && !$o) {
        $estado = 'ALTEROU (a senha digitada vale)';
        if ($webLogin) {
            $j = web_login($U, $cand, 2);
            $extra = $j ? ' | login web com a nova: ok' : ' | login web com a nova: FALHOU';
            if (!$j) {
                $extra .= ' (usuario ficaria sem entrar no webmail)';
            }
        }
    } elseif ($o && !$c) {
        $estado = 'RECUSOU (original vale)';
    } elseif ($o && $c) {
        $estado = 'sem mudanca efetiva';
    } else {
        $estado = 'FICOU SEM SENHA CONHECIDA';
    }
    // restaura: a sessão $S guarda a senha atual; tenta pela tela, depois pelo restante
    if (!$o) {
        list($h2, $m2) = web_change($S, $cand, $ORIG);
        $r = restaurar_orig([$cand, trim($cand), rtrim($cand), explode("\0", $cand)[0], preg_replace('/\s+/', '', $cand)]);
        $extra .= " | restauracao: $r";
        if ($r === 'FALHOU') {
            echo "RESTAURACAO FALHOU no caso '$nome'\n";
            echo "RESUMO falhas=" . ($FALHAS + 1) . "\n";
            exit(2);
        }
        // a sessão pode ter perdido o vínculo da senha: reabre se preciso
        $S = web_login($U, $ORIG) ?: $S;
    }
    $ok = true;
    $motivo = '';
    if ($estado === 'FICOU SEM SENHA CONHECIDA') {
        $ok = false; $motivo = ' (conta ficou com senha diferente da digitada)';
    } elseif ($expect === 'change' && $estado !== 'ALTEROU (a senha digitada vale)') {
        $ok = false; $motivo = ' (senha valida foi recusada)';
    } elseif ($expect === 'reject' && strpos($estado, 'ALTEROU') === 0) {
        $ok = false; $motivo = ' (senha invalida foi aceita)';
    } elseif ($deve && stripos($msg, $deve) === false) {
        $ok = false; $motivo = " (a tela nao explica o motivo: esperava '$deve')";
    } elseif (strpos($extra, 'FALHOU') !== false && strpos($extra, 'login web') !== false) {
        $ok = false; $motivo = ' (nao entra no webmail com a nova senha)';
    }
    linha($ok, $nome, "$estado | tela: " . $msg . $extra . $motivo);
}

// ---------- sem sessão e token falso: não pode mudar nada ----------
$jarSem = tempnam('/tmp', 'zz-rc-');
$JARS[] = $jarSem;
list($h, $m) = web_change($jarSem, $ORIG, 'Aa1-SemLogin-xx', null, 'token-qualquer');
linha(works($U, $ORIG) && !works($U, 'Aa1-SemLogin-xx'), 'sem login', "senha nao mudou (http $h)");
list($h, $m) = web_change($S, $ORIG, 'Aa1-TokenFalso-xx', null, 'tokenfalso1234567890tokenfalso1234');
linha(works($U, $ORIG) && !works($U, 'Aa1-TokenFalso-xx'), 'token CSRF falso', "senha nao mudou (http $h; $m)");

// ---------- 12 tentativas erradas seguidas: nada trava e o original continua valendo ----------
for ($i = 0; $i < 12; $i++) {
    web_change($S, "errada-$i", 'Aa1-Valida-xx');
}
linha(works($U, $ORIG), '12 tentativas com senha atual errada', 'senha original continua valendo no Stalwart');
$j = web_login($U, $ORIG);
linha($j !== null, '12 tentativas com senha atual errada (webmail)', $j ? 'login no webmail continua funcionando' : 'login no webmail ficou bloqueado');
if ($j) {
    $S = $j;
}

// ---------- duas trocas seguidas ----------
list($h, $m) = web_change($S, $ORIG, 'Aa1-Primeira-xx');
$a = works($U, 'Aa1-Primeira-xx') && !works($U, $ORIG);
list($h, $m) = web_change($S, 'Aa1-Primeira-xx', 'Aa1-Segunda-xx');
$b = works($U, 'Aa1-Segunda-xx') && !works($U, 'Aa1-Primeira-xx');
list($h, $m) = web_change($S, 'Aa1-Segunda-xx', $ORIG);
$c = works($U, $ORIG) && !works($U, 'Aa1-Segunda-xx');
linha($a && $b && $c, 'tres trocas seguidas na mesma sessao', "1a=" . ver($a) . " 2a=" . ver($b) . " volta=" . ver($c));
if (!works($U, $ORIG)) {
    restaurar_orig(['Aa1-Primeira-xx', 'Aa1-Segunda-xx']);
}

// ---------- driver direto: falhas de rede e de caminho ----------
if (!defined('PASSWORD_SUCCESS')) {
    define('PASSWORD_CRYPT_ERROR', 1);
    define('PASSWORD_ERROR', 2);
    define('PASSWORD_CONNECT_ERROR', 3);
    define('PASSWORD_IN_HISTORY', 4);
    define('PASSWORD_CONSTRAINT_VIOLATION', 5);
    define('PASSWORD_SUCCESS', 0);
}
class rcmail
{
    public static $url = 'https://stalwart';
    public $config;
    public static function get_instance()
    {
        $r = new rcmail();
        $r->config = new class {
            public function get($k, $d = null)
            {
                return $k === 'password_jmap_url' ? rcmail::$url : $d;
            }
        };

        return $r;
    }
}
require '/var/www/html/plugins/password/drivers/jmap.php';
$drv = new rcube_jmap_password();
rcmail::$url = 'https://127.0.0.1:9';
linha($drv->save($ORIG, 'Aa1-Rede-xx', $U) === PASSWORD_CONNECT_ERROR, 'driver: Stalwart fora do ar', 'devolve erro de conexao e nao muda nada');
rcmail::$url = 'https://stalwart/caminho-inexistente';
linha($drv->save($ORIG, 'Aa1-Rede-xx', $U) === PASSWORD_ERROR, 'driver: caminho da API errado', 'devolve erro e nao muda nada');
rcmail::$url = 'https://stalwart';
linha($drv->save('errada', 'Aa1-Rede-xx', $U) === PASSWORD_ERROR, 'driver: senha atual errada', 'devolve erro');
linha($drv->save($ORIG, 'Aa1-Rede-xx', 'usuario-que-nao-existe@ronaldohomeserver.com') === PASSWORD_ERROR, 'driver: usuario inexistente', 'devolve erro');
linha($drv->save($ORIG, 'Aa1-Rede-xx', 'aproval@ronaldohomeserver.com') === PASSWORD_ERROR, 'driver: senha do test@ usada como se fosse de aproval@', 'devolve erro (outra conta nao muda)');
linha(works($U, $ORIG) && !works($U, 'Aa1-Rede-xx'), 'driver: nenhuma falha acima mudou a senha', 'original continua valendo');

// ---------- fim: original de volta ----------
$fim = works($U, $ORIG);
$jf = web_login($U, $ORIG);
linha($fim && $jf !== null, 'estado final', 'senha original vale no Stalwart e no webmail');
echo "RESUMO falhas=$FALHAS\n";
exit($fim ? ($FALHAS > 0 ? 1 : 0) : 2);
