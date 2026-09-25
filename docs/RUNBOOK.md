# Runbook de Infraestrutura — SafraCafé

Este arquivo concentra a operação de VM, Docker, Cloudflare, Stalwart e deploy, e todo o histórico do projeto:
incidentes, aprendizados, status, evolução e descrições. As **regras** (de comportamento e de codificação) ficam em
[`AGENTS.md`](../AGENTS.md).

## Lições Operacionais (Knowledge Base)

- **Aprendizado — `openssl s_client` sem entrada dá falso negativo**: Rodar `openssl s_client -connect host:porta -quiet` (ou com `timeout`) SEM alimentar stdin via `echo |` faz o comando ficar esperando entrada interativa; sobre uma sessao SSH nao-interativa, isso se comporta como falha de handshake (`SSL_ERROR_SYSCALL` / `unexpected eof`), mesmo quando o servidor esta 100% saudavel. Um diagnostico inteiro de "NAT do Docker quebrado" foi feito em cima desse falso negativo antes de perceber o erro de metodologia. A regra e a forma correta de testar estão no AGENTS.md.
- **SMTP de Produção Roteado via Stalwart Local (não Gmail Direto)**: O `safracafe` (stack `docker-compose.saas.yml`, rede `saasnet`) envia e-mail transacional falando SMTP em texto puro com o sidecar `smtp-proxy` (`smtp-proxy:1465`, rede interna), que abre o TLS até o Stalwart (`stalwart:465`). Autenticação com `SMTP_USER` (`admin@ronaldohomeserver.com`) e `SMTP_PASSWORD` via env, sem default de senha. O Stalwart roteia a entrega final pelo relay SMTP do Brevo (`smtp-relay.brevo.com:587`, desde 2026-09-25; antes era o Gmail), porque o GCP bloqueia SMTP de saída direto na porta 25. O SPF publicado é `v=spf1 mx -all`. NUNCA configurar o app pra falar direto com `smtp.gmail.com` — o Stalwart já resolve isso.
- **SEM WORKAROUND REAL (2026-09-24) — Painel `mailadmin` e SMTP/IMAP quebraram após restart do Stalwart; única saída encontrada foi apagar todos os dados (destrutivo, não é fix)**: Isso NÃO é uma solução — é recuperação de desastre. Se acontecer de novo, a única forma conhecida de voltar a funcionar é apagar `mail_db`/`mail_config`/`mail_data` e recriar contas/relay do zero, perdendo todo e-mail armazenado. A causa raiz nunca foi identificada (ver detalhes abaixo). Isso é uma fragilidade séria do Stalwart nesta instalação: qualquer restart do container é, na prática, um risco de precisar resetar tudo. Depois de uma sequência de `stop`/`restart`/`force-recreate`/reboot completo da VM no mesmo dia (todos tentando debugar o painel), tanto o login do `mailadmin` (handshake TLS ok, HTTP resetava com `Connection reset by peer`/`unexpected eof`) quanto o SMTP (465/587) e IMAP (993) reais pararam de funcionar — inclusive pro próprio app SaaS enviar e-mail. Dois bugs distintos, achados e corrigidos separadamente:
  1. **Login do painel**: `STALWART_HOSTNAME` (env var) **não** controla o issuer OAuth/OIDC do painel — só o hostname de sistema/cluster (confirmado na doc oficial: https://stalw.art/docs/configuration/environment-variables/). O issuer vem de `defaultHostname`/`STALWART_PUBLIC_URL`. Como `mail.ronaldohomeserver.com` é DNS-only na Cloudflare (precisa ser, pro MX funcionar — Cloudflare não faz proxy de porta 25), o navegador tentava completar o login OAuth direto nesse hostname, batendo na porta 443 da VM que pertence ao Caddy do SaaS (sem site block pra esse domínio) → falha. **Fix**: `STALWART_PUBLIC_URL=https://mailadmin.ronaldohomeserver.com` (domínio que É proxied e funciona) no `docker-compose.mail.yml`, sem tocar em `STALWART_HOSTNAME`.
  2. **SMTP/IMAP (TLS reset em qualquer cliente real — curl, socat, Roundcube — mas `openssl s_client` sempre completava)**: causa raiz nunca isolada com certeza (não era config de listener — conferido no painel, nada desabilitado; não era NAT/rede Docker — conferido, tabela limpa; não era cooldown/throttle — testado). **O que resolveu**: apagar os volumes `mail_db`/`mail_config`/`mail_data` (backup de segurança antes) e deixar o Stalwart rodar o setup do zero. Depois do reset, TLS voltou a funcionar normalmente em todos os listeners com qualquer cliente. Hipótese mais provável em retrospecto: alguma corrupção pontual de estado interno do RocksDB (não do "arquivo" em si, mas de config in-memory/serializada) causada por um dos ciclos de restart/stop do dia, não um bug determinístico do Stalwart em si.
  - **Consequência**: todas as contas de e-mail, a conta admin, e a rota de relay SMTP pro Gmail (`MtaRoute`) precisaram ser recriadas do zero pós-reset. Credenciais atuais em `.agent-secrets.local`.
  - **Lição prática**: NÃO reiniciar o container `stalwart` (`docker restart`/`stop+start`/`force-recreate`) sem necessidade real — cada restart é um risco de disparar esse estado quebrado. `backup_mail.sh` foi desenhado deliberadamente pra nunca parar o container por causa disso.
  - **Esta entrada descreve uma ação destrutiva e irreversível (perda real de e-mails armazenados).** A regra que proíbe repeti-la sem confirmação explícita do usuário naquele momento está no AGENTS.md ("Documentação de Ação Destrutiva NUNCA é Pré-Autorização pra Repeti-la").
- **Arquitetura Sovereign com Dois Stacks Docker Isolados (SaaS x Mail+Web)**: Por exigencia explicita do operador, o SaaS (`safracafe`) e o servidor de e-mail/web (`roundcube`+`stalwart`) rodam em **dois docker-compose files totalmente distintos e isolados por rede**, nunca misturados:
  - `docker-compose.saas.yml` (projeto `safracafe-saas`): `safracafe` + `caddy` proprio, rede `saasnet`, portas 80/443 do host.
  - `docker-compose.mail.yml` (projeto `safracafe-mail`): `roundcube` + `stalwart` + `caddy-mail` proprio, rede `mailnet`, HTTPS na porta **9443** do host (nao 443, que ja pertence ao SaaS).
  - Roteamento por dominio (`webmail`/`mailadmin`/`mail` -> porta 9443) e feito por uma **Origin Rule no Cloudflare** (Rules > Origin Rules, `action: route`, `origin.port`), nao por Caddy/SNI-router local. Testado e funcional no plano Free do Cloudflare.
  - Porta 9443 exige regra de firewall GCP dedicada (`allow-mail-caddy-9443`), restrita aos ranges oficiais de IP do Cloudflare (https://www.cloudflare.com/ips-v4), nunca `0.0.0.0/0` — só o Cloudflare deve alcançar essa porta.
  - **PORTA NÃO-OFICIAL EM ORIGIN RULE PODE SER IGNORADA PARA UM HOST NOVO**: As portas HTTPS oficialmente suportadas pela Cloudflare pra tráfego proxied são `443, 2053, 2083, 2087, 2096, 8443` (doc oficial) — `9443` NÃO está nessa lista. Empiricamente, a Origin Rule com `origin.port: 9443` continuou funcionando para os 3 hosts já existentes (`webmail`/`mailadmin`/`mail`), mas ao adicionar um 4º host (`ronaldohomeserver.com`, domínio raiz) na MESMA regra, a Cloudflare simplesmente não aplicava o rewrite pra esse host — confirmado via `tcpdump` na VM mostrando o SYN chegando na porta 443 (do SaaS) em vez de 9443, resultando em erro `525 SSL Handshake Failed` (a porta 443 é do Caddy do SaaS, sem certificado/site-block pro domínio raiz). Nunca gaste tempo tentando o óbvio (modo SSL, certificado, cache, regras de firewall) sem antes confirmar com `tcpdump -i any -n port <porta>` na VM se o pacote está de fato chegando — isso identifica em segundos se o problema é do lado da Cloudflare (não aplicar a regra) ou do lado da origem (Caddy/app). **Fix**: usar uma Origin Rule SEPARADA com `origin.port: 8443` (porta oficialmente suportada) só pro host novo, com sua própria regra de firewall GCP (`allow-mail-caddy-8443`, mesmos ranges Cloudflare) e mapeamento de porta adicional no `docker-compose.mail.yml` (`8443:443`, junto do `9443:443` já existente) — sem tocar na regra/porta que já funcionava pros outros 3 hosts.
  - `Caddyfile.mail` usa `tls internal` (certificado autoassinado do proprio Caddy) em vez de Let's Encrypt, pois o Cloudflare em modo "Full" SSL nao valida o certificado de origem — evita conflito de porta 80 para ACME com o Caddy do SaaS.
  - Arquivos antigos (`docker-compose.prod.yml`, `Caddyfile`) e backups pontuais (`.bak`, `.bak2`, `.bak3`) foram removidos do servidor e do repositório apos a migracao ser validada em producao; `git log` preserva o historico caso seja necessario consultar o estado anterior.
  - **Teste de persistencia validado**: reboot completo da VM (`gcloud compute instances reset`) confirmou que os 5 containers dos dois stacks sobem sozinhos via `restart: always`, sem intervencao manual, com dados intactos e login IMAP/webmail/mailadmin funcionando normalmente pos-boot.
- **Vitrine Estática em `ronaldohomeserver.com/produtos/*`**: Domínio raiz serve um site estático puro (HTML/CSS/JS, sem app/backend), via novo container `web` (caddy:2-alpine, `docker-compose.mail.yml`) montando `./web-static:/usr/share/caddy:ro`. Roteado pelo `caddy-mail` (`reverse_proxy web:80`) — arquitetura de infra idêntica à do mail-stack (bind mount editável sem rebuild), isolada do SaaS. Conteúdo em `web-static/` no repo; publicar novo produto = criar `web-static/produtos/<nome>/index.html` e copiar pro servidor, sem tocar em compose/Caddyfile.
- **Aprendizado (regra no AGENTS.md): `mv` pra atualizar arquivo bind-mounted (single-file) NÃO propaga pro container sem recreate**: Docker bind mount de um ARQUIVO único (`- ./Caddyfile.mail:/etc/caddy/Caddyfile:ro`) prende o mount ao inode do arquivo no momento em que o container é criado, não ao caminho. Rodar `sudo mv /tmp/novo.conf /home/ronal/SafraCafe/Caddyfile.mail` no host troca o inode daquele caminho (mesmo em mesmo filesystem via `rename()`) — o container continua enxergando o conteúdo ANTIGO indefinidamente, mesmo depois de `caddy reload` (reload lê o arquivo que o container VÊ, que é o antigo). Sintoma: `docker exec ... cat Caddyfile` mostra conteúdo desatualizado, `stat` mostra `mtime` antigo, e a mudança "não aplica" apesar do reload rodar sem erro.
- **Aprendizado (regra no AGENTS.md): `name:` de Projeto Obrigatorio em Compose Files Multiplos no Mesmo Diretorio**: Quando dois `docker-compose.*.yml` coexistem no mesmo diretorio SEM um campo `name:` explicito no topo do arquivo, o Docker Compose usa o nome do diretorio como project name para AMBOS, gerando containers com o MESMO nome em ambos. Isso e catastrofico: rodar `docker compose -f arquivo-A.yml down` remove containers que na verdade pertencem ao stack B, por colisao de nome — foi o que aconteceu ao migrar o SaaS pro compose novo, derrubando acidentalmente o Roundcube/Stalwart do stack de mail que estava rodando havia minutos.
- **Aprendizado (regra no AGENTS.md): `build: .` num `docker-compose.yml` novo/renomeado na VM de producao**: Um compose novo com `build: .` (mesmo com o mesmo Dockerfile de sempre) faz o Docker rebuildar a imagem do ZERO com um nome de imagem diferente (baseado no novo project name), ignorando a imagem ja compilada existente — disparando o build Rust release completo (45-55min na VM `e2-small`).
- **Aprendizado (regra no AGENTS.md): backup preventivo antes de operação destrutiva em volumes de produção**: Antes de parar/remover containers que montam volumes com dados reais (contas de e-mail, mensagens, configs), sempre rodar um backup pontual para CADA volume envolvido, mesmo que a operacao pareça segura.
- **Configuracao do Stalwart Nao Eh Versionavel em Arquivo (JMAP + RocksDB)**: Diferente do Roundcube (que le arquivos `.php` de um volume), o Stalwart nao expoe suas configuracoes via variavel de ambiente (fora das iniciais de bootstrap: `STALWART_HOSTNAME`, `STALWART_LOG_LEVEL`) nem via arquivo flat editavel. Toda configuracao pos-setup (feita pela WebUI em Settings) fica armazenada internamente no RocksDB (volume `mail_db`) e e lida/escrita exclusivamente via chamadas JMAP em lote (`POST /jmap/`), nao uma API REST simples. Mudancas feitas pela WebUI (ex: Settings > Network > HTTP > Security > "Permissive CORS policy") sao aplicadas ao configurar + Actions > Reload > "Server settings" (recarrega sem reiniciar o container) e persistem no volume `mail_db` entre restarts/recriacoes do container, mas NAO sobrevivem a uma seed do zero do volume.
- **CORS entre `mailadmin` e `mail` (Issuer OAuth Fixo)**: A WebUI do Stalwart usa OAuth/OIDC internamente com o `iss` (issuer) fixado no `STALWART_HOSTNAME` (`mail.ronaldohomeserver.com`). Acessar a WebUI por um dominio alias diferente (`mailadmin.ronaldohomeserver.com`) faz o fluxo de login completar o formulario mas falhar no passo de troca de codigo por token com erro `Failed to fetch` / bloqueio de CORS no console. Corrigido ativando "Permissive CORS policy" em Settings > Network > HTTP > Security, seguido de Actions > Reload > Server settings. Sem esse reload a mudanca fica salva mas nao tem efeito.
- **Pós-reset do Stalwart (2026-09-24) — estado real validado por smoke test, pendências resolvidas em 2026-09-24**: (a) O setup do zero só criou listeners 25/465/993/995/4190/443/8080 — faltava `submission` (587 STARTTLS), que o **Roundcube usa** (`ROUNDCUBEMAIL_SMTP_PORT=587`): era a causa do "webmail não envia". Recriado via JMAP `x:NetworkListener/set` (mesmo formato do listener `smtp`, `tlsImplicit:false`, bind `[::]:587`) + restart (listener só sobe no boot). Sempre conferir a lista de listeners (Settings > Network > Listeners) após qualquer reset. (b) **RESOLVIDO — certificado**: o Let's Encrypt real foi configurado por ACME DNS-01 via Cloudflare (ver a seção "Certificado TLS real do Stalwart") e é servido em 465, 587 e 993. (c) **CONFIRMADA — porta 25 externa**: o servidor recebe conexões públicas na 25 (IPs `66.132.172.42` e `23.92.16.189` no log); o timeout no `smoke_test_external.ps1` é o bloqueio de saída da operadora local. (d) `smoke_test.sh`: corrigidos falsos alarmes (Caddy redireciona com 308, não 301/307; `smtp-proxy` é alpine/socat sem `openssl` — 465 agora é testado a partir do roundcube; o teste definitivo de 465 é o envio real do app). `smoke_test_external.ps1`: corrigido BOM UTF-8 (PowerShell 5.1 quebrava o parse) e parâmetro `$Host` (variável reservada do PowerShell).
- **Relay Gmail (2026-09-24) — rota de saída e diagnóstico**: (1) Criar o `MtaRoute` `gmail-relay` NÃO basta: a `MtaOutboundStrategy` (singleton) vem com `route.else = 'mx'` (entrega direta na 25, bloqueada no GCP → mensagem externa fica presa na fila). Fix aplicado via JMAP `x:MtaOutboundStrategy/set` (id `singleton`) com `route = {match:{0:{if:"is_local_domain(rcpt_domain)",then:"'local'"}}, else:"'gmail-relay'"}`; **só vale após restart do Stalwart**. Enviar o JSON por arquivo (`-d @arquivo`), nunca com aspas simples escapadas na linha de comando. (2) Com a rota certa, o log mostra `delivery.connect smtp.gmail.com:587` → STARTTLS ok → `delivery.auth-failed 534 Application-specific password required`: **a senha `[SENHA-REMOVIDA]` NÃO serve como credencial SMTP do Gmail**; precisa de Senha de app (16 letras) da conta `segadreammilestone@gmail.com` (Conta Google > Segurança > Verificação em 2 etapas > Senhas de app). **RESOLVIDO no mesmo dia**: com a Senha de app (16 letras, sem espaços, em `.agent-secrets.local`) atualizada no `MtaRoute` + restart do Stalwart, o log mostra `delivery.delivered ... smtp.gmail.com code = 250`. Validado após reboot completo da VM: cadastro pelo app com destinatário `@gmail.com` entregue, 0 `mailer error`; smoke interno 27/27, externo 33/34 (só a porta 25 vista da máquina do operador, ainda sem confirmação de outro ponto de rede). Para diagnosticar entrega no futuro: `grep -a delivery.delivered\|auth-failed /var/lib/stalwart/logs/stalwart.<data>`. (Texto histórico do bloqueio, mantido como referência:) **Sem a senha de app, e-mail para destinatário EXTERNO (inclusive boas-vindas ao produtor) não sai** — só entrega local (`@ronaldohomeserver.com`) funciona. Atualizar o secret via `x:MtaRoute/set` (update do id do `gmail-relay`, `authSecret:{"@type":"Value","secret":"..."}`) e depois `docker exec` de checagem no log `stalwart.<data>`. (Estado atual: o relay é o Brevo; ver a seção "Relay trocado do Gmail para o Brevo (2026-09-25)".)
- **Roundcube não enviava (2026-09-24) — 2 causas, ambas resolvidas e validadas pela interface real**: (1) `ROUNDCUBEMAIL_SMTP_SERVER=stalwart` sem prefixo: o Roundcube abria a 587, dava `EHLO` e desistia sem STARTTLS; como o Stalwart só anuncia `AUTH` depois do TLS, aparecia "SMTP Error (500): Authentication failed" (o log do Stalwart mostrava só `smtp.ehlo` no listener `submission`, sem `auth`). Fix: `ROUNDCUBEMAIL_SMTP_SERVER=tls://stalwart` no `docker-compose.mail.yml` (força STARTTLS). (2) Depois de recriar o container do Roundcube, a sessão aberta no navegador quebra ("Server Error: Empty password", "You must authenticate first"): **fazer logout/login novamente** — não é bug de config. Prova final: mensagem enviada pela tela do Roundcube por `ronaldo@` chegou ao Gmail (`delivery.delivered smtp.gmail.com`). **Porta 25 vista de fora**: o provedor local do operador bloqueia a saída na 25 (nem o MX do Google abre a partir da máquina dele), então o único item ❌ do `smoke_test_external.ps1` é falso alarme local; a evidência do servidor é banner `220 ... Stalwart ESMTP` + `STARTTLS` no listener 25 e firewall GCP `allow-mail-ports` com 25 aberto para `0.0.0.0/0`.
- **CAUSA RAIZ PROVÁVEL do "mailadmin quebrado" (2026-09-24) — auto-ban do Stalwart banindo o IP do Caddy**: o Stalwart tem proteção anti-scan (`Security.scanBanPaths`: `*.php*`, `*/wp-*`, `*xmlrpc*`, ...). Como todo tráfego web chega pelo Caddy (sem Proxy Protocol), qualquer bot da internet que peça `/wp-login.php` no `mailadmin` faz o Stalwart banir **o IP do Caddy** (`172.19.0.2`), com `expiresAt: null` (permanente, persistido no RocksDB → sobrevive a restart/recreate/reboot, o que explica os sintomas "502 / connection reset só no HTTP, TLS ok" documentados antes). Evidência: log `security.ip-blocked`/`security.scan-ban ... path = "/wp-login.php/"`; a mesma chamada funcionava direto em `http://<ip-stalwart>:8080` e dava 502 via Caddy. **Diagnóstico**: `x:BlockedIp/get` (pelo 8080 interno, `IP=$(docker inspect ... .IPAddress); curl -u admin... http://$IP:8080/jmap/`). **Fix aplicado e testado**: (1) `x:BlockedIp/set destroy` do ban do Caddy; (2) `x:AllowedIp/set create` `172.19.0.0/16` (rede `mailnet`); (3) `x:Security/set` `scanBanPaths: {}` (sem ban imediato por caminho). Mudança na lista de bloqueio **só vale após restart**. Prova: `/wp-login.php` via Caddy agora dá 404 sem banir e o painel segue 302. Manter o ban do scanner real (`66.132.172.42`, porta 25). Se o painel voltar a dar 502: PRIMEIRO `BlockedIp/get`, antes de mexer em container/dados (o reset destrutivo de dados do mesmo dia provavelmente nem era necessário).
- **RESOLVIDO (2026-09-24) — Backup de `mail_db`/`mail_config`/`mail_data`**: `scripts/backup_mail.sh` cobre os 3 volumes do Stalwart + os 2 do Roundcube, via `docker run --rm -v <volume>:/data:ro alpine tar czf ...`, SEM parar nenhum container (ver lição acima sobre restart do Stalwart ser arriscado). Agendado via `safracafe-backup-mail.timer` (systemd, diário 03:15), retenção 14 dias.
- **RESOLVIDO (2026-09-24) — Stalwart não tinha nenhum log real acessível**: O Stalwart nunca escreveu nada útil em stdout (`docker logs` sempre vazio) e o destino de log padrão do tracer (`/var/log/stalwart.log`) fica DENTRO do container, sem volume montado — some a cada recreate. Fix: Settings > Logging (painel `mailadmin`) → tracer "Log file" reconfigurado pra escrever em `/var/lib/stalwart/logs` (dentro do volume `mail_db`, já persistente, sem precisar editar `docker-compose.mail.yml` nem montar volume novo). **Pegadinhas**: (1) o diretório não é criado sozinho — precisa `docker exec -u root ... mkdir -p /var/lib/stalwart/logs && chown stalwart:stalwart ...` uma vez; (2) mudar o tracer pela WebUI + "Actions > Reload > Server settings" NÃO é suficiente pra esse setting específico — precisou de um `docker restart` de verdade pra pegar a config nova. Log agora mostra eventos reais (`delivery.completed`, `delivery.attempt-start`, DSN, etc.) — finalmente dá pra debugar problema de entrega sem achismo. Retenção de 14 dias via `scripts/prune_stalwart_logs.sh` + `safracafe-prune-stalwart-logs.timer` (diário 03:30), mesma política dos backups.
- **Caddy → Stalwart via Gateway Docker (nao service name direto)**: O Stalwart rejeita/falha em conexoes vindas de IPs de containers vizinhos na mesma bridge (ex: `stalwart:443` resolvendo para o IP do container), mas aceita conexoes que chegam via o gateway da rede Docker. Solucao: mapear a porta HTTPS do Stalwart no host (`"8443:443"` no compose) e configurar o Caddy com `reverse_proxy https://<gateway-da-rede>:8443 { transport http { tls_insecure_skip_verify } }`. NUNCA aponte `reverse_proxy` direto para `stalwart:<porta>` nas rotas HTTP/HTTPS internas — so funciona para SMTP/IMAP que nao tem essa restricao de origem.
- **Porta 8080 do Stalwart (`http-recovery`) Eh Temporaria, Nao Confie Nela**: O listener `http-recovery` na porta 8080 so existe durante o bootstrap inicial (antes do setup ser concluido). Uma vez que a config real e persistida no RocksDB e o container reinicia, esse listener fecha permanentemente e nunca mais reabre. Nunca configure rotas de producao apontando para essa porta.
- **Exemplo da regra "Enviar comandos não testados" (AGENTS.md):** o PowerShell do usuário tem Execution Policy restrita e bloqueia scripts `.ps1` do gcloud, exigindo sempre o caminho completo do `.cmd` (`& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" ...`).
- **Aprendizado (regra no AGENTS.md): chaves SSH locais (`google_compute_engine*`) da VM de produção**: A máquina do operador já possui uma chave SSH (`C:\Users\ronal\.ssh\google_compute_engine`) previamente autorizada e em uso ativo por outros agentes/ferramentas para acessar a VM `homeserver`. Rodar `rm -f` nesses arquivos e deixar o `gcloud compute ssh` regenerar um novo par destrói irreversivelmente a chave privada antiga e quebra o acesso de todos que dependiam dela. **Fix definitivo aplicado**: `enable-oslogin=TRUE` na VM + chave registrada via `gcloud compute os-login ssh-keys add`, permanente e gerenciado por IAM. SSH hoje usa usuário `segadreammilestone_gmail_com` com a chave `C:\Users\ronal\.ssh\google_compute_engine`.
- **Aprendizado (regra no AGENTS.md): compilação Rust release em VMs compartilhadas (e2-small / cold build)**: O primeiro build release (`cargo build --release`) com o ecossistema completo do Loco.rs, Sea-ORM e Axum em instâncias com 2 vCPUs compartilhadas (`e2-small`) consome aproximadamente 45 a 55 minutos. Um `Dockerfile` com cache de dependências (copiar `Cargo.toml`/`Cargo.lock` + build com código fake antes do código real) reduz builds subsequentes drasticamente, mas o primeiro build ainda paga o custo total.
- **Padrão Mandatório de Deploy Soberano (Build Local + Docker Stream)**: Builds de atualização preferencialmente NÃO devem ser compilados do zero dentro do servidor GCP — a imagem deve ser construída no ambiente local do desenvolvedor e transferida via `docker buildx build --platform linux/amd64 -t safracafe:latest . && docker save safracafe:latest | gzip -9 | ssh homeserver "docker load"`. Quando o ambiente local (Docker Desktop) está indisponível, o build direto na VM é o fallback aceitável, mas deve reutilizar cache de camadas do Dockerfile sempre que possível.
- **Aprendizado (regra no AGENTS.md): Tailwind CDN x CSP**: Bloquear as diretivas `'unsafe-inline'`/`'unsafe-eval'` do CSP destrói a injeção do framework e quebra 100% da folha de estilos. Qualquer transição de CSP estrito exige compilação prévia de CSS estático offline (Tailwind CLI), validada visualmente antes de qualquer subida.

## Infraestrutura em Produção (GCP, DNS, Caddy & Operações)

### 1. Arquitetura de Nuvem (Google Cloud Platform)
- **Instância de Computação (Compute Engine)**: `homeserver` (Clean Debian 12 Minimal Headless - sem GUI)
- **Tipo de Máquina**: `e2-small` (2 vCPUs compartilhadas, 2 GB RAM, 30 GB SSD)
- **Zona**: `southamerica-east1-a` (São Paulo, Brasil)
- **IP Externo Estático Reservado**: `35.199.88.67` (`homeserver-static-ip`)
- **Diretório da Aplicação na VM**: `/home/ronal/SafraCafe`
- **Ambiente de Execução**: Host Linux rodando Docker Engine & Docker Compose v2.
- **Rotina de Backup Atômico do Banco (SQLite WAL)**:
  - Script autônomo `/home/ronal/SafraCafe/scripts/backup_db.sh` executando `.backup` online via sqlite3 com compressão `gzip -9` e retenção de 14 dias em `/home/ronal/backups/safracafe`.
  - Agendado via cron/systemd-timer diário às 03:00 da manhã.
  - **O backup dos volumes do Stalwart e do Roundcube é feito à parte** por `scripts/backup_mail.sh` (ver a entrada "RESOLVIDO (2026-09-24) — Backup de `mail_db`/`mail_config`/`mail_data`").
- **Política de Rotação de Logs do Docker**:
  - `/etc/docker/daemon.json` com `log-driver: json-file` limitado a `max-size: 50m` e `max-file: 3`.

### 2. Zona de DNS & Borda de Segurança (Google Cloud DNS + Cloudflare CDN)
- **Registrador Oficial**: Google Cloud Domains (`ronaldohomeserver.com`)
- **Provedor de DNS Autoritativo**: Google Cloud DNS (`ronaldohomeserver-zone`) + Cloudflare espelhado
- **Name Servers (NS) do Google Cloud**: `ns-cloud-a1/a2/a3/a4.googledomains.com.`
- **Registros DNS Tipo A** (todos apontam pra `35.199.88.67`): `safracafe`, `cafe` (alias), `webmail`, `mailadmin`, `mail`
- **Registros de Correio DNS**:
  - `MX`: `mail.ronaldohomeserver.com` (Prioridade 10)
  - `TXT (SPF)`: `"v=spf1 mx -all"`
- **Stack Soberana de Correio Eletrônico**: Roundcube Webmail + Stalwart Mail Server (rust, tudo-em-um).
- **Regra de Firewall GCP (`allow-mail-ports`)**: Permite `25`, `587`, `465`, `993`. A porta `4110` (console admin legado do Stalwart) não é atendida por nenhum listener ativo hoje (confirmado via `ss -tlnp` na VM), e reabri-la no firewall sem o serviço correspondente é só superfície de ataque morta esperando "reviver" sozinha numa atualização futura do Stalwart.
- **Regra de Firewall GCP (`allow-mail-caddy-9443`)**: Permite `9443` apenas dos ranges oficiais do Cloudflare.
- **`docker-compose.mail.yml` — Não Publicar Portas Sem Listener Ativo Correspondente**: `4110:4110` (console admin legado) e `8443:443` (rota antiga via gateway do Docker, substituída pela rota direta de container `https://stalwart:443` no `Caddyfile.mail`) foram removidas do compose por não terem mais nenhum listener do Stalwart atendendo nelas — eram porta publicada + firewall aberto para nada, achado numa análise de segurança em 2026-09-23.
- **`STALWART_LOG_LEVEL`**: Mantenha em `info` em produção, não `trace`. O Stalwart não escreve logs em texto legível nem em stdout nem em arquivo acessível (só binários RocksDB internos) — `trace` gerava overhead de CPU/I/O sem nenhum log recuperável para debug. Se precisar investigar algo pontual, suba pra `trace` temporariamente e busque a forma de capturar o output (não assuma que vai aparecer em `docker logs`).
- **Imagens `:latest` no Stack de E-mail São Intencionais, Não um Descuido**: `stalwartlabs/stalwart:latest`, `roundcube/roundcubemail:latest` ficam SEM pin de versão de propósito. O usuário prefere explicitamente o risco de quebra por atualização automática (`docker compose pull` manual, nunca em background/CI) ao risco de ficar exposto a uma vulnerabilidade conhecida por ter esquecido de atualizar uma versão pinada.
- **Políticas de Criptografia Cloudflare**: Modo `Full`, Always Use HTTPS ativado, TLS mínimo 1.2.
- **Origin Rules do Cloudflare**: usadas para rotear `webmail`/`mailadmin`/`mail` pra porta de origem 9443 (ver lição de arquitetura acima). Testado via API — plano Free aceita `action: route` com `origin.port`.

### 3. Roteador de Borda & Proxy Reverso (Caddy)
- **Container SaaS**: `caddy:2-alpine` em `docker-compose.saas.yml` (projeto `safracafe-saas`, container `safracafe-saas-caddy-1`). Portas `80`/`443`, exclusivas do SaaS.
- **Container Mail**: `caddy-mail`, projeto `safracafe-mail`, porta `9443` (ver arquitetura de dois stacks).
- **Certificados SSL/TLS do SaaS**: Gestão 100% automática via ACME (Let's Encrypt/ZeroSSL) para `safracafe.ronaldohomeserver.com` e `cafe.ronaldohomeserver.com`.
- **Certificados do Mail**: `tls internal` (autoassinado pelo próprio Caddy, já que o Cloudflare em modo Full não valida a origem).
- **Regras do `Caddyfile.saas`**:
  ```caddy
  safracafe.ronaldohomeserver.com, cafe.ronaldohomeserver.com {
      reverse_proxy safracafe:8080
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

### 4. Container da Aplicação (`safracafe`)
- **Build Multi-Stage** (`Dockerfile`): `rust:1-slim` (builder, com cache de dependências) → `debian:trixie-slim` (runtime, compatível com GLIBC 2.39+).
- **Hardening de Segurança**: Execução com usuário sem privilégios `appuser:safracafe` (UID/GID 10001).
- **Persistência de Dados**: Volume nomeado `app_data` (`safracafe_app_data`) mapeado em `/usr/app/data`.
- **Variáveis de Ambiente Ativas (`docker-compose.saas.yml`)**:
  - `LOCO_ENV=production`, `PORT=8080`, `BINDING=0.0.0.0`
  - `HOST=https://safracafe.ronaldohomeserver.com`
  - `CORS_ALLOWED_ORIGIN=https://safracafe.ronaldohomeserver.com`
  - `DATABASE_URL=sqlite:///usr/app/data/safracafe_production.sqlite?mode=rwc`
  - `JWT_SECRET=${JWT_SECRET}`, `SMTP_PASSWORD=${SMTP_PASSWORD}` (via `.env` na VM, não versionado)
  - `DB_AUTO_MIGRATE=true`

### 5. Procedimentos Operacionais via Terminal (CLI)
**Importante**: `/home/ronal/SafraCafe` no servidor NÃO é um repositório git (foi deployado por cópia/tarball, não clone) — `git pull` lá dentro falha com `fatal: not a git repository`. Arquivos alterados localmente precisam ser empacotados (`git archive --format=tar HEAD | gzip`) e transferidos via `scp`, depois extraídos com `sudo cp`/`sudo chown ronaldo:ronaldo`. SSH usa OS Login permanente (usuário `segadreammilestone_gmail_com`, chave `C:\Users\ronal\.ssh\google_compute_engine`). Para o **app** (código Rust), o deploy é por imagem: compilar no PC, enviar com `docker save | gzip | ssh | docker load` e recriar só o container `safracafe`; a cópia dos fontes nesta pasta é antiga e não é o que roda (ver "Deploy 2026-09-24").

```powershell
# 1. Inspeção de containers em execução (ambos os stacks)
& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" compute ssh homeserver --zone=southamerica-east1-a --command="sudo docker ps --format 'table {{.Names}}\t{{.Status}}'"

# 2. Consulta de logs em tempo real do SaaS
& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" compute ssh homeserver --zone=southamerica-east1-a --command="sudo docker logs --tail 50 -f safracafe-saas-safracafe-1"

# 3. Reiniciar apenas o stack do SaaS (sem afetar e-mail), reaproveitando a imagem ja compilada — NUNCA use --build aqui
& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" compute ssh homeserver --zone=southamerica-east1-a --command="cd /home/ronal/SafraCafe && sudo docker compose -p safracafe-saas -f docker-compose.saas.yml up -d"

# 4. Reiniciar apenas o stack de e-mail/web (sem afetar o SaaS)
& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" compute ssh homeserver --zone=southamerica-east1-a --command="cd /home/ronal/SafraCafe && sudo docker compose -p safracafe-mail -f docker-compose.mail.yml up -d"

# 5. Build de uma nova imagem direto na VM (fallback quando o Docker Desktop local esta indisponivel)
& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" compute ssh homeserver --zone=southamerica-east1-a --command="cd /home/ronal/SafraCafe && sudo docker build -t safracafe-safracafe:latest ."
```

Para deploy de uma nova versão do binário (mudança de código Rust), seguir o **Padrão Mandatório de Deploy Soberano** acima (build local preferencial + `docker save | ssh`), nunca `build: .` direto no `docker-compose.saas.yml`.

### 6. Painel Administrativo `/coffee` (SafraCafe)
- **Honeypot em `/admin`**: rota convencional redireciona scanners/atacantes pra Rick Roll (HTTP 307). O painel real fica em `/coffee`.
- **2FA obrigatório**: TOTP RFC 6238 (Microsoft Authenticator ou compatível), QR code na primeira ativação.
- **Ciclo de vida de sessão (OWASP/NIST)**: idle timeout 30min, absolute lifetime 2h, janela de desafio TOTP 2min (cookie `coffee_2fa_pending`).
- Indicadores macroeconômicos do censo cafeeiro, barômetro de cotações, auditoria anti-brute-force, e colunas de assinatura SaaS (`subscription_plan`, etc) — tudo no mesmo binário monolítico, sem containers/bancos duplicados.

## Certificado TLS real do Stalwart (Let's Encrypt, ACME DNS-01) — RESOLVIDO 2026-09-24

- Antes: SMTP/IMAP serviam certificado autoassinado (`rcgen`). Agora: Let's Encrypt real (`*.ronaldohomeserver.com` + apex), validade 90 dias, renovacao automatica pelo Stalwart (`nextRetry` ~60 dias).
- Configurado 100% via JMAP (sem UI): `x:DnsServer` Cloudflare (token escopado do `.agent-secrets.local`), `x:AcmeProvider` (challenge `Dns01`), e `x:Domain` com `dnsManagement` e `certificateManagement` = `Automatic`.
- Testado ANTES no staging do Let's Encrypt (deu certo), so entao foi para producao.
- Licoes: (1) o campo `directory` do AcmeProvider e SOMENTE LEITURA — para trocar staging->producao crie um AcmeProvider novo e aponte o Domain para ele; (2) mudar o Domain sem mudanca real (no-op) e reiniciar NAO dispara o pedido; o que funcionou foi alternar `certificateManagement` para `Manual` e voltar para `Automatic` com o novo `acmeProviderId`; (3) um certificado staging existente conta como valido, entao apague-o (`x:Certificate/set destroy`) antes de reemitir; (4) o `dnsManagement` Automatic tambem publica DKIM/MX/SRV/autoconfig na Cloudflare — SPF (`v=spf1 mx -all`) ficou intacto.
- Validacao: `Verify return code: 0` em 465/587/993 (dentro do Roundcube e pela internet), e-mail real entregue ao Gmail, reboot completo da VM, smoke interno 27/27 e externo 33/34 (falha unica = porta 25 bloqueada pela operadora local).
- O smoke_test.sh nao depende mais do emissor `rcgen` (checava `grep rcgen` e dava falso alarme com cert real).
- Bateria final completa apos o cert LE (2026-09-24): envio pela UI do Roundcube (navegador) entregue ao Gmail; cadastro real via `/api/auth/register` (welcome entregue, 0 `mailer error`; usuario de teste apagado do SQLite); porta 25 recebe conexoes publicas (Censys 66.132.172.42 e 23.92.16.189 no log); DNS publico intacto (MX, SPF `mx -all`, DMARC `p=reject`, DKIM rsa+ed25519 20260924); smoke interno 27/27, externo 33/34 (so :25 local); PSI mem sem pressao. Renovacao automatica: `nextRetry = 2026-11-23` (agendada; so comprovavel na data).

## Validação final: `scripts/final_validation.sh`
Roda da maquina do operador (Git Bash; usa `.agent-secrets.local` e SSH). Ordem: reboot completo -> containers/systemd/timers/OOM -> smoke interno + saude (RAM, PSI, swap, disco) -> TLS 465/587/993 -> e-mail real (587 autenticado) -> cadastro real `/api/auth/register` + entrega + 0 `mailer error` -> backups (db+mail) com integridade -> LIMPEZA (`zz-teste`) -> smoke externo. Exit code = numero de falhas. Validado em 2026-09-24 (tudo verde; unica falha tolerada = :25 bloqueada no ISP local). Limite: e-mails de teste ficam no Gmail/Enviados do Roundcube. **Versão atual:** o script usa só a caixa `test@`, sem enviar ao Gmail (ver "`scripts/final_validation.sh` migrado para a caixa `test@`").

## Caixa exclusiva de testes `teste@ronaldohomeserver.com` (2026-09-24)
**Caixa apagada por ordem do usuário em 2026-09-24 e substituída pela `test@`; texto mantido como histórico.** Criada via JMAP (`x:Account/set`, `@type: User`, `roles: User`, `domainId: b`). Senha aleatoria de 20 caracteres em `.agent-secrets.local` (`STALWART_TESTE_*`). Validada: login IMAPS, SMTP 587 autenticado, envio e recebimento ida-e-volta, senha errada rejeitada; smoke interno verde apos a criacao. Uso: SOMENTE testes (ver AGENTS.md); nunca ronaldo/admin/Gmail. Para cadastro real de teste o app avisa `ronaldo@`, entao esse teste exige tratamento a parte.

## Deploy 2026-09-24: aviso de cadastro passa a ir para `aproval@` (commit cf6dfb8)
- Mudanca de codigo: `REGISTRATION_NOTICE_EMAIL` em `src/mailers/auth.rs` = `aproval@ronaldohomeserver.com` (antes `ronaldo@`). `cargo test` (Windows nativo): 22 + 51 passando.
- Caixas Stalwart: `teste@` criada e APAGADA (ordem do usuario, id `e`); `aproval@` criada (id `f`, senha em `.agent-secrets.local`, chaves `STALWART_APROVAL_*`). Login IMAPS, SMTP 587 e ida-e-volta validados.
- Verificado antes: imagem em uso `7b943f705b0a` foi criada 1 min depois do ultimo commit de codigo (0b2c2b5) = codigo do PC == codigo no ar; unica diferenca era esta linha. A copia de fontes em `/home/ronal/SafraCafe` na VM e ANTIGA e NAO e o que roda (o app roda pela imagem).
- Build: WSL (Docker), `git archive HEAD | docker build -` (contexto so com arquivos versionados: sem `.agent-secrets.local` nem `.claude`). Tempo medido: 1 min 02 s (nao sei se reaproveitou cache do BuildKit). Imagem nova `a06dd19a73ad` (186 MB).
- Transferencia PC->VM: `docker save | gzip | ssh | docker load` (entrada na VM, sem custo de saida). Imagem anterior guardada como `safracafe-safracafe:prev` (7b943f705b0a) para rollback: `docker tag safracafe-safracafe:prev safracafe-safracafe:latest` + `docker compose -f docker-compose.saas.yml up -d --no-deps --force-recreate safracafe`.
- Troca: so o container `safracafe` foi recriado (`--no-deps --force-recreate`), mesmos volumes. Validacao: smoke interno 27/27, externo 33/34 (so :25 do ISP local), PSI ok, swap 158 MB (< 200), binario em uso com `aproval@` e sem `ronaldo@`, 4 usuarios no banco, /login /termos /privacidade = 200. Erros `Token not found in any of the configured JWT locations` no log = 401 do spider do smoke externo (esperado).
- NAO verificado de ponta a ponta: envio real do aviso a `aproval@` (exigiria cadastro real, que escreve no banco de producao). Cobertura: `cargo test` + marca `aproval@` no binario.

## Caixa `test@ronaldohomeserver.com` (2026-09-24, id `g`)
Criada por ordem do usuario para uso EXCLUSIVO do script de validacao, no lugar de enviar e-mail ao Gmail pessoal. Nome literal `test` (a antiga `teste@`, id `e`, foi apagada). Credenciais em `.agent-secrets.local` (`STALWART_TEST_*`, senha aleatoria). Validada: login IMAPS (5 pastas), SMTP 587 autenticado, ida-e-volta (1 mensagem recebida), senha errada rejeitada; contas `admin`, `ronaldo`, `rogerio`, `aproval` intactas; smoke interno 27/27. O `scripts/final_validation.sh` já foi migrado para esta caixa (ver a seção seguinte).

## `scripts/final_validation.sh` migrado para a caixa `test@` (2026-09-24)
Nenhum e-mail de teste vai mais ao Gmail pessoal nem usa `ronaldo@`/`admin@`/`rogerio@`. Fluxo: envio e recebimento `test@` -> `test@` via SMTP 587 + IMAPS, cadastro real com e-mail `test+zz-teste-<ts>@ronaldohomeserver.com` (boas-vindas cai em `test@`), limpeza por UID exato na caixa `test@` e por e-mail EXATO no banco (antes era por padrao com `%`). O relay de saida deixou de ser provado por envio ao Gmail: agora a checagem le os logs do Stalwart (entregas reais anteriores via `smtp.gmail.com`). Execucao completa de validacao (reboot incluso): 🟢 TUDO OK — usuarios 5 -> 4, 0 mensagens `zz-teste` na `test@`, smoke interno 27/27, externo 33/34 (so :25 do ISP local), swap 28 MB. Limite: o aviso de novo cadastro de cada rodada cai em `aproval@` e NAO e removido pelo script.
Achado (nao e do script), RESOLVIDO em 2026-09-25: o relay do Gmail reescrevia o remetente (no Mailinator, `ronaldo@` aparecia como `segadreammilestone@gmail.com` e depois como `ronaldohomeserver@gmail.com`). Corrigido trocando o relay para o Brevo com o dominio autenticado (ver "Relay trocado do Gmail para o Brevo (2026-09-25)").

## Relay Gmail trocado para a conta dedicada `ronaldohomeserver@gmail.com` (2026-09-24)
- Antes: rota `gmail-relay` (Stalwart, `x:MtaRoute`, id `jgh7iabrksqa`, `smtp.gmail.com:587`) autenticava como `segadreammilestone@gmail.com` (conta pessoal do usuario). Agora autentica como `ronaldohomeserver@gmail.com` com senha de app propria (`GMAIL_RELAY_NEW_*` em `.agent-secrets.local`).
- Passos: (1) teste de login SEM enviar: `openssl s_client -starttls smtp` + `AUTH PLAIN` a partir da VM -> `235 2.7.0 Accepted`; (2) `x:MtaRoute/set update` so de `authUsername` e `authSecret` (`{"@type":"Value","secret":...}`); (3) `docker restart safracafe-mail-stalwart-1` (sem evento de recarga no log, entao o restart garante que so vale a credencial do banco); (4) envio sintetico `test@` -> inbox publico Mailinator: `delivery.delivered`, Gmail respondeu `OK ... gsmtp`; smoke interno 27/27.
- Rollback desta troca (historico): voltar para a conta pessoal deixou de ser possivel em 2026-09-25, quando o agente removeu do `.agent-secrets.local` o bloco `GMAIL_RELAY_USER`/`GMAIL_RELAY_PASSWORD` (backup do arquivo fora do repositorio, em `D:\CODEX\BACKUP_GCP_20260924_164538\`). A conta pessoal nao e mais usada por nada.
- Pendencias (fechadas em 2026-09-25): o remetente foi lido no Mailinator pelo usuario (ver "Relay trocado do Gmail para o Brevo"). A senha de app antiga da conta PESSOAL NAO foi revogada: o usuario a considera desnecessaria, pois a senha so foi passada ao agente; ela foi removida do `.agent-secrets.local`.
- Provado em 2026-09-25: o remetente que chegava ao destinatario era `ronaldohomeserver@gmail.com` (reescrita do Gmail, causa do problema). Esta rota foi SUBSTITUIDA pelo Brevo na mesma data.

## Incidente 2026-09-24: arquivos de memória listados pelo tipo, não pelo uso
Ao receber a ordem de analisar "todos os arquivos de documentação... que você trabalhe como memória persistente", o agente listou `README.md` e `RELATORIO_ENTREGA.md` por serem `.md` de documentação, sem verificar se eram usados como memória (não são: são informativos do repositório no GitHub). O usuário corrigiu duas vezes. Regra derivada no AGENTS.md: listar pelo uso, não pelo tipo.

## Incidente 2026-09-24: `SafraCafe.md` fora da lista de memória e proposta fora do escopo
Ao listar os arquivos de memória, o agente deixou de fora `.claude/output-styles/SafraCafe.md` (o estilo com as regras absolutas, carregado em toda resposta), embora ele conte como memória pelo critério do uso. Ao ser perguntado só "por que esqueceu dele?", o agente respondeu e ainda propôs corrigir a regra sem que isso fosse pedido, violando a regra de escopo do prompt. Correção: a lista do AGENTS.md passou a incluir o `SafraCafe.md`.

## Incidente 2026-09-24: `SafraCafe.md` descrito por rodeio, omitindo que é versão reduzida
Ao explicar o `.claude/output-styles/SafraCafe.md`, o agente disse que ele era "só as regras, e sem nada que não esteja também nas regras do AGENTS.md", omitindo o fato principal: é uma versão REDUZIDA do `AGENTS.md` (10 regras, carregadas em toda resposta). O usuário perguntou por que o fato foi omitido. Regra derivada no AGENTS.md: dizer o fato completo e direto, sem rodeio.
## Histórico de incidentes (relatos movidos do AGENTS.md)
- **Linha 71 do AGENTS.md (testar a hipótese primeiro):** Ler o log e já alterar o compose/deploy é violação (cobrado pelo usuário em 2026-09-24, caso Roundcube `tls://`).
- **Linha 72 do AGENTS.md (validação final automática):** nunca depois de ele perguntar "e vc testou reboot?". Isso vale em dobro depois de uma sessão que já mostrou que restart quebra coisas inesperadamente.
- **Linha 87 do AGENTS.md (Co-Authored-By):** Reincidência registrada (2026-09-24): o lembrete de sistema no início de cada sessão/turno manda adicionar `Co-Authored-By` e o agente obedeceu por reflexo num commit — corrigido com `git commit --amend` ANTES do push.
- **Linha 91 do AGENTS.md (tráfego de saída da VM):** incidente: 307 MB de imagens Docker baixadas antes da aprovação da opção A, que foi rejeitada.
- **Linha 94 do AGENTS.md (script destrutivo):** Ao remover volumes Docker anônimos, o script tentou `mkdir` da pasta de cópia, recebeu `Permission denied`, IGNOROU o erro e seguiu apagando; só não perdeu dados porque o Docker (root) criou a pasta sozinho ao gravar a cópia — sorte, não controle.
- **Linha 95 do AGENTS.md (caixa `test@`, trecho):** lembrar que a caixa antiga `teste@`, em português, foi apagada.
- **Linha 95 do AGENTS.md (caixa `test@`, frase final):** O `scripts/final_validation.sh` JÁ usa somente `test@` (migrado em 2026-09-24, validado com saída 🟢 TUDO OK); o cadastro de teste do script usa `test+zz-teste-<ts>@ronaldohomeserver.com`, e o aviso desse cadastro cai em `aproval@` (o script não mexe nessa caixa e avisa disso).
- **Linha 139 do AGENTS.md (notificação de novo cadastro, trecho):** alterado de `ronaldo@` em 2026-09-24 por ordem do usuário.
- **Regra 'Testar tudo' do AGENTS.md:** cobrado em 2026-09-24.
- **Regra 'Validação final' do AGENTS.md:** cobrado em 2026-09-24, várias vezes.
- **Regra 'Ação destrutiva ou em lote sem escopo provado' do AGENTS.md:** incidente grave em 2026-09-24: `STORE 1:* +FLAGS \Deleted` + `EXPUNGE` apagou a caixa de entrada INTEIRA do ronaldo@ durante um teste.
- **Regra 'Tráfego de saída da VM' do AGENTS.md:** cobrado em 2026-09-24.
- **Regra 'Pedido de leitura/inventário' do AGENTS.md:** cobrado em 2026-09-24.
- **Regra 'Script destrutivo aborta' do AGENTS.md:** erro em 2026-09-24.
- **Regra 'Caixa exclusiva do script de validação' do AGENTS.md:** criada por ordem do usuário em 2026-09-24, substitui enviar e-mail ao Gmail pessoal.
- **Regra 'Proibido sair do escopo do prompt' do AGENTS.md:** ordem expressa do usuário em 2026-09-24.
- **Regra 'Após toda gravação, enviar o texto exato' do AGENTS.md:** ordem expressa do usuário em 2026-09-24.
- **Regra 'Rotular cada comando' do AGENTS.md:** cobrado em 2026-09-24. Exemplo: chamar `du --exclude` de "exclusão do Docker" fez o usuário achar que o Docker foi apagado. Ambiguidade de texto foi tratada pelo usuário como equivalente ao incidente da caixa de e-mail: quebra de confiança.
- **Regra 'Ao gravar uma regra ordenada pelo usuário' do AGENTS.md:** erro em 2026-09-24. O usuário mandou gravar "proibido de sair do escopo do prompt" e o agente acrescentou por conta própria "tabelas, ressalvas, riscos, alternativas, perguntas", palavras que o usuário não disse; a regra ficou errada e teve de ser corrigida.
- **Regra 'Não prometer tempo curto' do AGENTS.md:** o build no PC foi medido separadamente (1 min 02 s no WSL em 2026-09-24).
- **Regra 'Sync Visual' do AGENTS.md (removida por obsoleta):** mandava não instruir o usuário a abrir o localhost antes dos testes passarem; o app não roda no PC, então a regra deixou de se aplicar (removida em 2026-09-24).

## Segurança: notas e histórico movidos do AGENTS.md
- **Magic-Link Removido (Era Mock, Nunca Lançado)**: A feature de login por magic-link era boilerplate do gerador do Loco, nunca de fato lançada — o fluxo real de cadastro já usa fila de aprovação manual. Removida por completo (rota, controller, mailer, model, testes) em `b971c6b`. Se alguém pedir essa feature de volta, é uma decisão de produto nova, não um bug a corrigir.
- **`cargo audit` — Vulnerabilidade Conhecida e Monitorada (RUSTSEC-2023-0071, crate `rsa`)**: `cargo audit` reporta `rsa 0.9.10` (Marvin Attack, timing side-channel, severidade média, sem fix upstream disponível). Vem transitivamente de `jsonwebtoken` (via `loco-rs`) — não é dependência direta. **Não explorável nesta aplicação**: o app usa exclusivamente `JWT_SECRET` simétrico (HS256, string plana no YAML), nunca chave RSA/RS256; o caminho de código vulnerável do `rsa` nunca é invocado em runtime. Rodar `cargo audit` periodicamente e reavaliar apenas se a árvore de dependências mudar (ex.: alguém introduzir JWT com RSA) ou se sair um fix upstream.

## Descrição de funcionalidades (movida do AGENTS.md)
- **Custos Globais vs Específicos por Talhão**: A entidade `costs` suporta despesas a nível de propriedade inteira com `plot_id` nullable (`Option<i64>`). Em SQLite, alterações de constraint NOT NULL exigem recriação da tabela via migration preservando dados com `INSERT INTO ... SELECT`.
- **Menu Superior Responsivo & Agrupamento Tático**: Links de navegação agrupados em dropdowns semânticos (`Manejo & Safras`, `Finanças & Vendas`, `Inteligência & Fiscal`) com menu lateral off-canvas para mobile.
- **Layout de Cotações em Comercialização**: Cards de preços em `/sales` usam orientação vertical (`flex-col`) para evitar sobreposição entre valor da saca e metadados.
- **Cotação em Tempo Real (Mercado Físico & Fallback)**: Fonte primária no mercado físico (Guaxupé/Cooxupé via Notícias Agrícolas) e fallback automático pro mercado futuro (ICE Nova York KC=F via Yahoo Finance + USD/BRL via AwesomeAPI/Banco Central). Worker `FetchQuotes` + endpoint sob demanda `POST /api/price-quotes/refresh`.
- **Praça Regional & Cotação Dupla**: Foco estrito em Cachoeiro de Itapemirim e região Sul/Caparaó do ES. Dois pólos: **Conilon Tipo 7/8** (CCCV/Cooabriel) e **Arábica Tipo 6** (Caparaó), exibidos lado a lado no dashboard.
- **Inteligência de Mercado & Curva de Cotações**: `GET /api/price-quotes/history?days={7|30|90|365}` com estatísticas (mín/máx/média/variação) e sobreposição do Break-Even individual. Progressive disclosure: curva imediata, relatório detalhado sob demanda.
- **Ciclo Agronômico de Custos & Break-Even**: 6 etapas agronômicas (Preparo do Solo, Plantio, Tratos Culturais, Colheita, Pós-Colheita, Estocagem/Comercialização), safras plurianuais (`crop_year`), tipos de custo padronizados. Break-Even rateia custos reais com a colheita acumulada (`total_cost / total_bags`).
- **Assistente Agronômico & Calagem Padrão ES (Incaper)**: `POST /api/agronomy/calagem` implementa $NC = \frac{(V_2 - V_1) \times T}{PRNT}$ (meta $V_2=60\%$). `POST /api/agronomy/adubacao` calcula demanda de N/P₂O₅/K₂O com cronograma de 4 parcelas (outubro-março).
- **Previsão Hiperlocal & Janelas Operacionais (Open-Meteo)**: `GET /api/weather/forecast` usa coordenadas da fazenda (fallback Cachoeiro de Itapemirim). Janela de pulverização: `🌧️ Não Aplicar` (chuva >2mm ou prob >50%), `💨 Vento Forte` (rajada >18km/h), `🌅 Aplicar Cedo` (vento 11-18km/h sem chuva), `🌱 Janela Ideal` (vento ≤10km/h, seco). Rajada máxima no ES costuma bater 12-18km/h à tarde; manhã calma (3-10km/h) — não gerar alerta genérico o dia todo.
- **Invalidação Server-Side e Refresh Token Rotation (RTR)**: No logout, o backend incrementa `token_version` do usuário para anular JWTs legados. Cada renovação (`POST /api/auth/refresh`) consome e invalida o token anterior; reutilizações suspeitas invalidam toda a família de tokens do usuário.
- **Fila de Aprovação de Produtores (Beta Fechado) & Roles Ofuscadas**: Novos usuários são criados com status pendente (`s_7a3d1e5`). Login antes da liberação manual é rejeitado com `400 Bad Request`, sem emissão de JWT. Roles/status usam identificadores opacos (`r_9f83a1b` Master/Admin, `r_4c7e2d9` Produtor; `s_7a3d1e5` Pendente, `s_2b91c7a` Aprovado, `s_8d4f0c3` Rejeitado).
- **Notificação de Novo Cadastro por E-mail**: Além do e-mail de boas-vindas ao produtor, `register()` envia um segundo e-mail para `AuthMailer::REGISTRATION_NOTICE_EMAIL` (`aproval@ronaldohomeserver.com`) avisando do pedido pendente de aprovação. Testes de contagem de e-mail em `tests/requests/auth.rs` levam isso em conta (2 e-mails por registro, não 1).
- **Honeypot em `/admin` e Painel Administrativo em `/coffee`**: A rota `/admin` (e `/admin/*`) redireciona scanners/invasores pro Rick Roll com HTTP 307. O painel de gestão soberana reside exclusivamente em `/coffee`, com 2FA TOTP obrigatório e ciclo de sessão OWASP/NIST (idle 30min, absolute 2h).

## Resumo de infra (movido do AGENTS.md)
Toda a operação de servidor (GCP, DNS, Cloudflare, Docker, Caddy, Stalwart,
procedimentos de deploy) está em **[`docs/RUNBOOK.md`](docs/RUNBOOK.md)** —
leia antes de qualquer tarefa de infra. Resumo rápido:

- Dois stacks Docker isolados: `docker-compose.saas.yml` (SafraCafe) e `docker-compose.mail.yml` (Roundcube+Stalwart), nunca misturados.
- Deploy soberano: build local (ou na VM como fallback) + transferência, nunca GitHub Actions/CI de terceiros.
- `/home/ronal/SafraCafe` no servidor não é um repo git — o app roda por imagem Docker: o deploy é feito enviando a imagem compilada (`docker save | ssh | docker load`) e recriando o container; a cópia dos fontes nessa pasta é antiga e não é o que roda.
- Compilação Rust release do zero na VM `e2-small` leva 45-55min; o Dockerfile já tem cache de dependências pra builds subsequentes.

## Referência do Loco (movida do AGENTS.md)
### Where things live

```
src/app.rs            # impl Hooks for App — registers routes/workers/tasks (the wiring hub)
src/controllers/      # HTTP handlers grouped into Routes
src/models/_entities/ # GENERATED Sea-ORM entities — do not hand-edit
src/models/*.rs       # your model logic
src/workers/          # background jobs
src/tasks/            # CLI/admin tasks
src/mailers/          # email
migration/            # Sea-ORM migrations
config/*.yaml         # per-environment config (LOCO_ENV)
tests/                # request/model/task tests
docs/RUNBOOK.md        # infra/deploy/ops — VM, Docker, Cloudflare, Stalwart
```

### Useful commands

```
cargo loco start            # run the app
cargo loco db migrate       # apply migrations
cargo loco routes           # list routes
cargo loco task <name>      # run a task
cargo loco doctor           # check the environment
```

### Learn more

- Framework agent guide: https://loco.rs/AGENTS.md
- Full single-file reference: https://loco.rs/llms-full.txt
- Docs: https://loco.rs/docs

## Incidente 2026-09-24: frase sem referente após remover trecho
Ao mover a regra do CSP do RUNBOOK para o AGENTS.md, o agente removeu a primeira frase da linha do RUNBOOK e não releu o resultado: sobrou "Bloquear essas diretivas…", com "essas" sem referente. Foi corrigido na alteração seguinte. Regra derivada no AGENTS.md: reler a linha resultante depois de remover um trecho.

## Incidente 2026-09-25: senha escrita em documento versionado e removida de todo o histórico
O agente escreveu a senha `[SENHA-REMOVIDA]` no RUNBOOK (relato do relay Gmail, commit `23aac86` de 24/09), e ela foi enviada ao GitHub (repositório privado). A senha continua em uso (o usuário decidiu não trocá-la), então foi removida de todo o histórico: backup em `git bundle` fora do repo, `git filter-branch --index-filter` trocando só essa string por `[SENHA-REMOVIDA]` em docs/RUNBOOK.md nos 31 commits afetados (143 commits no total, mensagens, autores e datas preservados), `git push --force-with-lease` do `main` (de `48bdd20` para `a2228c5`). Regra derivada, incorporada à regra de Credenciais do AGENTS.md: nunca escrever valor de segredo em arquivo versionado. Na primeira gravação a regra foi criada como nova, duplicando o tema da regra de Credenciais; o usuário exigiu varrer o arquivo antes de gravar (reescrever a regra existente, e reportar conflito), e a duplicata foi fundida.

## Incidente 2026-09-25: valor de segredo exibido ao listar o `.agent-secrets.local`
Para ler as chaves, o agente rodou `sed 's/=.*/=<oculto>/'` no `.agent-secrets.local`. O `sed` só mascarou linhas com `=`; um comentário do arquivo contém uma senha em texto e foi impresso na conversa. Não foi para o repositório (arquivo git-ignorado). Regra derivada, incorporada à regra de Credenciais do AGENTS.md: listar só os nomes das chaves, nunca o arquivo mascarado.

## Incidente 2026-09-25: pedido ao usuário sem o endereço completo
Para verificar o remetente no Mailinator, o agente pediu duas vezes que o usuário abrisse um inbox citando só o nome (`zz-teste-alias-<ts>`), sem o link. O usuário perguntou se devia adivinhar o endereço. Regra derivada, incorporada à regra de guiar o usuário em painéis externos do AGENTS.md: todo pedido de ação traz, na mesma mensagem, o link completo, o endereço exato e o que copiar.

## Relay trocado do Gmail para o Brevo (2026-09-25)
- Problema: o Gmail reescreve o remetente para a conta do relay (`ronaldohomeserver@gmail.com`) porque o endereco `@ronaldohomeserver.com` nao e um alias verificado ali. Provado: mensagem `test@` -> Mailinator chegou com remetente Gmail. Curinga (`*@dominio`) nao existe no "Enviar e-mail como" do Gmail; alias por caixa exigiria verificacao manual para cada caixa nova.
- Solucao: relay SMTP do Brevo (plano gratis permanente, 300 e-mails/dia, segundo a pesquisa do dia; marca do Brevo nos e-mails do plano gratis nao verificada) com o dominio `ronaldohomeserver.com` autenticado. Qualquer `@ronaldohomeserver.com` passa a valer como remetente, sem passo extra por caixa nova.
- DNS publicados na Cloudflare (so criados, nada alterado): TXT `@` `brevo-code:...`, CNAME `brevo1._domainkey` e `brevo2._domainkey` -> `b1/b2.ronaldohomeserver-com.dkim.brevo.com` (sem proxy). NAO publicado: o DMARC `p=none` sugerido pelo Brevo (o DMARC atual `p=reject` foi mantido; o Brevo deu check verde mesmo assim). SPF `v=spf1 mx -all` mantido. Subdominio de marca do Brevo: nao usado (opcional).
- Brevo: conta criada pelo usuario com `segadreammilestone@gmail.com`; chave SMTP `ronaldohomeserver`, variante Padrao, SEM expiracao fixa, mas expira apos 90 dias seguidos sem uso. Bloqueio por IP do Brevo NAO ativado. Chaves em `.agent-secrets.local`: `BREVO_SMTP_HOST`, `BREVO_SMTP_PORT`, `BREVO_SMTP_USER`, `BREVO_SMTP_PASSWORD`.
- Stalwart: a rota `gmail-relay` (id `jgh7iabrksqa`) foi ATUALIZADA (`address`, `port`, `authUsername`, `authSecret`); o nome `gmail-relay` foi mantido porque a `MtaOutboundStrategy` aponta para ele, entao hoje ele e so um nome e o destino real e o Brevo. Backup dos volumes de e-mail antes (`backup_mail.sh`, sem parar container), backup abre; `docker restart` do Stalwart depois. Rollback: `x:MtaRoute/set` de volta para `smtp.gmail.com`, `ronaldohomeserver@gmail.com` e a senha `GMAIL_RELAY_NEW_PASSWORD`, mais restart.
- Como chamar o JMAP do Stalwart hoje: o painel publico (`mailadmin`) devolve 403 para clientes de script (Cloudflare); a porta interna 8080 esta fechada. O caminho que funcionou: da VM, dentro do container `safracafe-mail-caddy-mail-1`, `wget` para `https://stalwart:443/jmap/` com Basic auth, login e corpo passados por entrada padrao do ssh (bytes, sem `
`).
- Prova: entrega de `test@` para o inbox publico do Mailinator com `delivery.delivered`, `hostname = smtp-relay.brevo.com`, `code = 250`; no Mailinator o remetente apareceu como `test@ronaldohomeserver.com` (print do usuario).
- Pendencias do usuario: nenhuma. A revogacao das senhas de app do Gmail e opcional (decisao do usuario: so seria necessaria se vazassem). A da conta `ronaldohomeserver@gmail.com` (`GMAIL_RELAY_NEW_*`) segue no `.agent-secrets.local` apenas como plano B; sai quando o usuario decidir que o Brevo basta.

## Incidente 2026-09-25: agente tratou o `.agent-secrets.local` como arquivo do usuario
Depois de recomendar revogar as senhas de app antigas, o agente manteve as duas escritas no `.agent-secrets.local` e, ao ser questionado, chamou o arquivo de "seu arquivo", oferecendo-se para apagar so se o usuario mandasse. O arquivo e memoria do agente (o AGENTS.md o lista como arquivo que o agente le e escreve): manter em dia e tirar credencial aposentada e trabalho do agente. Correcao aplicada: backup fora do repositorio e remocao do bloco exato da conta pessoal. Regra derivada, incorporada a regra de Credenciais do AGENTS.md.

## Incidente 2026-09-25: respostas longas e navegador deixado aberto
O usuario reclamou que o agente era prolixo, misturava assuntos, deixava o navegador aberto e nao dizia em que estagio estava. Regra derivada, incorporada a regra 'Dizer o fato completo e direto' do AGENTS.md: respostas SEMPRE CURTAS (o usuario recusou a versao com condicoes).

## Deploy 2026-09-25: paginas legais corrigidas (commit 94575a1)
- Mudanca: `assets/views/legal/privacidade.html` e `termos.html`. Direitos do titular em linguagem simples (copia dos dados e exclusao da conta sao pedidas por e-mail, porque nao ha botao na tela), Brevo no lugar de "via Gmail", link "← Voltar ao sistema" no topo direito (leva a `/`, que manda o visitante sem login para `/login`), data 25/09/2026.
- Deploy por imagem: build no WSL (65 s), imagem `122a46a0b3b4`; a anterior `a06dd19a73ad` ficou como `safracafe-safracafe:prev` (rollback); so o container `safracafe` foi recriado.
- Provas: `cargo test` 22 + 51 ok; paginas no ar com 200, sem "via Gmail" e sem as rotas tecnicas; link testado no navegador; `final_validation.sh` 🟢 TUDO OK (exit 0; smoke interno 27/27, externo 33/34 so a :25 do ISP).
- Pendente de produto (nao feito): botoes reais de "Baixar meus dados" e "Excluir minha conta" nas telas; as rotas `GET /api/auth/export-data` e `DELETE /api/auth/account` existem no backend.

## Incidente 2026-09-25: termo inventado pelo agente atribuido ao usuario
O agente batizou de "portao de conclusao" a regra do `final_validation.sh` (commit f34f0d1, 24/09) e, quando o usuario estranhou o termo, disse que era "apelido nosso". Nas sessoes salvas, o usuario nunca usou a palavra (so perguntou o que era). Corrigido: termo trocado por "validacao final" no AGENTS.md e no RUNBOOK. Regra derivada, incorporada a regra 'Dizer o fato completo e direto': so nomes comuns e descritivos, sem apelido inventado e sem atribuir termo ao usuario sem prova.
