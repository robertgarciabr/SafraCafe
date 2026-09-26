<?php

/**
 * Driver de troca de senha do plugin `password` do Roundcube para o Stalwart 0.16+ (JMAP).
 *
 * O driver `stalwart` que vem com o Roundcube usa a API antiga (/api/principal), que nao existe
 * mais no 0.16. Aqui o proprio usuario troca a propria senha (permissao `sysAccountPasswordUpdate`
 * do papel User): autentica com o login dele e envia `x:AccountPassword/set` com a senha atual
 * (`currentSecret`) e a nova (`secret`). Nao usa chave de API nem credencial de administrador.
 * Montado em /var/www/html/plugins/password/drivers/jmap.php (docker-compose.mail.yml).
 */
class rcube_jmap_password
{
    private function http($url, $userpwd, $json = null)
    {
        $ch = curl_init($url);
        $headers = ['Accept: application/json'];
        $opts = [
            CURLOPT_RETURNTRANSFER => true,
            CURLOPT_FOLLOWLOCATION => true,
            CURLOPT_MAXREDIRS      => 3,
            CURLOPT_TIMEOUT        => 10,
            CURLOPT_USERPWD        => $userpwd,
            CURLOPT_HTTPAUTH       => CURLAUTH_BASIC,
            // Rede interna do Docker (certificado do Stalwart autoassinado), como o IMAP/SMTP.
            CURLOPT_SSL_VERIFYPEER => false,
            CURLOPT_SSL_VERIFYHOST => 0,
        ];
        if ($json !== null) {
            $headers[] = 'Content-Type: application/json';
            $opts[CURLOPT_POST] = true;
            $opts[CURLOPT_POSTFIELDS] = $json;
        }
        $opts[CURLOPT_HTTPHEADER] = $headers;
        curl_setopt_array($ch, $opts);
        $body = curl_exec($ch);
        $code = curl_errno($ch) ? 0 : (int) curl_getinfo($ch, CURLINFO_HTTP_CODE);
        curl_close($ch);

        return [$code, is_string($body) ? $body : ''];
    }

    public function save($curpass, $newpass, $username)
    {
        $base    = rtrim(rcmail::get_instance()->config->get('password_jmap_url', 'https://stalwart'), '/');
        $userpwd = $username . ':' . $curpass;

        list($code, $body) = $this->http($base . '/.well-known/jmap', $userpwd);
        if ($code === 0) {
            return PASSWORD_CONNECT_ERROR;
        }
        if ($code !== 200) {
            return PASSWORD_ERROR;
        }

        $session = json_decode($body, true);
        $account = $session['primaryAccounts']['urn:ietf:params:jmap:mail'] ?? null;
        if (!$account && !empty($session['accounts'])) {
            $account = array_key_first($session['accounts']);
        }
        if (!$account) {
            return PASSWORD_ERROR;
        }

        $request = json_encode([
            'using'       => ['urn:ietf:params:jmap:core', 'urn:stalwart:jmap'],
            'methodCalls' => [[
                'x:AccountPassword/set',
                [
                    'accountId' => $account,
                    'update'    => ['singleton' => ['secret' => $newpass, 'currentSecret' => $curpass]],
                ],
                '0',
            ]],
        ]);

        list($code, $body) = $this->http($base . '/jmap/', $userpwd, $request);
        if ($code === 0) {
            return PASSWORD_CONNECT_ERROR;
        }
        $resp = json_decode($body, true);
        $set  = $resp['methodResponses'][0][1] ?? [];

        if ($code === 200 && isset($set['updated']) && array_key_exists('singleton', $set['updated'])) {
            return PASSWORD_SUCCESS;
        }

        // Senha recusada pela politica do Stalwart (fraca, maior que 128 caracteres...): mostra o motivo.
        $motivo = $set['notUpdated']['singleton'] ?? [];
        if (($motivo['type'] ?? '') === 'invalidProperties' && !empty($motivo['description'])) {
            return [
                'code'    => PASSWORD_CONSTRAINT_VIOLATION,
                'message' => substr(strip_tags((string) $motivo['description']), 0, 300),
            ];
        }

        return PASSWORD_ERROR;
    }
}
