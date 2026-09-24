# Runbook de Infraestrutura — SafraCafé

Este arquivo concentra tudo que é operação de VM, Docker, Cloudflare, Stalwart
e deploy. Convenções de código e regras de comportamento do agente ficam em
[`AGENTS.md`](../AGENTS.md) — este arquivo é só sobre "como o servidor roda".

## Lições Operacionais (Knowledge Base)

- **PROIBIDO Testar TLS com `openssl s_client` Sem Entrada (Falso Negativo)**: Rodar `openssl s_client -connect host:porta -quiet` (ou com `timeout`) SEM alimentar stdin via `echo |` faz o comando ficar esperando entrada interativa; sobre uma sessao SSH nao-interativa, isso se comporta como falha de handshake (`SSL_ERROR_SYSCALL` / `unexpected eof`), mesmo quando o servidor esta 100% saudavel. SEMPRE testar com `echo | openssl s_client -connect host:porta -servername <sni>`. Um diagnostico inteiro de "NAT do Docker quebrado" foi feito em cima desse falso negativo antes de perceber o erro de metodologia.
- **SMTP de Producao Roteado via Stalwart Local (nao Gmail Direto)**: O `safracafe` (stack `docker-compose.saas.yml`, rede `saasnet`) envia e-mail transacional conectando no Stalwart local via `172.18.0.1:465` (gateway da rede `saasnet` ate a porta SMTPS publicada no host pelo stack de mail), com implicit TLS e autenticacao (`SMTP_USER`/`SMTP_PASSWORD` via env, sem default de senha). O Stalwart, por sua vez, roteia a entrega final via relay Gmail (por isso o SPF inclui `include:_spf.google.com`) — o GCP bloqueia SMTP de saida direto na porta 25. NUNCA configurar o app pra falar direto com `smtp.gmail.com` — o Stalwart ja resolve isso.
- **Painel Admin do Stalwart (`mailadmin`) com Falha HTTP Persistente Após QUALQUER Restart do Container — SEM WORKAROUND CONHECIDO**: Achado mais preciso (2026-09-24, investigação extensa): reproduz de forma 100% consistente após **qualquer** ciclo de vida do container `stalwart` — `docker restart`, `docker stop`+`start` (é o que `backup_mail.sh` faz, já que o RocksDB não é hot-backup-safe), e até `docker compose ... up -d --force-recreate stalwart` (recriação completa, não só restart do processo). TLS handshake sempre completa normalmente (confirmado em múltiplas camadas: `openssl s_client` direto na porta, `wget` de dentro do container `caddy-mail` na rede `mailnet` direto pra `stalwart:443`, com e sem `Host:` correto), mas a camada HTTP reseta a conexão (`Connection reset by peer`) toda vez. Também testado e descartado: reiniciar o `caddy-mail` (elimina hipótese de connection pool/keepalive preso em IP antigo do container recriado). IMAP (993), SMTP (465/587) e o healthcheck do Docker (que bate em outro endpoint interno, não o `:443` público) continuam OK — só o listener HTTPS administrativo trava. **Consequência prática para `backup_mail.sh`**: todo backup diário às 03:15 vai deixar o `mailadmin` inacessível até a próxima vez que alguém reiniciar o container manualmente (o que, por este mesmo bug, não resolve). Causa raiz não identificada — sem acesso a logs internos do Stalwart (não escreve texto legível em stdout nem arquivo, só RocksDB binário) não dá pra ir além sem debugar o binário/fonte do Stalwart diretamente. Não bloqueia e-mail (webmail/SMTP seguem normais). Próximo passo: abrir issue upstream em `stalwartlabs/stalwart` com esse comportamento específico, incluindo que sobrevive a recreate completo do container.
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
- **CRITICO: `mv` pra atualizar arquivo bind-mounted (single-file) NÃO propaga pro container sem recreate**: Docker bind mount de um ARQUIVO único (`- ./Caddyfile.mail:/etc/caddy/Caddyfile:ro`) prende o mount ao inode do arquivo no momento em que o container é criado, não ao caminho. Rodar `sudo mv /tmp/novo.conf /home/ronal/SafraCafe/Caddyfile.mail` no host troca o inode daquele caminho (mesmo em mesmo filesystem via `rename()`) — o container continua enxergando o conteúdo ANTIGO indefinidamente, mesmo depois de `caddy reload` (reload lê o arquivo que o container VÊ, que é o antigo). Sintoma: `docker exec ... cat Caddyfile` mostra conteúdo desatualizado, `stat` mostra `mtime` antigo, e a mudança "não aplica" apesar do reload rodar sem erro. **Fix**: usar `sudo cp` (sobrescreve o conteúdo do MESMO inode) em vez de `sudo mv` ao atualizar um arquivo bind-mounted individualmente — ou, se já usou `mv`, rodar `docker compose ... up -d --force-recreate <servico>` pra remontar do zero.
- **CRITICO: `name:` de Projeto Obrigatorio em Compose Files Multiplos no Mesmo Diretorio**: Quando dois `docker-compose.*.yml` coexistem no mesmo diretorio SEM um campo `name:` explicito no topo do arquivo, o Docker Compose usa o nome do diretorio como project name para AMBOS, gerando containers com o MESMO nome em ambos. Isso e catastrofico: rodar `docker compose -f arquivo-A.yml down` remove containers que na verdade pertencem ao stack B, por colisao de nome — foi o que aconteceu ao migrar o SaaS pro compose novo, derrubando acidentalmente o Roundcube/Stalwart do stack de mail que estava rodando havia minutos. SEMPRE declare `name: <nome-unico>` no topo de cada compose file quando mais de um stack roda no mesmo diretorio/servidor.
- **CRITICO: NUNCA use `build: .` num `docker-compose.yml` novo/renomeado na VM de producao**: Um compose novo com `build: .` (mesmo com o mesmo Dockerfile de sempre) faz o Docker rebuildar a imagem do ZERO com um nome de imagem diferente (baseado no novo project name), ignorando a imagem ja compilada existente — disparando o build Rust release completo (45-55min na VM `e2-small`). Sempre reaproveite a imagem ja existente via `image: <nome-da-imagem-ja-compilada>:latest` (verificar com `docker images`) em vez de `build: .`, exceto quando o codigo realmente mudou e um novo build e intencional (nesse caso, buildar local — ou na propria VM caso a maquina local esteja indisponivel — e transferir/taguear conforme o padrao de Deploy Soberano abaixo).
- **Backup Preventivo Antes de Qualquer Operacao Destrutiva em Volumes de Producao**: Antes de parar/remover containers que montam volumes com dados reais (contas de e-mail, mensagens, configs), sempre rodar um backup pontual via `docker run --rm -v <volume>:/data -v <dir-host>:/backup alpine tar czf /backup/<nome>.tar.gz -C /data .` para CADA volume envolvido, mesmo que a operacao pareça segura. Isso deve ser feito ANTES de iniciar a operacao, nao depois de o usuario perguntar "vc fez backup?".
- **Configuracao do Stalwart Nao Eh Versionavel em Arquivo (JMAP + RocksDB)**: Diferente do Roundcube (que le arquivos `.php` de um volume), o Stalwart nao expoe suas configuracoes via variavel de ambiente (fora das iniciais de bootstrap: `STALWART_HOSTNAME`, `STALWART_LOG_LEVEL`) nem via arquivo flat editavel. Toda configuracao pos-setup (feita pela WebUI em Settings) fica armazenada internamente no RocksDB (volume `mail_db`) e e lida/escrita exclusivamente via chamadas JMAP em lote (`POST /jmap/`), nao uma API REST simples. Mudancas feitas pela WebUI (ex: Settings > Network > HTTP > Security > "Permissive CORS policy") sao aplicadas ao configurar + Actions > Reload > "Server settings" (recarrega sem reiniciar o container) e persistem no volume `mail_db` entre restarts/recriacoes do container, mas NAO sobrevivem a uma seed do zero do volume.
- **CORS entre `mailadmin` e `mail` (Issuer OAuth Fixo)**: A WebUI do Stalwart usa OAuth/OIDC internamente com o `iss` (issuer) fixado no `STALWART_HOSTNAME` (`mail.ronaldohomeserver.com`). Acessar a WebUI por um dominio alias diferente (`mailadmin.ronaldohomeserver.com`) faz o fluxo de login completar o formulario mas falhar no passo de troca de codigo por token com erro `Failed to fetch` / bloqueio de CORS no console. Corrigido ativando "Permissive CORS policy" em Settings > Network > HTTP > Security, seguido de Actions > Reload > Server settings. Sem esse reload a mudanca fica salva mas nao tem efeito.
- **Gap de Backup: `mail_db`/`mail_config`/`mail_data` do Stalwart NAO estao cobertos**: O script `scripts/backup_db.sh` faz backup exclusivamente do SQLite do SafraCafe (`safracafe_production.sqlite`). Os volumes Docker do Stalwart (`mail_db` com RocksDB, `mail_config`, `mail_data`) — que contem TODAS as contas de e-mail, mensagens e configuracoes administrativas — nao tem nenhuma rotina de backup. Isso precisa ser resolvido separadamente (backup do volume Docker inteiro ou export via `stalwart --export`).
- **Caddy → Stalwart via Gateway Docker (nao service name direto)**: O Stalwart rejeita/falha em conexoes vindas de IPs de containers vizinhos na mesma bridge (ex: `stalwart:443` resolvendo para o IP do container), mas aceita conexoes que chegam via o gateway da rede Docker. Solucao: mapear a porta HTTPS do Stalwart no host (`"8443:443"` no compose) e configurar o Caddy com `reverse_proxy https://<gateway-da-rede>:8443 { transport http { tls_insecure_skip_verify } }`. NUNCA aponte `reverse_proxy` direto para `stalwart:<porta>` nas rotas HTTP/HTTPS internas — so funciona para SMTP/IMAP que nao tem essa restricao de origem.
- **Porta 8080 do Stalwart (`http-recovery`) Eh Temporaria, Nao Confie Nela**: O listener `http-recovery` na porta 8080 so existe durante o bootstrap inicial (antes do setup ser concluido). Uma vez que a config real e persistida no RocksDB e o container reinicia, esse listener fecha permanentemente e nunca mais reabre. Nunca configure rotas de producao apontando para essa porta.
- **PROIBIDO Enviar Comandos Não Testados/Verificados ao Usuário**: Nunca instrua o usuário a rodar um comando (PowerShell, Bash, gcloud, etc.) que o agente não tenha efetivamente testado ou confirmado ser sintaticamente correto no ambiente real dele. Ex: o PowerShell do usuário tem Execution Policy restrita e bloqueia scripts `.ps1` do gcloud, exigindo sempre o caminho completo do `.cmd` (`& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" ...`).
- **PROIBIDO Apagar/Regenerar Chaves SSH Locais (`google_compute_engine*`) da VM de Produção**: A máquina do operador já possui uma chave SSH (`C:\Users\ronal\.ssh\google_compute_engine`) previamente autorizada e em uso ativo por outros agentes/ferramentas para acessar a VM `homeserver`. Rodar `rm -f` nesses arquivos e deixar o `gcloud compute ssh` regenerar um novo par destrói irreversivelmente a chave privada antiga e quebra o acesso de todos que dependiam dela. Diagnóstico de "Server refused our key" NUNCA deve começar apagando/regenerando a chave existente. **Fix definitivo aplicado**: `enable-oslogin=TRUE` na VM + chave registrada via `gcloud compute os-login ssh-keys add`, permanente e gerenciado por IAM. SSH hoje usa usuário `segadreammilestone_gmail_com` com a chave `C:\Users\ronal\.ssh\google_compute_engine`.
- **PROIBIDO Inferir Caminhos de UI em Paineis Externos (Cloudflare, GCP Console, etc)**: Nunca instrua o usuario a clicar em um menu/aba/botao especifico de um painel externo baseado em memoria/suposicao. Se o agente nao tem acesso direto e logado, deve pedir print da tela atual e so entao indicar o proximo passo com base no que o print mostra. Ao guiar preenchimento de formulario, va campo por campo, na ordem em que aparecem na tela, sem pular nenhum.
- **Compilação Rust Release em VMs Compartilhadas (e2-small / Cold Build)**: O primeiro build release (`cargo build --release`) com o ecossistema completo do Loco.rs, Sea-ORM e Axum em instâncias com 2 vCPUs compartilhadas (`e2-small`) consome aproximadamente 45 a 55 minutos. NUNCA prometa tempos curtos (<15 min) para compilações do zero em máquinas burstable. Um `Dockerfile` com cache de dependências (copiar `Cargo.toml`/`Cargo.lock` + build com código fake antes do código real) reduz builds subsequentes drasticamente, mas o primeiro build ainda paga o custo total.
- **Proibição Estrita de GitHub Actions / CI de Terceiros**: É terminantemente PROIBIDO o uso de GitHub Actions ou qualquer serviço de CI/CD de terceiros neste projeto. Todo o controle de build, entrega e deploy deve permanecer estritamente soberano e sob controle direto do operador.
- **Padrão Mandatório de Deploy Soberano (Build Local + Docker Stream)**: Builds de atualização preferencialmente NÃO devem ser compilados do zero dentro do servidor GCP — a imagem deve ser construída no ambiente local do desenvolvedor e transferida via `docker buildx build --platform linux/amd64 -t safracafe:latest . && docker save safracafe:latest | gzip -9 | ssh homeserver "docker load"`. Quando o ambiente local (Docker Desktop) está indisponível, o build direto na VM é o fallback aceitável, mas deve reutilizar cache de camadas do Dockerfile sempre que possível.
- **Proibição Estrita de Quebra de Frontend por Scanners Sintéticos (Tailwind CDN x CSP)**: É terminantemente PROIBIDO remover diretivas permissivas de CSP (`'unsafe-inline'` / `'unsafe-eval'`) enquanto o frontend depender do `cdn.tailwindcss.com`. Bloquear essas diretivas destrói a injeção do framework e quebra 100% da folha de estilos. Qualquer transição de CSP estrito exige compilação prévia de CSS estático offline (Tailwind CLI), validada visualmente antes de qualquer subida.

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
  - **Gap conhecido**: não cobre os volumes do Stalwart (ver lição acima).
