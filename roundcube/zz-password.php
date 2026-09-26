<?php
// Troca de senha pelo webmail (Configuracoes > Senha) via JMAP do Stalwart, com o login do proprio
// usuario. Driver: roundcube/jmap_password_driver.php, montado como drivers/jmap.php.
$config['password_driver'] = 'jmap';
$config['password_jmap_url'] = 'https://stalwart';
// O plugin nao carrega os padroes do .dist: exigir a senha atual e um minimo de tamanho.
$config['password_confirm_current'] = true;
$config['password_minimum_length'] = 8;
