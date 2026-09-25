# Runbook de Infraestrutura — SafraCafé

Operação de VM, Docker, Cloudflare, Stalwart e deploy, mais o histórico do projeto (incidentes, lições, status, descrições). As **regras** ficam em [`AGENTS.md`](../AGENTS.md).

## 1. Infraestrutura em produção

### GCP
- VM `homeserver` (Debian 12 minimal headless), `e2-small` (2 vCPU compartilhadas, 2 GB RAM, 30 GB SSD), zona `southamerica-east1-a`, IP estático `35.199.88.67` (`homeserver-static-ip`), Docker Engine + Compose v2.
- App em `/home/ronal/SafraCafe`: NÃO é repo git (deploy por cópia); o app roda por imagem Docker e a cópia dos fontes é antiga. Arquivos avulsos: `git archive --format=tar HEAD | gzip` + `scp`, depois `sudo cp` e `sudo chown`.
- SSH: OS Login permanente (`enable-oslogin=TRUE`), usuário `segadreammilestone_gmail_com`, chave `C:\Users\ronal\.ssh\google_compute_engine` (registrada com `gcloud compute os-login ssh-keys add`; já usada por outros agentes: nunca apagar/regenerar; `rm` + regenerar já destruiu o acesso antigo). gcloud no PowerShell: usar o caminho completo do `.cmd` (`& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" ...`), porque a Execution Policy bloqueia os `.ps1`.
- Backups: `scripts/backup_db.sh` (SQLite WAL online com `.backup`, `gzip -9`, retenção 14 dias em `/home/ronal/backups/safracafe`, diário 03:00). `scripts/backup_mail.sh` (volumes `mail_db|mail_config|mail_data` do Stalwart + 2 do Roundcube, via `docker run --rm -v <vol>:/data:ro alpine tar czf`, SEM parar container; `safracafe-backup-mail.timer` 03:15, 14 dias). `scripts/prune_stalwart_logs.sh` + `safracafe-prune-stalwart-logs.timer` 03:30, 14 dias.
- Logs Docker: `/etc/docker/daemon.json` `json-file`, `max-size 50m`, `max-file 3`.
- Firewall: `allow-mail-ports` (25, 587, 465, 993); `allow-mail-caddy-9443` e `allow-mail-caddy-8443` só para os ranges da Cloudflare (https://www.cloudflare.com/ips-v4). 4110 fechada (sem listener). O Stalwart não publica portas web (removidos `4110:4110` e `8443:443`, achado de 2026-09-23); o `caddy-mail` publica `9443:443` e `8443:443`.

### DNS e Cloudflare
- Registrador Google Cloud Domains (`ronaldohomeserver.com`); DNS autoritativo Google Cloud DNS (`ronaldohomeserver-zone`) espelhado na Cloudflare; NS `ns-cloud-a1..a4.googledomains.com.`
- A → `35.199.88.67`: `safracafe`, `cafe`, `webmail`, `mailadmin`, `mail`. `mail` é DNS-only (MX exige; a Cloudflare não faz proxy da 25); `mailadmin` é proxied.
- Correio: MX `mail.ronaldohomeserver.com` (10); SPF `"v=spf1 mx -all"`; DMARC `p=reject; rua=mailto:postmaster@ronaldohomeserver.com`; DKIM do Stalwart `v1-rsa-20260924` e `v1-ed25519-20260924`; CNAME `autoconfig`, `autodiscover`, `mta-sts`, `ua-auto-config` → `mail`; TXT `_mta-sts`, `_smtp._tls`, `_ua-auto-config` (publicados pelo `dnsManagement` Automatic do Stalwart). Brevo: TXT `brevo-code` e CNAME `brevo1/2._domainkey` (seção 3).
- Cloudflare: SSL `Full`, Always HTTPS, TLS mínimo 1.2. Token escopado (DNS Edit + Rulesets Edit) não lê Zone Settings; a Global Key lê. Credenciais em `.agent-secrets.local`.
- Origin Rules (`action: route`, `origin.port`, plano Free): `webmail|mailadmin|mail` → porta 9443; domínio raiz → 8443 em regra SEPARADA. 9443 não é porta oficial da Cloudflare (443, 2053, 2083, 2087, 2096, 8443): ao pôr o 4º host (raiz) na mesma regra, ela não aplicou o rewrite (SYN chegava na 443 → erro 525). Antes de mexer em SSL/cache/firewall, `tcpdump -i any -n port <porta>` na VM mostra em segundos de que lado está o problema.

### Stacks Docker (dois, isolados por rede, nunca misturados)
- `docker-compose.saas.yml` (projeto `safracafe-saas`): `safracafe`, `caddy`, `smtp-proxy`; rede `saasnet`; portas 80/443.
- `docker-compose.mail.yml` (projeto `safracafe-mail`): `stalwart`, `roundcube`, `caddy-mail`, `web`; rede `mailnet`. Roteamento por domínio via Origin Rule. `Caddyfile.mail` usa `tls internal` (a Cloudflare em Full não valida a origem; evita conflito da porta 80 com o Caddy do SaaS). O `caddy-mail` fala com o Stalwart direto em `https://stalwart:443` (antes era via gateway Docker).
- `web` (`caddy:2-alpine`, `./web-static:/usr/share/caddy:ro`): vitrine estática em `ronaldohomeserver.com/produtos/*`, roteada por `reverse_proxy web:80`. Novo produto = `web-static/produtos/<nome>/index.html` copiado ao servidor, sem tocar em compose.
- Reboot completo (`gcloud compute instances reset`): os containers sobem sozinhos (`restart: always`), com dados intactos.
- Imagens `:latest` do mail são intencionais: o usuário prefere o risco de quebra por atualização manual (`docker compose pull`) ao de ficar exposto a vulnerabilidade sem pin.
- `STALWART_LOG_LEVEL=info` em produção (`trace` só gera overhead, não dá log legível).
- `Caddyfile.saas`:
  ```caddy
  {
      servers {
          trusted_proxies static <15 faixas IPv4 e 7 IPv6 da Cloudflare>
          client_ip_headers CF-Connecting-IP
      }
  }
  safracafe.ronaldohomeserver.com, cafe.ronaldohomeserver.com {
      reverse_proxy safracafe:8080 {
          header_up X-Forwarded-For {client_ip}
      }
      encode gzip zstd
      header {
          Strict-Transport-Security "max-age=31536000; includeSubDomains; preload"
          X-Frame-Options "DENY"
          X-Content-Type-Options "nosniff"
          Referrer-Policy "strict-origin-when-cross-origin"
          Permissions-Policy "geolocation=(self), microphone=(), camera=(), payment=()"
          Content-Security-Policy "default-src 'self'; script-src 'self' 'unsafe-inline' 'unsafe-eval' https://cdn.tailwindcss.com https://unpkg.com https://cdn.jsdelivr.net; style-src 'self' 'unsafe-inline' https://fonts.googleapis.com; font-src 'self' https://fonts.gstatic.com; img-src 'self' data: https:; connect-src 'self' https://api.open-meteo.com;"
          -x-powered-by
          -via
          -server
      }
  }
  ```
  IP do visitante: sem o bloco global e o `header_up`, o app recebia o IP da Cloudflare no `X-Forwarded-For` (limite de login por IP impreciso); o Caddy só confia em `CF-Connecting-IP` quando a conexão vem de faixa da Cloudflare (lista em https://www.cloudflare.com/ips-v4 e ips-v6: atualizar se mudar), e um acesso direto ao servidor que tente forjar o cabeçalho é ignorado (provado em 2026-09-25). Aplicar mudança: `sudo cp` no `Caddyfile.saas` + `docker exec safracafe-saas-caddy-1 caddy reload --config /etc/caddy/Caddyfile --adapter caddyfile`; validar antes com `caddy validate`. Cópia anterior (CRLF) na VM: `/home/ronal/Caddyfile.saas.antes-cf`.
  TLS do SaaS automático (ACME Let's Encrypt/ZeroSSL): certificado atual emitido em 2026-09-22 e válido até 2026-12-21 (lido direto no servidor em 2026-09-25, depois do reload do Caddy); o Caddy renova sozinho (não medi quantos dias antes) e a renovação só se comprova na data. Conferir: `echo | openssl s_client -connect 35.199.88.67:443 -servername safracafe.ronaldohomeserver.com | openssl x509 -noout -enddate`. CSP mantém `unsafe-inline/eval` por causa do Tailwind CDN (bloquear destrói a folha de estilos; CSS estático offline exigido antes).

### App `safracafe`
- `Dockerfile` multi-stage `rust:1-slim` (cache de dependências) → `debian:trixie-slim`; usuário `appuser:safracafe` (10001). Volume `safracafe_app_data` em `/usr/app/data`.
- Env (`docker-compose.saas.yml`): `LOCO_ENV=production`, `PORT=8080`, `BINDING=0.0.0.0`, `HOST` e `CORS_ALLOWED_ORIGIN` = `https://safracafe.ronaldohomeserver.com`, `DATABASE_URL=sqlite:///usr/app/data/safracafe_production.sqlite?mode=rwc`, `DB_AUTO_MIGRATE=true`; `JWT_SECRET` e `SMTP_PASSWORD` vêm do `.env` da VM (não versionado).
- E-mail transacional: app → `smtp-proxy:1465` (texto puro, rede interna, `SMTP_USER=admin@ronaldohomeserver.com`) → TLS até `stalwart:465` → relay Brevo (GCP bloqueia a 25 de saída). NUNCA o app direto em SMTP externo.
- **Deploy por imagem** (padrão): no PC (WSL) `git archive --format=tar HEAD | docker build -t safracafe-safracafe:latest -`; na VM `docker tag safracafe-safracafe:latest safracafe-safracafe:prev`; `docker save safracafe-safracafe:latest | gzip | ssh ... 'gunzip | sudo docker load'`; recriar só o app: `cd /home/ronal/SafraCafe && sudo docker compose -p safracafe-saas -f docker-compose.saas.yml up -d --no-deps --force-recreate safracafe`. Rollback: `docker tag safracafe-safracafe:prev safracafe-safracafe:latest` + o mesmo `up -d --no-deps --force-recreate safracafe`. Build direto na VM só como fallback (45-55 min).
- Operação: logs `sudo docker logs --tail 50 -f safracafe-saas-safracafe-1`; subir stack SaaS `... -p safracafe-saas -f docker-compose.saas.yml up -d` (NUNCA `--build`); stack de mail `... -p safracafe-mail -f docker-compose.mail.yml up -d`.
- Painel `/coffee`: o login abre em `/coffee` (`/coffee/login` redireciona para `/coffee`); `/admin` é honeypot (qualquer método, 307 → Rick Roll) e cada acesso é gravado em `admin_access_attempts` e listado no painel; 2FA TOTP (RFC 6238, QR na 1ª ativação); sessão idle 30 min, absoluta 2 h, janela TOTP 2 min (cookie `coffee_2fa_pending`); auditoria anti-brute-force, indicadores do censo cafeeiro, barômetro de cotações, colunas de assinatura SaaS (`subscription_plan`…); tudo no mesmo binário.

## 2. Stalwart (e-mail)
- Config pós-setup fica no RocksDB (volume `mail_db`), lida e escrita só por JMAP (`POST /jmap/`, objetos `x:`); não é versionável e não sobrevive a seed do zero. Mudança pela WebUI vale com Actions > Reload > Server settings; várias exigem `docker restart safracafe-mail-stalwart-1` (listeners, BlockedIp, tracer, `MtaOutboundStrategy`, rotas).
- **Acesso JMAP hoje**: o painel público `mailadmin` devolve 403 a scripts (Cloudflare) e a 8080 (`http-recovery`, só no bootstrap) está fechada. Funciona: da VM, `wget` dentro de `safracafe-mail-caddy-mail-1` para `https://stalwart:443/jmap/` (sessão em `/.well-known/jmap`, conta `b`) com Basic auth; login e corpo por stdin do ssh, em bytes (no Windows, `\n` vira `\r\n` e quebra a URL).
- Listeners: 25, 465, 587 (`submission`, STARTTLS; recriado via `x:NetworkListener/set` no formato do `smtp`, bind `[::]:587`, `tlsImplicit:false`), 993, 995, 4190, 443. Conferir a lista após qualquer reset (sem 587 o Roundcube não envia). A porta 25 recebe do público (scanners `66.132.172.42` e `23.92.16.189` no log); o timeout no smoke externo é bloqueio de saída da operadora local; firewall da 25 aberto a `0.0.0.0/0`.
- Contas (criadas via `x:Account/set`, `@type: User`, `roles: User`, `domainId: b`): `admin`, `ronaldo`, `rogerio`, `aproval` (id `f`), `test` (id `g`, EXCLUSIVA da validação final; a antiga `teste@`, id `e`, foi apagada). Credenciais em `.agent-secrets.local`.
- **Certificado**: Let's Encrypt real (`*.ronaldohomeserver.com` + apex), ACME DNS-01 pela Cloudflare, 90 dias, renovação automática (`nextRetry` 2026-11-23, comprovável só na data), servido em 465/587/993. JMAP: `x:DnsServer` (Cloudflare), `x:AcmeProvider` (`Dns01`), `x:Domain` com `dnsManagement` e `certificateManagement` = `Automatic` (publica também DKIM/MX/SRV/autoconfig; SPF intacto). Lições: `directory` do AcmeProvider é só leitura (staging→produção = AcmeProvider novo e apontar o Domain); Domain no-op + restart não dispara o pedido, o que funcionou foi alternar `certificateManagement` `Manual`→`Automatic` com o novo `acmeProviderId`; apagar (`x:Certificate/set destroy`) o cert de staging antes de reemitir. Testado antes no staging.
- **Logs**: tracer "Log file" em `/var/lib/stalwart/logs` (volume `mail_db`; criar uma vez com `docker exec -u root ... mkdir -p /var/lib/stalwart/logs && chown stalwart:stalwart ...`; mudar o tracer exigiu `docker restart`). Diagnóstico de entrega: `grep -a "delivery.delivered\|auth-failed" /var/lib/stalwart/logs/stalwart.<data>`.
- **Auto-ban**: `Security.scanBanPaths` (`*.php*`, `*/wp-*`, `*xmlrpc*`) bania o IP do Caddy (`172.19.0.2`) para sempre (log `security.ip-blocked`/`security.scan-ban`, ex.: `/wp-login.php`) (`expiresAt: null`, persiste em restart/reboot) → painel com 502/reset só no HTTP (TLS ok). Fix: `x:BlockedIp/set destroy`, `x:AllowedIp/set create` `172.19.0.0/16` (`mailnet`), `x:Security/set` `scanBanPaths: {}`, restart. Manter o ban do scanner real `66.132.172.42`. Se o painel voltar a dar 502: PRIMEIRO `x:BlockedIp/get`, antes de mexer em container ou dados.
- **Painel/OAuth**: `STALWART_PUBLIC_URL=https://mailadmin.ronaldohomeserver.com` no compose (o issuer OAuth vem de `defaultHostname`/`STALWART_PUBLIC_URL`, não de `STALWART_HOSTNAME`; o navegador não conclui OAuth em `mail`, que é DNS-only). "Permissive CORS policy" (Settings > Network > HTTP > Security) + Reload.
- **Roundcube**: `ROUNDCUBEMAIL_SMTP_SERVER=tls://stalwart` (porta 587). Sem `tls://` ele dá EHLO e desiste; o Stalwart só anuncia AUTH após TLS → "SMTP Error (500): Authentication failed". Após recriar o container, fazer logout/login (sessão quebra com "Empty password").
- **Scripts de smoke**: `smoke_test.sh` (Caddy redireciona com 308; `smtp-proxy` é alpine/socat sem `openssl`, então a 465 é testada a partir do roundcube; não depende mais do emissor `rcgen`). `smoke_test_external.ps1`: salvar sem BOM UTF-8 e não usar `$Host` (reservado do PowerShell 5.1).

## 3. Relay de saída: Brevo (desde 2026-09-25)
- **Problema**: o Gmail reescrevia o remetente para a conta do relay porque `@ronaldohomeserver.com` não era alias verificado ali (provado: `test@` → Mailinator chegava como `ronaldohomeserver@gmail.com`). O Gmail não aceita curinga (`*@dominio`); alias por caixa exige verificação manual para cada caixa nova.
- **Solução**: relay SMTP do Brevo (plano grátis permanente, 300 e-mails/dia segundo a pesquisa do dia) com o domínio `ronaldohomeserver.com` autenticado: qualquer `@ronaldohomeserver.com` vale como remetente, sem passo por caixa nova. Marca do Brevo nos e-mails do plano grátis e adequação dos termos a caixas de pessoas: não verificados.
- **DNS criados** na Cloudflare (nada alterado): TXT `@` `brevo-code:...`, CNAME `brevo1._domainkey` e `brevo2._domainkey` → `b1/b2.ronaldohomeserver-com.dkim.brevo.com` (sem proxy). NÃO publicado o DMARC `p=none` sugerido (mantido `p=reject`; o Brevo deu check verde mesmo assim). SPF mantido. Subdomínio de marca: não usado (opcional).
- **Brevo**: conta criada pelo usuário com `segadreammilestone@gmail.com`; servidor `smtp-relay.brevo.com:587`; chave SMTP `ronaldohomeserver` (variante Padrão, sem expiração fixa, mas expira após 90 dias sem uso); bloqueio por IP NÃO ativado. Chaves em `.agent-secrets.local`: `BREVO_SMTP_HOST`, `BREVO_SMTP_PORT`, `BREVO_SMTP_USER`, `BREVO_SMTP_PASSWORD`.
- **Stalwart**: a rota `gmail-relay` (`x:MtaRoute`, id `jgh7iabrksqa`) teve `address`, `port`, `authUsername` e `authSecret` (`{"@type":"Value","secret":"..."}`) atualizados; o nome `gmail-relay` ficou porque a `MtaOutboundStrategy` (singleton, `x:MtaOutboundStrategy/set`) aponta para ele (`route = {match:{0:{if:"is_local_domain(rcpt_domain)",then:"'local'"}}, else:"'gmail-relay'"}`; o padrão `else = 'mx'` tenta a 25 e a mensagem externa fica presa na fila). Enviar JSON por arquivo (`-d @arquivo`), nunca com aspas escapadas na linha de comando. Ordem seguida: `backup_mail.sh` (abre), `x:MtaRoute/set`, `docker restart`, teste.
- **Rollback**: `x:MtaRoute/set` de volta para `smtp.gmail.com:587`, `ronaldohomeserver@gmail.com` e `GMAIL_RELAY_NEW_PASSWORD` (plano B, senha de app de 16 letras sem espaços), mais restart. Credencial da conta pessoal removida do `.agent-secrets.local` em 2026-09-25.
- **Histórico Gmail**: 24/09 o relay usava a conta pessoal (senha normal dá `534 Application-specific password required`; precisa de senha de app) e foi trocado para `ronaldohomeserver@gmail.com`, com teste de login sem enviar (`openssl s_client -starttls smtp` + `AUTH PLAIN` → `235 2.7.0 Accepted`).
- **Prova (2026-09-25)**: `test@` → Mailinator com `delivery.delivered`, `hostname = smtp-relay.brevo.com`, `code = 250`; remetente visto no Mailinator: `test@ronaldohomeserver.com`. Revogar as senhas de app do Gmail é opcional (decisão do usuário).

## 4. Validação final e caixas
- `scripts/final_validation.sh` (roda no Git Bash do operador; usa `.agent-secrets.local` e SSH). Ordem: reboot → containers/systemd/timers/OOM → smoke interno + saúde (RAM, PSI, swap, disco) → TLS 465/587/993 → e-mail `test@`→`test@` (587 + IMAPS) → cadastro real `test+zz-teste-<ts>@ronaldohomeserver.com` + boas-vindas + 0 `mailer error` → relay via Brevo nos logs → backups (db+mail) com integridade → limpeza (UID exato na `test@` e do aviso de teste em `aproval@`, e-mail exato no banco) → smoke externo → limpeza do log `/admin` (`user_agent` `zz-teste-*`, que o smoke externo usa). Exit code = nº de falhas. Último resultado (2026-09-25): 🟢 TUDO OK; smoke interno 27/27, externo 33/34 (só a :25 do ISP).
- Aviso de novo cadastro: `REGISTRATION_NOTICE_EMAIL` em `src/mailers/auth.rs` = `aproval@ronaldohomeserver.com` (era `ronaldo@`; commit `cf6dfb8`). Caixa `test@` criada por ordem do usuário para uso exclusivo do script; login IMAPS, SMTP 587 e ida e volta validados.

## 5. Deploys
Imagem em uso `641ea7981b62`; `prev` = `b3275df06020` (rollback). Todo deploy: `cargo test` verde, validação final 🟢 e, com migration, backup do banco antes.
- **2026-09-24** `cf6dfb8`: aviso de cadastro → `aproval@`. Não verificado: envio real do aviso (exigiria cadastro real). O erro `Token not found in any of the configured JWT locations` no log é o spider (401 esperado).
- **2026-09-25** `94575a1`: páginas legais com direitos do titular em linguagem simples (cópia dos dados e exclusão da conta por e-mail; não há botão na tela), Brevo no lugar de "via Gmail", link "← Voltar ao sistema" (`/`). (Os botões vieram no deploy `53a259e`.)
- **2026-09-25** `42f1194`: login do painel em `GET/POST /coffee` (antes 404); `/coffee/login` e sessão inválida redirecionam (303) para `/coffee`. Testes em `tests/requests/admin_login.rs`.
- **2026-09-25** `c2a549f`: log do honeypot `/admin`; migration `m20260925_125123_admin_access_attempts` aplicada sozinha no boot. `cargo loco generate model` no Windows falha no passo do banco e `cargo loco db entities` reescreve TODAS as entities (perdeu `#[serde(default)]` do `users`): rodar `db migrate` à mão, não rodar `db entities`, conferir `git status`. `cargo fmt` reformata `costs.rs` e `users.rs` sem relação: não commitar.
- **2026-09-25** `53a259e`: botão "Excluir minha conta" na área logada (`/conta`, link "Minha conta" na navbar): `DELETE /api/auth/account` exige senha atual + `EXCLUIR` no corpo, roda em transação, bloqueia a conta mestre (403), conta senha errada como falha de login (bloqueio de 5); `GET /api/auth/account-summary` mostra o que será apagado. Textos legais corrigidos (backup guarda 14 dias). A validação final apaga o usuário de teste por essa rota. Não tratado: restaurar backup ressuscita conta apagada, planos pagos, usuário pendente/rejeitado (não entra; usa o e-mail).
- **2026-09-25** `1f04316`: IP real do visitante (seção 1). Firewall da 443 não foi fechado para a Cloudflare: o Caddy dá a mesma garantia e fechar arriscaria a renovação do certificado.

## 6. Incidentes e lições (histórico)
- **Stalwart quebrou após restarts (2026-09-24)**: painel `mailadmin` (auto-ban do Caddy, seção 2) e SMTP/IMAP com TLS reset (causa não isolada). O que "resolveu": apagar `mail_db|mail_config|mail_data` (backup antes) e refazer contas e relay, perdendo os e-mails; provavelmente desnecessário. Lição: não reiniciar o Stalwart sem necessidade; ação destrutiva exige confirmação no momento.
- `openssl s_client` sem `echo |` deu falso negativo ("NAT do Docker quebrado" inexistente). `mv` em arquivo bind-mounted: o container vê o antigo. Compose sem `name:`: um `down` do SaaS derrubou o mail. `build: .` em compose novo: rebuild de 45-55 min.
- **Erros de conduta do agente** (regras derivadas no AGENTS.md): alterar compose/deploy sem testar a hipótese (Roundcube `tls://`); Co-Authored-By por reflexo (`git commit --amend` antes do push); 307 MB baixados sem autorização; script destrutivo que ignorou `Permission denied` do `mkdir` e seguiu apagando; `STORE 1:* +FLAGS \Deleted` + `EXPUNGE` apagou a caixa inteira do `ronaldo@` em teste; `du --exclude` chamado de "exclusão do Docker"; regra ordenada ampliada pelo agente; memória listada pelo tipo (README) e não pelo uso; frase sem referente após remover trecho.
- **Segredo**: escrito no RUNBOOK e enviado ao GitHub (repo privado), foi removido de todo o histórico (bundle de backup, `git filter-branch --index-filter`, `push --force-with-lease` `48bdd20` → `a2228c5`). Listar o `.agent-secrets.local` com `sed` imprimiu uma senha que estava em comentário (só na conversa).
- **2026-09-25, ordens do usuário após erros**: nenhuma pendência fabricada; nunca abrir o navegador na IDE nem tirar print; respostas curtas; pedido ao usuário com link/endereço completo; nomes descritivos (o termo "portão de conclusão" era invenção, agora "validação final"); apagar o lixo dos próprios testes (achados: e-mails em `aproval@`, linhas do log `/admin`, imagens Docker antigas, arquivos temporários; o script agora limpa `aproval@` e o log).
- **Regras inventadas pelo agente**: auditoria das 65 regras (514 mensagens do usuário + git): partes acrescentadas em 12 regras ordenadas foram cortadas e 13 lições técnicas foram para a seção 10; a frase de fechamento "feito/verificado/data futura" (commit `86b49aa`) foi removida.
- **Prolixidade**: um gatilho `Stop` que barrava resposta longa foi descartado (a resposta barrada já foi gerada; reescrever dobra os tokens). Solução: gatilho local `UserPromptSubmit` (`.claude/hooks/lembrete_curto.py`) que junta ao contexto o lembrete "até 3 frases (500 caracteres)", mais o limite no `SafraCafe.md`. Mesmo com o lembrete visível, o agente respondeu com 3 parágrafos e um comentário não pedido (2026-09-25) e não gravou o erro na hora.
- Ao enxugar este arquivo, um patch falhou e o commit seguinte rodou mesmo assim (`96c7058`): encadear com `&&`. Depois, editar sem enxugar deixou o arquivo crescer: enxugar toda vez que editar.
- Backup completo de produção (308 MB, com senhas e chaves) ficou no PC do usuário de 24/09 a 25/09 sem ordem de permanência; o usuário mandou remover e os 53 arquivos foram apagados um a um. O agente ainda tratou o lixo dele como decisão do usuário ("apago a pasta ou ajusto o texto?") em vez de assumir o erro e limpar. Lixo do agente: o agente apaga e diz que errou, sem perguntar. A retenção de 14 dias da Política vale agora: a VM apaga backups com mais de 14 dias (`find -mtime +14 -delete` em `backup_db.sh` e `backup_mail.sh`).
- Regra "Sync Visual" removida por obsoleta (o app não roda no PC).

## 7. Segurança: notas
- **Magic-link removido** (era mock do gerador do Loco, nunca lançado; cadastro real usa fila de aprovação manual): rota, controller, mailer, model e testes removidos em `b971c6b`. Pedir de volta = decisão de produto nova.
- **`cargo audit` RUSTSEC-2023-0071** (crate `rsa 0.9.10`, Marvin Attack, severidade média, sem fix upstream): transitiva de `jsonwebtoken` (via `loco-rs`). NÃO explorável aqui: o app usa só `JWT_SECRET` simétrico (HS256), nunca RSA. Rodar `cargo audit` de tempos em tempos; reavaliar se a árvore mudar (JWT com RSA) ou sair fix.

## 8. Funcionalidades
- **Custos globais vs por talhão**: `costs` aceita despesa da propriedade inteira (`plot_id` nullable, `Option<i64>`); em SQLite, mudar NOT NULL exige recriar a tabela por migration com `INSERT INTO ... SELECT`.
- **Menu superior responsivo**: dropdowns `Manejo & Safras`, `Finanças & Vendas`, `Inteligência & Fiscal`; off-canvas no mobile.
- **Cotações em `/sales`**: cards verticais (`flex-col`) para não sobrepor valor da saca e metadados.
- **Cotação em tempo real**: fonte primária no mercado físico (Guaxupé/Cooxupé via Notícias Agrícolas); fallback no futuro (ICE NY `KC=F` via Yahoo Finance + USD/BRL via AwesomeAPI/Banco Central). Worker `FetchQuotes` + `POST /api/price-quotes/refresh`.
- **Praça regional**: Cachoeiro de Itapemirim e Sul/Caparaó (ES); dois pólos lado a lado no dashboard: **Conilon Tipo 7/8** (CCCV/Cooabriel) e **Arábica Tipo 6** (Caparaó).
- **Curva de cotações**: `GET /api/price-quotes/history?days={7|30|90|365}` com mín/máx/média/variação e Break-Even sobreposto; curva imediata, relatório sob demanda.
- **Custos e Break-Even**: 6 etapas (Preparo do Solo, Plantio, Tratos Culturais, Colheita, Pós-Colheita, Estocagem/Comercialização), safras plurianuais (`crop_year`), tipos de custo padronizados; Break-Even = `total_cost / total_bags`.
- **Calagem padrão ES (Incaper)**: `POST /api/agronomy/calagem`, $NC = \frac{(V_2 - V_1) \times T}{PRNT}$ (meta $V_2=60\%$); `POST /api/agronomy/adubacao` calcula N/P₂O₅/K₂O em 4 parcelas (outubro-março).
- **Previsão (Open-Meteo)**: `GET /api/weather/forecast` usa as coordenadas da fazenda (fallback Cachoeiro). Janela de pulverização: `🌧️ Não Aplicar` (chuva >2 mm ou prob >50%), `💨 Vento Forte` (rajada >18 km/h), `🌅 Aplicar Cedo` (vento 11-18 km/h sem chuva), `🌱 Janela Ideal` (vento ≤10 km/h, seco). No ES a rajada bate 12-18 km/h à tarde e a manhã é calma (3-10 km/h): não gerar alerta genérico o dia todo.
- **Sessão (RTR)**: logout incrementa `token_version` (anula JWTs legados); cada `POST /api/auth/refresh` consome o token anterior; reuso suspeito invalida a família inteira.
- **Fila de aprovação (beta fechado)**: cadastro nasce pendente (`s_7a3d1e5`); login antes da liberação = `400`, sem JWT. IDs opacos: roles `r_9f83a1b` Master/Admin, `r_4c7e2d9` Produtor; status `s_7a3d1e5` Pendente, `s_2b91c7a` Aprovado, `s_8d4f0c3` Rejeitado.
- **Aviso de novo cadastro**: além das boas-vindas, `register()` envia e-mail a `AuthMailer::REGISTRATION_NOTICE_EMAIL` (`aproval@ronaldohomeserver.com`); os testes de contagem em `tests/requests/auth.rs` esperam 2 e-mails por registro.
- **Log do honeypot `/admin`** (tabela `admin_access_attempts`, model `src/models/admin_access_attempts.rs`): cada acesso a `/admin` e `/admin/*` (qualquer método) grava IP, fonte do IP, `X-Forwarded-For` bruto, método, caminho, query, User-Agent, Referer, idioma, país (`CF-IPCountry`), `CF-Ray` e host, com campos aparados (por caracteres) e teto de 5.000 linhas (`MAX_ROWS`; apaga as mais antigas a cada gravação). O painel `/coffee/dashboard` mostra totais, os 15 IPs que mais tentaram (com primeira/última vez e selo 🤖 para User-Agent vazio ou de ferramenta de varredura) e as últimas 100 tentativas, em horário de Brasília (UTC-3), com escape do conteúdo (testado com `<script>` no User-Agent). O IP gravado é o último valor do `X-Forwarded-For` (gravado pelo Caddy, seção 1), depois `X-Real-IP`; o `X-Forwarded-For` bruto vai na coluna `forwarded_for`.
- **Excluir conta**: página `/conta` (baixar meus dados = `GET /api/auth/export-data`; zona de perigo com avisos de irreversível, perda de acesso, resumo do que será apagado, links públicos de rastreio, backup de 14 dias, e-mails não recolhidos, LGPD art. 18). Botão só habilita com caixa marcada + senha + `EXCLUIR`; sucesso limpa o navegador e vai a `/login?conta_excluida=1`.
- **`/admin` e `/coffee`**: `/admin` e `/admin/*` redirecionam com 307 ao Rick Roll; o painel fica só em `/coffee` (login em `/coffee`, 2FA TOTP, idle 30 min, absoluta 2 h).

## 9. Referência do Loco
```
src/app.rs            # impl Hooks for App: registra rotas/workers/tasks (hub)
src/controllers/      # handlers HTTP em Routes
src/models/_entities/ # entidades Sea-ORM GERADAS: não editar
src/models/*.rs       # lógica dos models
src/workers/  src/tasks/  src/mailers/  migration/  config/*.yaml (LOCO_ENV)  tests/
```
Comandos: `cargo loco start|doctor|routes`, `cargo loco db migrate`, `cargo loco task <name>`. Docs: https://loco.rs/AGENTS.md, https://loco.rs/llms-full.txt, https://loco.rs/docs.

## 10. Lições técnicas do agente (sem ordem do usuário)
Regras que o agente escreveu, movidas do AGENTS.md em 2026-09-25. Valem como conhecimento de infra (ler este arquivo antes de qualquer ação de infra é obrigatório).
- **Arquivo montado individualmente no container: atualizar com `cp`, nunca com `mv`**: `mv` troca o inode e o container segue vendo o conteúdo antigo. Usar `sudo cp`; se já usou `mv`, `docker compose … up -d --force-recreate <servico>`.
- **`name:` obrigatório no topo de cada compose file quando há mais de um stack no mesmo diretório**: sem ele o Compose usa o nome do diretório em todos, e um `down` derruba containers do outro stack.
- **Nunca usar `build: .` num compose novo ou renomeado na VM de produção**: recompila do zero (45 a 55 min) e ignora a imagem existente. Usar `image: <nome-existente>:latest` (`docker images`); recompilar só se o código mudou, e no PC: `docker save | gzip | ssh | docker load` e recriar só o container do app.
- **Backup pontual de cada volume ANTES de parar ou remover containers que montam volumes com dados reais**: antes de começar, mesmo se parecer seguro: `docker run --rm -v <volume>:/data -v <dir-host>:/backup alpine tar czf /backup/<nome>.tar.gz -C /data .`
- **Nunca apagar nem regenerar as chaves SSH locais `google_compute_engine*`**: apagar a privada quebra o acesso de todos que dependem dela; "Server refused our key" nunca se diagnostica começando por aí.
- **Não remover `'unsafe-inline'` nem `'unsafe-eval'` do CSP enquanto o frontend depender do `cdn.tailwindcss.com`**: quebra 100% da folha de estilos. CSP estrito exige antes compilar CSS estático offline (Tailwind CLI), validado visualmente.
- **Nunca reabrir a porta 4110 (console admin legado do Stalwart) no firewall**: nenhum listener a atende, só superfície de ataque. Se precisar, confirmar antes com `ss -tlnp` na VM.
- **Antes de publicar (`ports:`) uma porta nova de um serviço de terceiros, confirmar que algo escuta nela**: `ss -tlnp` ou `docker exec … netstat`. Porta publicada sem listener é superfície de ataque.
- **SCRIPT DESTRUTIVO ABORTA NA PRIMEIRA PRÉ-CONDIÇÃO FALHA E PROVA O BACKUP ANTES DE APAGAR**: Todo script que apaga usa `set -e` (ou checa `$?` de cada pré-condição) e, ANTES de cada remoção, verifica que a cópia existe, tem tamanho > 0 e abre (`tar -tzf`); se falhar, NÃO apaga e para. Nunca depender de efeito colateral de outra ferramenta para o backup existir.
- **AO REMOVER UM TRECHO DE UMA LINHA, RELER A LINHA RESULTANTE**: Conferir que não sobrou frase sem referente ("essas", "isso", "o acima") nem sentido quebrado antes de dar como aplicado.
- **Protocolo Mandatório de Smoke Test (Infra)**: Ao rodar o smoke à parte (o `final_validation.sh` já o inclui): 1. `sudo bash /home/ronal/SafraCafe/scripts/smoke_test.sh` (interno na VM: containers, portas, conectividade, IMAP/SMTP, volumes; já inclui snapshot de RAM/CPU antes e depois via `vm_resources.sh`). 2. `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/smoke_test_external.ps1` (local: HTTPS, TLS, portas de e-mail, spider de links). Só com ambos em 0 falhas a infra é declarada saudável (única tolerada: porta 25 vista da máquina do operador, bloqueada pela operadora local).
- **Medição de Pressão de RAM Obrigatória na e2-small**: A VM tem 2 GB e 7 containers. Se `psi_mem_full_avg10 ≥ 1%` ou `swap_used_mb > 200`, investigar antes de continuar (risco de OOM killer e latência degradada).
- **PROIBIDO Testar TLS/rede via SSH sem validar o método primeiro**: `openssl s_client` sem `echo |` no stdin dá falso negativo em SSH não-interativo. Forma correta: `echo | openssl s_client -connect host:porta -servername <sni>`.