- **Política de Rotação de Logs do Docker**:
  - `/etc/docker/daemon.json` com `log-driver: json-file` limitado a `max-size: 50m` e `max-file: 3`.

### 2. Zona de DNS & Borda de Segurança (Google Cloud DNS + Cloudflare CDN)
- **Registrador Oficial**: Google Cloud Domains (`ronaldohomeserver.com`)
- **Provedor de DNS Autoritativo**: Google Cloud DNS (`ronaldohomeserver-zone`) + Cloudflare espelhado
- **Name Servers (NS) do Google Cloud**: `ns-cloud-a1/a2/a3/a4.googledomains.com.`
- **Registros DNS Tipo A** (todos apontam pra `35.199.88.67`): `safracafe`, `cafe` (alias), `webmail`, `mailadmin`, `mail`
- **Registros de Correio DNS**:
  - `MX`: `mail.ronaldohomeserver.com` (Prioridade 10)
  - `TXT (SPF)`: `"v=spf1 ip4:35.199.88.67 include:_spf.google.com ~all"`
- **Stack Soberana de Correio Eletrônico**: Roundcube Webmail + Stalwart Mail Server (rust, tudo-em-um).
- **Regra de Firewall GCP (`allow-mail-ports`)**: Permite `25`, `587`, `465`, `993`. **NUNCA reabra a `4110`** (console admin legado do Stalwart) — ela não é atendida por nenhum listener ativo hoje (confirmado via `ss -tlnp` na VM), e reabri-la no firewall sem o serviço correspondente é só superfície de ataque morta esperando "reviver" sozinha numa atualização futura do Stalwart. Se precisar dela de novo, confirme primeiro que o Stalwart está de fato escutando nela localmente antes de expor pro `0.0.0.0/0`.
- **Regra de Firewall GCP (`allow-mail-caddy-9443`)**: Permite `9443` apenas dos ranges oficiais do Cloudflare.
- **`docker-compose.mail.yml` — Não Publicar Portas Sem Listener Ativo Correspondente**: `4110:4110` (console admin legado) e `8443:443` (rota antiga via gateway do Docker, substituída pela rota direta de container `https://stalwart:443` no `Caddyfile.mail`) foram removidas do compose por não terem mais nenhum listener do Stalwart atendendo nelas — eram porta publicada + firewall aberto para nada, achado numa análise de segurança em 2026-09-23. Antes de publicar (`ports:`) qualquer porta nova de um serviço de terceiros, confirme com `ss -tlnp`/`docker exec ... netstat` que algo de fato está escutando nela.
- **`STALWART_LOG_LEVEL`**: Mantenha em `info` em produção, não `trace`. O Stalwart não escreve logs em texto legível nem em stdout nem em arquivo acessível (só binários RocksDB internos) — `trace` gerava overhead de CPU/I/O sem nenhum log recuperável para debug. Se precisar investigar algo pontual, suba pra `trace` temporariamente e busque a forma de capturar o output (não assuma que vai aparecer em `docker logs`).
- **Imagens `:latest` no Stack de E-mail São Intencionais, Não um Descuido**: `stalwartlabs/stalwart:latest`, `roundcube/roundcubemail:latest` ficam SEM pin de versão de propósito. O usuário prefere explicitamente o risco de quebra por atualização automática (`docker compose pull` manual, nunca em background/CI) ao risco de ficar exposto a uma vulnerabilidade conhecida por ter esquecido de atualizar uma versão pinada. NÃO sugira pinar essas versões como "boa prática" sem re-litigar esse trade-off — já foi decidido e é uma escolha de risco consciente do dono do produto.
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
**Importante**: `/home/ronal/SafraCafe` no servidor NÃO é um repositório git (foi deployado por cópia/tarball, não clone) — `git pull` lá dentro falha com `fatal: not a git repository`. Arquivos alterados localmente precisam ser empacotados (`git archive --format=tar HEAD | gzip`) e transferidos via `scp`, depois extraídos com `sudo cp`/`sudo chown ronaldo:ronaldo`. SSH usa OS Login permanente (usuário `segadreammilestone_gmail_com`, chave `C:\Users\ronal\.ssh\google_compute_engine`).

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
