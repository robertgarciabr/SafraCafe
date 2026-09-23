<?php
// Stalwart usa certificado autoassinado (rcgen) para IMAP/SMTP interno na rede Docker.
// A conexao Roundcube -> Stalwart nunca sai da rede interna do Docker; desabilitar
// verify_peer eh seguro neste contexto especifico (nao afeta TLS publico do Caddy).
$config['imap_conn_options'] = [
    'ssl' => [
        'verify_peer'       => false,
        'verify_peer_name'  => false,
        'allow_self_signed' => true,
    ],
];
$config['smtp_conn_options'] = [
    'ssl' => [
        'verify_peer'       => false,
        'verify_peer_name'  => false,
        'allow_self_signed' => true,
    ],
];
