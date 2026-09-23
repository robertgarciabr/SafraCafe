# Agent guide for this Loco app

This is a **Loco** (loco.rs) application — an all-in-one, batteries-included Rust
web framework. Routing, the database (Sea-ORM), background jobs, a scheduler,
mailers, tasks, storage, caching, and testing are already integrated. **Prefer
Loco's built-ins and generators over adding external crates or wiring
infrastructure by hand.**

## Where things live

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
```

## How to work in this app

- **Add features with generators**, then edit:
  `cargo loco generate model|scaffold|controller|worker|task|mailer|migration ...`.
  The generators also wire new code into `src/app.rs`.
- **Everything uses `AppContext` (`ctx`)**: `ctx.db`, `ctx.config`,
  `ctx.mailer`, `ctx.storage`, `ctx.cache`, `ctx.queue_provider`. Don't create
  your own DB pool, server, or job queue.
- Start every controller/model/worker/task with `use loco_rs::prelude::*;`.
- App code returns `loco_rs::Result<T>` and uses `?`.
- Config is YAML in `config/`; secrets come from the environment via the
  `get_env` Tera helper inside the YAML.
- Primary/foreign keys are `i64` (this is Loco 0.17+).
- Tests: `request::<App, _, _>(|request, ctx| async move { ... }).await;`.

## Useful commands

```
cargo loco start            # run the app
cargo loco db migrate       # apply migrations
cargo loco routes           # list routes
cargo loco task <name>      # run a task
cargo loco doctor           # check the environment
```

## Learn more

- Framework agent guide: https://loco.rs/AGENTS.md
- Full single-file reference: https://loco.rs/llms-full.txt
- Docs: https://loco.rs/docs

## Regras de Workflow (Rigidez Tática)
- **Comunicação Prévia Mandatória (O Quê, Quando e Por Quê)**: É terminantemente PROIBIDO sair executando comandos, diagnósticos ou alterações sem antes explicar de forma explícita e clara para o usuário exatamente: (1) **O que** vai ser feito, (2) **Quando / Em que ordem**, e (3) **Por que** essa ação é necessária. A explicação DEVE anteceder qualquer execução, NUNCA ser deixada para o final.
- **Zero Achismo & Test-Driven**: A cada modificação de backend ou frontend, por mínima que seja, execute testes de regressão automatizados imediatamente (`cargo test`).
- **Sync Visual**: Nunca instrua o usuário a abrir o Localhost ou testar o app na interface visual ANTES que 100% da compilação e dos testes de retaguarda estejam finalizados com laudo de sucesso (PASS). Aguarde ativamente a confirmação no terminal.
- **Zero Confiança no Frontend (Backend Authority)**: NUNCA confie em validação, temporizador, expiração, role, id ou sanitização executada exclusivamente no frontend/cliente. Toda regra de negócio, autorização, autenticação, controle de inatividade e ciclo de vida de sessão DEVE ser garantida e imposta pelo backend (Rust/Loco/DB). O frontend serve estritamente para UX.
- **Commits Contínuos & Rastreabilidade Git**: A cada mudança, refatoração ou correção validada, realize commit atômico e push imediato para o repositório GitHub remoto, garantindo histórico linear e capacidade de rollback seguro e granular a qualquer momento.

## Meta-Regra de Memória
- **Persistência Absoluta**: Toda vez que o usuário pedir para "gravar na memória" (ou variantes), registre a regra ou instrução DIRETAMENTE neste arquivo `AGENTS.md`. NUNCA guarde apenas no contexto da sessão atual. Este arquivo é a memória definitiva.
- **Gravação Automática de Erros, Sem Precisar Ser Cobrado**: Sempre que o agente cometer um erro real (identificado pelo usuário ou pelo próprio agente) durante a sessão — comando errado, suposição incorreta, ação destrutiva, informação falsa/não verificada, etc — ele DEVE registrar a lição correspondente neste arquivo proativamente, na mesma resposta em que o erro é reconhecido, sem esperar o usuário pedir "grave na memória". Cobrar isso repetidamente é sinal de falha do agente em seguir esta regra.

## Lições Aprendidas (Knowledge Base)
- **PROIBIDO Testar TLS com `openssl s_client` Sem Entrada (Falso Negativo)**: Rodar `openssl s_client -connect host:porta -quiet` (ou com `timeout`) SEM alimentar stdin via `echo |` faz o comando ficar esperando entrada interativa; sobre uma sessao SSH nao-interativa (como as usadas pelo agente), isso se comporta como falha de handshake (`SSL_ERROR_SYSCALL` / `unexpected eof`), mesmo quando o servidor esta 100% saudavel. SEMPRE testar com `echo | openssl s_client -connect host:porta -servername <sni>` — a forma correta e ja validada nesse projeto. Um diagnostico inteiro de "NAT do Docker quebrado" foi feito em cima desse falso negativo antes de perceber o erro de metodologia.
- **Config do Loco Usa Delimitador `<%= %>` (ERB), NAO `{{ }}` (Jinja/Tera Padrao)**: Os arquivos `config/*.yaml` deste projeto usam `<%= get_env(name="X", default="Y") %>` para interpolacao de variaveis de ambiente, nao a sintaxe `{{ }}` mais comum em outros projetos Tera. Usar `{{ }}` silenciosamente NAO gera erro imediato, mas o valor literal `{{ ... }}` vaza pro config renderizado, quebrando o app de forma confusa. Sempre conferir o delimitador real olhando um exemplo ja existente no mesmo arquivo antes de adicionar uma nova interpolacao.
- **SMTP de Producao Roteado via Stalwart Local (nao Gmail Direto)**: O `safracafe` (stack `docker-compose.saas.yml`, rede `saasnet`) envia e-mail transacional conectando no Stalwart local via `172.18.0.1:465` (gateway da rede `saasnet` ate a porta SMTPS publicada no host pelo stack de mail), com implicit TLS e autenticacao (`SMTP_USER`/`SMTP_PASSWORD` via env, sem default de senha). O Stalwart, por sua vez, roteia a entrega final via relay Gmail (por isso o SPF inclui `include:_spf.google.com`) — o GCP bloqueia SMTP de saida direto na porta 25. NUNCA configurar o app pra falar direto com `smtp.gmail.com` — o Stalwart ja resolve isso.
- **Painel Admin do Stalwart (porta 8443/mailadmin) com Falha HTTP Persistente Pos-Reboot**: Apos o reboot completo da VM e mesmo apos restart do Docker daemon, a porta 8443 (admin HTTPS do Stalwart, alcancada via gateway) segue com TLS funcionando (handshake OK, confirmado via `echo | openssl s_client`) mas a camada HTTP falhando (curl retorna `SSL_ERROR_SYSCALL`/timeout mesmo com `--http1.1`). IMAP (993) e SMTP (465/587) no mesmo Stalwart funcionam normalmente. Causa raiz ainda nao identificada — pendente de investigacao futura, nao bloqueia webmail nem SMTP.
- **Arquitetura Sovereign com Dois Stacks Docker Isolados (SaaS x Mail+Web)**: Por exigencia explicita do operador, o SaaS (`safracafe`) e o servidor de e-mail/web (`roundcube`+`stalwart`) rodam em **dois docker-compose files totalmente distintos e isolados por rede**, nunca misturados:
  - `docker-compose.saas.yml` (projeto `safracafe-saas`): `safracafe` + `caddy` proprio, rede `saasnet`, portas 80/443 do host.
  - `docker-compose.mail.yml` (projeto `safracafe-mail`): `roundcube` + `stalwart` + `caddy-mail` proprio, rede `mailnet`, HTTPS na porta **9443** do host (nao 443, que ja pertence ao SaaS).
  - Roteamento por dominio (`webmail`/`mailadmin`/`mail` -> porta 9443) e feito por uma **Origin Rule no Cloudflare** (Rules > Origin Rules, `action: route`, `origin.port`), nao por Caddy/SNI-router local. Testado e funcional no plano Free do Cloudflare.
  - Porta 9443 exige regra de firewall GCP dedicada (`allow-mail-caddy-9443`), restrita aos ranges oficiais de IP do Cloudflare (https://www.cloudflare.com/ips-v4), nunca `0.0.0.0/0` — só o Cloudflare deve alcançar essa porta.
  - `Caddyfile.mail` usa `tls internal` (certificado autoassinado do proprio Caddy) em vez de Let's Encrypt, pois o Cloudflare em modo "Full" SSL nao valida o certificado de origem — evita conflito de porta 80 para ACME com o Caddy do SaaS.
  - Arquivos antigos (`docker-compose.prod.yml`, `Caddyfile`) e backups pontuais (`.bak`, `.bak2`, `.bak3`) foram removidos do servidor e do repositório apos a migracao ser validada em producao; `git log` preserva o historico caso seja necessario consultar o estado anterior.
  - **Teste de persistencia validado**: reboot completo da VM (`gcloud compute instances reset`) confirmou que os 5 containers dos dois stacks sobem sozinhos via `restart: always`, sem intervencao manual, com dados intactos e login IMAP/webmail/mailadmin funcionando normalmente pos-boot.
- **CRITICO: `name:` de Projeto Obrigatorio em Compose Files Multiplos no Mesmo Diretorio**: Quando dois `docker-compose.*.yml` coexistem no mesmo diretorio SEM um campo `name:` explicito no topo do arquivo, o Docker Compose usa o nome do diretorio como project name para AMBOS (ex: "safracafe"), gerando containers com o MESMO nome (`safracafe-roundcube-1`) em ambos. Isso e catastrofico: rodar `docker compose -f arquivo-A.yml down` remove containers que na verdade pertencem ao stack B, por colisao de nome — foi o que aconteceu ao migrar o SaaS pro compose novo, derrubando acidentalmente o Roundcube/Stalwart do stack de mail que estava rodando havia minutos. SEMPRE declare `name: <nome-unico>` no topo de cada compose file quando mais de um stack roda no mesmo diretorio/servidor.
- **CRITICO: NUNCA use `build: .` num `docker-compose.yml` novo/renomeado na VM de producao**: Um `docker-compose.saas.yml` novo com `build: .` (mesmo com o mesmo Dockerfile de sempre) faz o Docker rebuildar a imagem do ZERO com um nome de imagem diferente (baseado no novo project name), ignorando a imagem ja compilada existente — disparando o build Rust release completo (45-55min na VM `e2-small`, ja documentado). Sempre reaproveite a imagem ja existente via `image: <nome-da-imagem-ja-compilada>:latest` (verificar com `docker images`) em vez de `build: .`, exceto quando o codigo realmente mudou e um novo build e intencional (nesse caso, buildar local e transferir via `docker save | ssh`, conforme o padrao ja documentado de Deploy Soberano).
- **Backup Preventivo Antes de Qualquer Operacao Destrutiva em Volumes de Producao**: Antes de parar/remover containers que montam volumes com dados reais (contas de e-mail, mensagens, configs), sempre rodar um backup pontual via `docker run --rm -v <volume>:/data -v <dir-host>:/backup alpine tar czf /backup/<nome>.tar.gz -C /data .` para CADA volume envolvido, mesmo que a operacao pareça segura (parar container nao apaga volume, mas erros de execucao podem). Isso deve ser feito ANTES de iniciar a operacao, nao depois de o usuario perguntar "vc fez backup?".
- **PROIBIDO Inferir Caminhos de UI em Paineis Externos (Cloudflare, GCP Console, etc)**: Nunca instrua o usuario a clicar em um menu/aba/botao especifico de um painel externo (Cloudflare, GCP, qualquer SaaS de terceiro) baseado em memoria/suposicao de como a interface "costuma ser". Interfaces mudam de versao pra versao e variam por tipo de conta. Se o agente nao tem acesso direto e logado aquele painel para navegar e verificar o caminho real, deve pedir ao usuario para mandar um print da tela atual e só entao indicar o proximo passo com base no que o print mostra — nunca adiantar varios passos numa sequencia nao verificada. Alem disso, ao guiar o preenchimento de um formulario (ex: criar API token), va campo por campo, na ordem em que aparecem na tela, sem pular nenhum (nem os que parecem opcionais) — pular um campo e so voltar nele depois confunde o usuario e passa a impressao de descuido.
- **Configuracao do Stalwart Nao Eh Versionavel em Arquivo (JMAP + RocksDB)**: Diferente do Roundcube (que le arquivos `.php` de um volume), o Stalwart nao expoe suas configuracoes via variavel de ambiente (fora das iniciais de bootstrap: `STALWART_HOSTNAME`, `STALWART_LOG_LEVEL`) nem via arquivo flat editavel. Toda configuracao pos-setup (feita pela WebUI em Settings) fica armazenada internamente no RocksDB (volume `mail_db`) e e lida/escrita exclusivamente via chamadas JMAP em lote (`POST /jmap/`), nao uma API REST simples. Mudancas feitas pela WebUI (ex: Settings > Network > HTTP > Security > "Permissive CORS policy") sao aplicadas ao configurar + Actions > Reload > "Server settings" (recarrega sem reiniciar o container) e persistem no volume `mail_db` entre restarts/recriacoes do container, mas NAO sobrevivem a uma seed do zero do volume — nesse caso precisam ser reconfiguradas manualmente pela WebUI.
- **CORS entre `mailadmin` e `mail` (Issuer OAuth Fixo)**: A WebUI do Stalwart usa OAuth/OIDC internamente com o `iss` (issuer) fixado no `STALWART_HOSTNAME` (`mail.ronaldohomeserver.com`). Acessar a WebUI por um dominio alias diferente (`mailadmin.ronaldohomeserver.com`) faz o fluxo de login completar o formulario mas falhar no passo de troca de codigo por token (`fetch` para `https://mail.ronaldohomeserver.com/auth/token` a partir da origem `mailadmin...`) com erro `Failed to fetch` / bloqueio de CORS no console (`No 'Access-Control-Allow-Origin' header`). Corrigido ativando "Permissive CORS policy" em Settings > Network > HTTP > Security, seguido de Actions > Reload > Server settings. Sem esse reload a mudanca fica salva mas nao tem efeito (o preflight OPTIONS continua sem o header ate recarregar).
- **Gap de Backup: `mail_db`/`mail_config`/`mail_data` do Stalwart NAO estao cobertos**: O script `scripts/backup_db.sh` documentado faz backup exclusivamente do SQLite do SafraCafe (`safracafe_production.sqlite`). Os volumes Docker do Stalwart (`mail_db` com RocksDB, `mail_config`, `mail_data`) — que contem TODAS as contas de e-mail, mensagens e configuracoes administrativas — nao tem nenhuma rotina de backup. Isso precisa ser resolvido separadamente (backup do volume Docker inteiro ou export via `stalwart --export`).
- **Caddy: `mailadmin`/`mail` apontam para Stalwart via Gateway Docker (nao service name direto)**: O Stalwart rejeita conexoes vindas de IPs de containers vizinhos na mesma bridge (ex: `stalwart:443` resolvendo para o IP do container, tipo `172.18.0.3`), aceitando apenas conexoes que chegam via o gateway da rede Docker. O Caddyfile usa `reverse_proxy https://172.18.0.1:8443` (porta do host mapeada para a 443 interna do Stalwart via `"8443:443"` no compose) com `transport http { tls_insecure_skip_verify }`, replicando o mesmo padrao ja usado para outras rotas Stalwart. NUNCA aponte `reverse_proxy` direto para `stalwart:<porta>` nas rotas HTTP/HTTPS internas — so funciona para SMTP/IMAP que nao tem essa restricao de origem.
- **Porta 8080 do Stalwart (`http-recovery`) Eh Temporaria, Nao Confie Nela**: O listener `http-recovery` na porta 8080 (mencionado nos logs como "Port 8080 is open for initial setup") so existe durante o bootstrap inicial (antes do setup ser concluido). Uma vez que a config real e persistida no RocksDB e o container reinicia, esse listener fecha permanentemente e nunca mais reabre. Nunca configure rotas de producao (Caddyfile, etc) apontando para essa porta — ela e efemera por design.
- **PROIBIDO Enviar Comandos Não Testados/Verificados ao Usuário**: Nunca instrua o usuário a rodar um comando (PowerShell, Bash, gcloud, etc.) que o agente não tenha efetivamente testado ou confirmado ser sintaticamente correto no ambiente real dele. Ex: o PowerShell do usuário tem Execution Policy restrita e bloqueia scripts `.ps1` do gcloud (`gcloud` puro falha com `PSSecurityException`), exigindo sempre o caminho completo do `.cmd` (`& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" ...`). Antes de passar QUALQUER comando para o usuário executar manualmente, valide mentalmente (ou de fato, quando possível) que ele é equivalente ao que o próprio agente usaria com sucesso no mesmo ambiente/shell.
- **PROIBIDO Apagar/Regenerar Chaves SSH Locais (`google_compute_engine*`) da VM de Produção**: A máquina do operador já possui uma chave SSH (`C:\Users\ronal\.ssh\google_compute_engine`) previamente autorizada e em uso ativo por outros agentes/ferramentas (ex: antigravity) para acessar a VM `homeserver` no GCP. Rodar `rm -f` nesses arquivos e deixar o `gcloud compute ssh` regenerar um novo par destrói irreversivelmente a chave privada antiga (sem backup, sem Lixeira no `rm` do Git Bash) e quebra o acesso de TODOS os agentes/ferramentas que dependiam dela, pois a nova chave pública frequentemente não se propaga automaticamente para `~/.ssh/authorized_keys` da VM (guest-agent pode não sincronizar em imagens minimalistas). Diagnóstico de erro "Server refused our key" ou "Permission denied (publickey)" NUNCA deve começar apagando/regenerando a chave existente — primeiro tente conectar normalmente, verifique logs/firewall, e se necessário gere uma chave NOVA com nome diferente (nunca sobrescrevendo a existente) e autorize-a manualmente via SSH-in-browser do Console GCP, preservando a chave original intacta.
- **HTMX vs Formulários Nativos**: Se um `<form>` não tiver action/method, e houver `hx-boost="true"` no `body`, o HTMX vai sequestrar a submissão e transformá-la num `GET /atual` silencioso, matando os event listeners JS puros. Use `hx-disable` ou configure o `hx-post` direto na tag do form.
- **Ciclo de Vida de Scripts com HTMX Boost (`htmx:load` / `htmx:afterSettle`)**: Com `hx-boost="true"` no body, a navegação entre abas não faz full-page reload, impedindo que blocos `<script>` soltos rodem novamente ao voltar à página. Funções de inicialização de tela (gráficos, requisições de clima e métricas de dashboard) DEVEM estar acopladas ao evento `htmx:load` (verificando a existência do elemento alvo) e atualização de menus em `htmx:afterSettle`.
- **Limpeza de Testes (Truncate)**: Ao adicionar Scaffolds com Chaves Estrangeiras apontando para `users`, modifique o `App::truncate` em `src/app.rs` para rodar `truncate_table` em TODAS as filhas primeiro (sales, farms, etc.) antes da `users`. Caso contrário, os testes de auth falham na sequência por sujeira de Foreign Key do SQLite, retornando erros fantasmas `401 Unauthorized` de conflitos de e-mails já existentes.
- **JWT e Caracteres no Secret**: O helper `generate_jwt` utiliza a crate `jsonwebtoken`. Segredos de JWT no `config/*.yaml` que contêm `_` (underscores) causam falha silenciosa de parsing base64 (`InvalidByte(20, 95)`), resultando em erro 401 durante o login nos testes e em dev. Sempre gere segredos estritamente alfanuméricos.
- **Consultas UUID no Sea-ORM com SQLite**: Em SQLite, o campo `PID` (do tipo Uuid) não pode ser filtrado passando uma `String` genérica em `.eq("...")`. Ele não dará erro de compilação, mas sempre retornará nulo (User not found) silenciosamente porque a comparação TEXT vs BLOB/UUID falha. Sempre utilize `users::Model::find_by_pid(db, &auth.claims.pid)` que faz o parse de `Uuid::parse_str` adequadamente, em vez de `users::Column::Pid.eq(auth.claims.pid.clone())`.
- **Cotação em Tempo Real (Mercado Físico & Fallback)**: A busca de cotações em tempo real usa arquitetura resiliente sem chave de API: fonte primária no mercado físico (Guaxupé/Cooxupé via Notícias Agrícolas) e fallback automático para mercado futuro (ICE Nova York KC=F via Yahoo Finance + USD/BRL via AwesomeAPI/Banco Central). Implementada no BackgroundWorker `FetchQuotes` e com endpoint sob demanda `POST /api/price-quotes/refresh`.
- **Praça Regional de Cotação**: O foco da aplicação é estritamente **Cachoeiro de Itapemirim e região Sul/Caparaó do Espírito Santo**. A cotação principal monitorada no mercado físico é o **Café Conilon Tipo 7/8 (CCCV / Cooabriel / Espírito Santo)**, com valores locais reais em R$/saca de 60kg.
- **Cotação Dupla Regional (Conilon ES + Arábica Caparaó)**: O Espírito Santo possui dois pólos cafeeiros cruciais: o **Conilon Tipo 7/8 (CCCV / Cooabriel / Cachoeiro e baixadas)** e o **Arábica Tipo 6 (Região do Caparaó e Montanhas do ES)**. A tela de comercialização e os workers capturam e exibem ambos lado a lado no dashboard de vendas.
- **Prefixo de Rotas no Loco Controller**: Evite encadear `.prefix("...")` seguidos no mesmo `Routes::new()` para views HTML e APIs REST, pois o último prefixo sobrescreve o anterior. Registre rotas de páginas (`/sales`) e APIs (`/api/sales/...`) diretamente ou em controllers separados.
- **Isolamento Multiusuário e Prevenção de IDOR**: Em todas as operações de dados do produtor (fazendas, talhões, colheitas, custos e vendas), o backend SEMPRE deriva e valida a cadeia de propriedade a partir do `auth.claims.pid` do JWT autenticado. Vendas e resumos (`/api/sales`, `/api/sales/summary`) nunca consultam tabelas de forma irrestrita; filtram estritamente pelas colheitas/talhões/fazendas vinculadas ao `user_id`, rejeitando acessos cruzados com 401/404.
- **Lógica de Negócio e Prevenção de Double-Spend/Overselling**: No registro de vendas de café (`POST /api/sales`), o backend SEMPRE calcula o estoque restante real (`total_harvested - already_sold`) do lote específico (`harvest_id`). Nunca confie em saldos enviados pelo cliente; vendas que excedam o saldo remanescente devem ser barradas com `400 Bad Request`.
- **Hardening de Docker e Prevenção de Container Escape**: Containers de produção nunca devem rodar com usuário `root` (UID 0). Crie um usuário de sistema sem privilégios (`appuser:safracafe`, UID/GID 10001) com ownership estrito de arquivos e diretivas `USER appuser` no Dockerfile.
- **Proteção Anti-Brute Force e Rastreabilidade**: Endpoints de autenticação devem implementar rate limiting por IP, bloqueio temporário de conta após 5 falhas consecutivas de senha (`locked_until`), e alertas estruturados `tracing::warn!` em JSON para detecção precoce de ataques em ferramentas de SIEM/APM.
- **CORS Restrito e Allowlist**: O middleware de CORS em produção (`config/production.yaml`) NUNCA deve permitir origens arbitrárias (`*`). Deve utilizar uma allowlist explícita via variável de ambiente `CORS_ALLOWED_ORIGIN` (ex: `https://app.safracafe.com.br`), com métodos HTTP estritamente necessários (`GET, POST, PUT, DELETE`) e headers autorizados (`authorization, content-type, x-refresh-token`).
- **Validação Rígida de Input no Backend**: NUNCA confie em tipos ou valores vindos do cliente. Campos numéricos (quantidades de sacas, preços, áreas de fazenda) devem ser validados no backend contra `<= 0` retornando `400 Bad Request`. Strings em campos numéricos devem ser rejeitadas no nível de desserialização (Axum/Serde) com `422 Unprocessable Entity`.
- **Invalidação Server-Side e Refresh Token Rotation (RTR)**: Ao realizar logout, o backend incrementa `token_version` do usuário para anular instantaneamente tokens JWT legados ainda dentro da janela de expiração. Cada renovação (`POST /api/auth/refresh`) consome e invalida o token anterior; reutilizações suspeitas invalidam toda a família de tokens daquele usuário para barrar session hijacking.
- **Sintaxe de Parâmetros de Rota no Loco / Axum 0.8+**: Rotas com parâmetros dinâmicos NUNCA devem usar prefixo de dois-pontos (`:id`). No Axum 0.8+ e Loco 1.1+, a sintaxe obrigatória é chaves (`/{id}`). O uso de `:id` causa panic em tempo de boot do router com a mensagem `"Path segments must not start with ':'"`.
- **Custos Globais vs Específicos por Talhão**: A entidade e tabela `costs` suporta despesas a nível de propriedade inteira (energia, ITR, estradas) com `plot_id` nullable (`Option<i64>`). Em SQLite, alterações de constraint NOT NULL exigem recriação da tabela via migration preservando dados com `INSERT INTO ... SELECT`.
- **Implementação Única de `ActiveModelBehavior` no Sea-ORM**: Nunca defina `impl ActiveModelBehavior for ActiveModel {}` tanto no arquivo gerado `src/models/_entities/<entity>.rs` quanto em `src/models/<entity>.rs`. A duplicidade causa erro de compilação `error[E0119]: conflicting implementations of trait`. A lógica customizada (como hooks `before_save`) deve residir estritamente em `src/models/<entity>.rs`.
- **Ciclo Agronômico de Custos & Break-Even**: A gestão de despesas é segmentada nas 6 etapas agronômicas (`1. Preparo do Solo`, `2. Plantio / Implantação`, `3. Tratos Culturais / Manejo`, `4. Colheita / Panha`, `5. Pós-Colheita / Secagem`, `6. Estocagem / Comercialização`), com safras plurianuais (`crop_year`) e tipos de custo padronizados (`cost_type`). O Break-Even rateia os custos reais com a colheita acumulada do produtor autenticado (`total_cost / total_bags`) comparando com cotações regionais em tempo real.
- **Inteligência de Mercado & Curva de Cotações Sob Demanda**: O endpoint `GET /api/price-quotes/history?days={7|30|90|365}` provê dados históricos de cotações regionais (Conilon ES e Arábica Caparaó) com agregação de métricas estatísticas (mínima, máxima, média e variação percentual) e sobreposição do Ponto de Equilíbrio individual do produtor. A interface do usuário adota o princípio de Progressive Disclosure: curva gráfica imediata no painel e relatório detalhado expansível sob demanda para evitar sobrecarga cognitiva.
- **Centralização DRY da Cadeia de Posse & Break-Even (`users.rs`)**: Para eliminar duplicação de queries relacionais e evitar divergências de regras de negócio entre controllers (`sales`, `costs`, `dashboard`), os métodos de derivação de propriedade (`get_farm_ids`, `get_plot_ids`, `get_harvest_ids`) e o cálculo mestre de Ponto de Equilíbrio (`calculate_breakeven`) residem de forma canônica e centralizada em `src/models/users.rs`. Todos os controllers consomem estritamente a API do modelo de usuário.
- **Indexação Composta para Inteligência de Mercado**: Consultas analíticas de séries temporais de preços (`GET /api/price-quotes/history` e buscas de cotação atual) utilizam o índice composto `idx_price_quotes_type_date ON price_quotes (coffee_type, date)` criado via migração Sea-ORM dedicada, prevenindo full-table scans à medida que o histórico de mercado cresce.
- **Assistente Agronômico & Calagem Padrão ES (Incaper)**: O endpoint `POST /api/agronomy/calagem` implementa rigorosamente a fórmula de elevação da saturação por bases: $NC = \frac{(V_2 - V_1) \times T}{PRNT}$, onde $T$ é a CTC a pH 7 e a meta $V_2 = 60\%$ (padrão café conilon e arábica). O simulador de adubação `POST /api/agronomy/adubacao` calcula a demanda de N, $P_2O_5$ e $K_2O$ balizada na expectativa de sacas beneficiadas/ha com cronograma de 4 parcelas nos períodos críticos das chuvas (outubro a março).
- **Previsão Hiperlocal & Janelas Operacionais (Open-Meteo)**: O endpoint `GET /api/weather/forecast` utiliza as coordenadas geográficas da fazenda do produtor (`lat, lng`) com fallback para o polo de Cachoeiro de Itapemirim (-20.8489, -41.1128). Além de dados climáticos brutos, avalia janelas agronômicas determinísticas: condição de pulverização (vento entre 3 e 10 km/h sem chuva iminente) e alerta preventivo de recolhimento de café no terreiro para proteção da qualidade sensorial.
- **Menu Superior Responsivo & Agrupamento Tático**: Para prevenir quebras de layout em telas de smartphones ou tablets no modo retrato, os links de navegação são agrupados em dropdowns semânticos (`Manejo & Safras`, `Finanças & Vendas`, `Inteligência & Fiscal`) com menu lateral off-canvas (hamburger) para resoluções mobile (`max-w-7xl` com drawer responsivo).
- **Recriação Resiliente de Tabelas em Migrations SQLite**: Migrations que recriam tabelas (`CREATE TABLE ..._new` seguido de `INSERT INTO ... SELECT`, `DROP TABLE` e `RENAME TO`) DEVEM verificar previamente a existência da tabela original com `m.has_table("...")`. Isso evita falhas de boot como `no such table` em novos deployments limpos ou reinicializações após interrupção parcial de transação.
- **Deploy em Produção GCP com Caddy & Let's Encrypt**:
  - A stack de produção do SaaS utiliza `docker-compose.saas.yml` (projeto `safracafe-saas`) com dois serviços: `caddy` (reverse proxy com SSL/TLS automático ACME) e `safracafe` (binário compilado em release sob `debian:trixie-slim`). Ver **"Arquitetura Sovereign com Dois Stacks Docker Isolados"** acima para a separação completa SaaS x Mail+Web.
  - O runtime do container deve casar com a versão do GLIBC (`trixie-slim` para `GLIBC_2.39+`).
  - Subdomínio primário oficial: `https://safracafe.ronaldohomeserver.com` (com `https://cafe.ronaldohomeserver.com` mantido como alias no Caddy).
  - O Caddyfile roteia ambas as entradas diretamente para a porta interna 8080 do container backend.
- **JWT_SECRET e Codificação Base64 Padronizada**: A crate `jsonwebtoken` utilizada pelo Loco exige que o segredo JWT possua padding Base64 estritamente válido ou comprimento alinhado com chave criptográfica válida (sem offsets quebrados como `InvalidPadding`). NUNCA commite o segredo real de produção no repositório; injete-o estritamente via variável de ambiente `JWT_SECRET` (arquivo `.env` na VM não versionado ou secrets manager).
- **Configuração Explícita de `auth.jwt.location`**: Por padrão, o Loco busca tokens JWT no header `Authorization: Bearer <token>`. Para suportar autenticação baseada em sessão web com cookies (`auth_token`) de forma resiliente tanto para SPAs quanto para Server-Side Rendering / HTMX, configure explicitamente `location: [from: Bearer, from: Cookie, name: auth_token]` nos arquivos de ambiente YAML (`production.yaml`, `development.yaml`, `test.yaml`).
- **Ocultação de Navbar em Páginas de Autenticação**: Nas rotas públicas de login e registro (`/login` e `/register`), os menus superior (`#main-nav-bar`) e inferior mobile (`#mobile-bottom-bar`) devem ser ocultados para evitar que requisições antecipadas a endpoints autenticados gerem erros de `401 Unauthorized` antes do login do usuário.
- **Janela Agrometeorológica Contextual (Vento x Pulverização x Terreiro)**: No cafeeiro, a rajada máxima diária no ES costuma atingir 12-18 km/h nas horas mais quentes da tarde, enquanto a manhã permanece calma (3-10 km/h). Para evitar falsos alertas generalizados ("Atenção Pulverização"), o sistema distingue: (1) `🌧️ Não Aplicar (Chuva Prevista)` quando precipitação > 2mm ou prob > 50%; (2) `💨 Vento Forte (Risco Deriva)` se rajada > 18 km/h; (3) `🌅 Aplicar Cedo (Vento à Tarde)` se vento entre 11-18 km/h sem chuva; e (4) `🌱 Janela Ideal o Dia Todo` se vento <= 10 km/h e tempo seco.
- **Layout de Cotações em Comercialização**: Cards de preços em `/sales` utilizam orientação vertical em coluna (`flex-col`) para evitar sobreposições tipográficas entre o valor grande da saca e os metadados de localização e data (`📍 Cidade/UF • DD/MM/AAAA`).
- **Padronização Universal de Datas em pt-BR (`DD/MM/AAAA`)**: O banco de dados (SQLite/Sea-ORM) armazena datas no formato ISO (`YYYY-MM-DD`). No entanto, toda a camada de visualização do produtor (Dashboard, Cotações, Gráficos Chart.js, Histórico de Vendas, Custos e Panha) DEVE exibir estritamente no padrão brasileiro `DD/MM/AAAA`. Um helper global (`window.formatarDataBR`) fica registrado no cabeçalho de `base.html` e responde ativamente a re-renderizações HTMX (`htmx:load`), garantindo que tanto renderizações dinâmicas via Fetch/JSON quanto estáticas Tera permaneçam no formato local correto sem exibir datas em padrão americano.
- **Compilação Rust Release em VMs Compartilhadas (e2-small / Cold Build)**: O primeiro build release (`cargo build --release`) com o ecossistema completo do Loco.rs, Sea-ORM e Axum em instâncias com 2 vCPUs compartilhadas (`e2-small`) consome aproximadamente 45 a 55 minutos devido ao afunilamento de paralelismo na otimização de máquina (LTO, inlining e dezenas de crates de criptografia). NUNCA prometa tempos curtos (<15 min) para compilações do zero em máquinas burstable.
- **Proibição Estrita de GitHub Actions / CI de Terceiros**: É terminantemente PROIBIDO o uso de GitHub Actions ou qualquer serviço de CI/CD de terceiros neste projeto. Todo o controle de build, entrega e deploy deve permanecer estritamente soberano e sob controle direto do operador (via ambiente local do desenvolvedor ou build direto no próprio servidor), sem delegação de pipeline a agentes externos.
- **Padrão Mandatório de Deploy Soberano (Build Local + Docker Stream)**: Para evitar o gargalo de compilação release do Rust na VM limitada (`e2-small`), builds de atualização NUNCA devem ser compilados do zero dentro do servidor GCP. A imagem de produção DEVE ser construída no ambiente local do desenvolvedor (ou estação dedicada com múltiplos núcleos) e transferida soberanamente via stream compactado para o host: `docker buildx build --platform linux/amd64 -t safracafe:latest . && docker save safracafe:latest | gzip -9 | ssh homeserver "docker load"`. A CPU da VM deve ser preservada exclusivamente para o runtime de produção.
- **Proibição Estrita de Quebra de Frontend por Scanners Sintéticos (Tailwind CDN x CSP)**: É terminantemente PROIBIDO remover diretivas permissivas de CSP (`'unsafe-inline'` / `'unsafe-eval'`) enquanto o frontend depender de compiladores JIT dinâmicos em tempo de execução como `cdn.tailwindcss.com`. O Tailwind CDN injeta regras `<style>` programaticamente via JavaScript no DOM; bloquear `'unsafe-inline'` ou `'unsafe-eval'` no CSP destrói a injeção do framework e quebra 100% da folha de estilos do SaaS. NUNCA sacrifique a integridade visual e a usabilidade do usuário real em prol de pontuação teórica em scanners automatizados (Mozilla Observatory, etc.). Qualquer transição de CSP estrito exige compilação prévia de CSS estático offline (Tailwind CLI), validada visualmente antes de qualquer subida.
- **Fila de Aprovação de Produtores (Beta Fechado) & Roles Ofuscadas**: O cadastro de produtores não concede acesso imediato ao sistema. Novos usuários são criados com status pendente (`s_7a3d1e5`). Qualquer tentativa de login antes da liberação manual é rejeitada no backend com `400 Bad Request` informando análise cadastral, sem emissão de JWT. Para mitigar o impacto de vazamentos de banco, roles e status são estritamente ofuscados com identificadores opacos (`r_9f83a1b` para Master/Admin, `r_4c7e2d9` para Produtor; `s_7a3d1e5` para Pendente, `s_2b91c7a` para Aprovado, `s_8d4f0c3` para Rejeitado).
- **Honeypot em `/admin` e Painel Administrativo em `/coffee`**: A rota convencional `/admin` (e sub-rotas `/admin/*`) opera como um Honeypot ativo que redireciona scanners e atacantes para o clássico Rick Roll (*"Never Gonna Give You Up"* no YouTube) com status HTTP 307. O painel de gestão soberana reside exclusivamente em `/coffee`.
- **2FA Obrigatório com Microsoft Authenticator (TOTP RFC 6238)**: O acesso administrativo `/coffee` exige dupla autenticação em dois passos: validação de credenciais mestre seguida de código dinâmico de 6 dígitos gerado via aplicativo Microsoft Authenticator (ou compatível com padrão TOTP RFC 6238). O segredo é emitido via QR Code na primeira ativação e o TOTP é desafiado a cada nova sessão administrativa.
- **Central de Comando Soberana em `/coffee` & Pavimentação SaaS**:
  - O painel administrativo agrega indicadores macroeconômicos do censo cafeeiro regional em tempo real (área total mapeada em ha, volume colhido em sacas de 60kg, sacas comercializadas no ecossistema e receita bruta transacionada em R$).
  - Provê barômetro das cotações ativas no ES (Conilon Tipo 7/8 Cachoeiro x Arábica Tipo 6 Caparaó) com botão para forçar sincronização imediata.
  - Provê auditoria de segurança anti-brute force em tempo real (exibição de falhas de senha consecutivas e botão de desbloqueio manual de contas).
  - Pavimenta o modelo comercial SaaS com colunas na tabela `users` (`subscription_plan`, `subscription_status`, `subscription_period`, `subscription_expires_at`, `customer_external_id`) permitindo upgrade/downgrade instantâneo de planos (Trial Gratuito, Safra Pro e Cooperativa/Enterprise).
  - O painel reside no mesmo binário monolítico com overhead e consumo de recursos ociosos estritamente zero, eliminando containers e bancos duplicados.
- **Ciclo de Vida de Sessão Administrativa Padrão OWASP / NIST (`/coffee`)**:
  - **Idle Timeout (Inatividade)**: 30 minutos (1800s) baseado na coluna `last_activity_at`. Requisições inativas além desse limite são deslogadas no backend com redirecionamento para o login.
  - **Absolute Lifetime**: 2 horas (7200s). Nenhuma sessão administrativa pode exceder 2 horas, mesmo ativa, exigindo novo código 2FA do Microsoft Authenticator.
  - **Janela de Desafio TOTP**: 2 minutos (120s) com token efêmero no cookie `coffee_2fa_pending`.
- **Arquitetura de Rede do Stalwart Mail Server & Proxy Reverso (Caddy)**:
  - O Stalwart em modo de produção escuta sua interface web (WebUI / Admin) na porta **`443`** com TLS (certificado interno).
  - Devido à política de segurança de rede do Stalwart configurada durante o setup inicial (que rejeita conexões de IPs de containers vizinhos na bridge Docker por falta de Proxy Protocol), a integração limpa e soberana com o Caddy é feita mapeando a porta HTTPS do Stalwart no host (`"8443:443"`) e configurando o Caddy com `reverse_proxy https://172.18.0.1:8443 { transport http { tls_insecure_skip_verify } }`. A requisição chega ao Stalwart através do Gateway da rede (`172.18.0.1`), que é a origem confiável reconhecida pelo servidor, retornando **HTTP 200 OK** sem necessidade de intermediários ou túneis locais.






## Infraestrutura em Produção (GCP, DNS, Caddy & Operações)

### 1. Arquitetura de Nuvem (Google Cloud Platform)
- **Instância de Computação (Compute Engine)**: `homeserver` (Clean Debian 12 Minimal Headless - sem GUI)
- **Tipo de Máquina**: `e2-small` (2 vCPUs compartilhadas, 2 GB RAM, 30 GB SSD - Downsized de e2-standard-4 de 16GB eliminando desperdício e evitando esgotamento prematuro de créditos GCP)
- **Zona**: `southamerica-east1-a` (São Paulo, Brasil)
- **IP Externo Estático Reservado**: `35.199.88.67` (`homeserver-static-ip`)
- **Diretório da Aplicação na VM**: `/home/ronal/SafraCafe`
- **Ambiente de Execução**: Host Linux rodando Docker Engine & Docker Compose v2.
- **Rotina de Backup Atômico do Banco (SQLite WAL)**:
  - Script autônomo `/home/ronal/SafraCafe/scripts/backup_db.sh` executando `.backup` online via sqlite3 com compressão `gzip -9` e retenção de 14 dias em `/home/ronal/backups/safracafe`.
  - Agendado via cron/systemd-timer diário às 03:00 da manhã.
- **Política de Rotação de Logs do Docker (Prevenção de Esgotamento de Disco)**:
  - Configurado `/etc/docker/daemon.json` com `log-driver: json-file` limitado estritamente a `max-size: 50m` e `max-file: 3`. Previne que containers em loop de log ou falhas esgotem os 30GB de SSD da VM (`No space left on device`).

### 2. Zona de DNS & Borda de Segurança (Google Cloud DNS + Cloudflare CDN)
- **Registrador Oficial**: Google Cloud Domains (`ronaldohomeserver.com`)
- **Provedor de DNS Autoritativo**: Google Cloud DNS (`ronaldohomeserver-zone`) + Cloudflare espelhado
- **Name Servers (NS) do Google Cloud**:
  - `ns-cloud-a1.googledomains.com.`
  - `ns-cloud-a2.googledomains.com.`
  - `ns-cloud-a3.googledomains.com.`
  - `ns-cloud-a4.googledomains.com.`
- **Registros DNS Tipo A Configurados no Google Cloud DNS e Cloudflare**:
  - `safracafe.ronaldohomeserver.com.` -> `35.199.88.67` (Subdomínio Primário Oficial)
  - `cafe.ronaldohomeserver.com.` -> `35.199.88.67` (Subdomínio Legado / Alias)
  - `webmail.ronaldohomeserver.com.` -> `35.199.88.67` (Webmail Roundcube)
  - `mailadmin.ronaldohomeserver.com.` -> `35.199.88.67` (Painel de Gestão Stalwart Mail)
  - `mail.ronaldohomeserver.com.` -> `35.199.88.67` (IMAP/SMTP Direto)
- **Registros de Correio DNS**:
  - `MX`: `mail.ronaldohomeserver.com` (Prioridade 10)
  - `TXT (SPF)`: `"v=spf1 ip4:35.199.88.67 include:_spf.google.com ~all"`
- **Stack Soberana de Correio Eletrônico (Docker Compose)**:
  - **Roundcube Webmail (`roundcube/roundcubemail:latest`)**: Interface de webmail corporativa acessível em `https://webmail.ronaldohomeserver.com`, integrada internamente ao Stalwart via IMAP/SMTP local.
  - **Stalwart Mail Server (`stalwartlabs/stalwart:latest`)**: Servidor de correio tudo-em-um ultraleve em Rust. Gerencia armazenamento local de caixas postais, autenticação e suporte a clientes desktop/mobile (Apple Mail, Thunderbird) via portas seguras TLS.
  - **Regra de Firewall GCP (`allow-mail-ports`)**: Permite portas `25` (SMTP Inbound), `587` (Submission TLS), `465` (SMTPS), `993` (IMAPS) e `4110` (Console Stalwart).
- **Políticas de Criptografia Cloudflare**:
  - **Modo SSL/TLS**: `Full` (criptografia ponta a ponta entre Cloudflare e Caddy).
  - **Always Use HTTPS**: Ativado (redirecionamento automático 301 no edge).
  - **Versão Mínima TLS**: `TLS 1.2`.

### 3. Roteador de Borda & Proxy Reverso (Caddy)
- **Container**: `caddy:2-alpine` declarado em `docker-compose.saas.yml` (projeto `safracafe-saas`, container `safracafe-saas-caddy-1`). Existe um SEGUNDO Caddy independente (`caddy-mail`, projeto `safracafe-mail`) para os domínios de e-mail — ver **"Arquitetura Sovereign com Dois Stacks Docker Isolados"**.
- **Portas Expostas**: `80` (HTTP) e `443` (HTTPS/QUIC) — exclusivas do SaaS.
- **Certificados SSL/TLS**: Gestão 100% automática via protocolo ACME (**Let's Encrypt / ZeroSSL**) para `safracafe.ronaldohomeserver.com` e `cafe.ronaldohomeserver.com`.
- **Regras do Caddyfile**:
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
- **Comunicação de Rede**: O Caddy encaminha as requisições autenticadas/HTTPS para o container interno `safracafe` na porta `8080` com compressão dinâmica `zstd` e `gzip`.

### 4. Container da Aplicação (`safracafe`)
- **Build Multi-Stage**:
  - `rust:1.85-slim-trixie` para compilação estática release do binário `safracafe-cli`.
  - `debian:trixie-slim` para a imagem runtime de entrega, minimizando a superfície de ataque e garantindo compatibilidade com GLIBC 2.39+.
- **Hardening de Segurança**: Execução com usuário sem privilégios `appuser:safracafe` (UID/GID 10001), eliminando risco de container escape para root.
- **Persistência de Dados**: Volume nomeado `app_data` mapeado em `/usr/app/data`, persistindo o banco SQLite `safracafe_production.sqlite`.
- **Variáveis de Ambiente Ativas (`docker-compose.saas.yml`)**:
  - `LOCO_ENV=production`
  - `PORT=8080`
  - `BINDING=0.0.0.0`
  - `HOST=https://safracafe.ronaldohomeserver.com`
  - `CORS_ALLOWED_ORIGIN=https://safracafe.ronaldohomeserver.com`
  - `DATABASE_URL=sqlite:///usr/app/data/safracafe_production.sqlite?mode=rwc`
  - `JWT_SECRET=${JWT_SECRET}` (Injetado via `.env` seguro no servidor)
  - `DB_AUTO_MIGRATE=true`

### 5. Procedimentos Operacionais via Terminal (CLI)
**Importante**: `/home/ronal/SafraCafe` no servidor NÃO é um repositório git (foi deployado por cópia direta de arquivos, não clone) — `git pull` lá dentro falha com `fatal: not a git repository`. Arquivos alterados localmente precisam ser copiados via `scp` e depois movidos com `sudo cp`/`sudo chown ronaldo:ronaldo` para dentro de `/home/ronal/SafraCafe`. SSH usa OS Login permanente (usuário `segadreammilestone_gmail_com`, chave `C:\Users\ronal\.ssh\google_compute_engine`), não a chave antiga `ronal`/`ronaldo`.

Para atualizar o ambiente produtivo a partir da máquina local:
```powershell
# 1. Inspeção de containers em execução (ambos os stacks)
& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" compute ssh homeserver --zone=southamerica-east1-a --command="sudo docker ps --format 'table {{.Names}}\t{{.Status}}'"

# 2. Consulta de logs em tempo real do SaaS
& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" compute ssh homeserver --zone=southamerica-east1-a --command="sudo docker logs --tail 50 -f safracafe-saas-safracafe-1"

# 3. Reiniciar apenas o stack do SaaS (sem afetar e-mail), reaproveitando a imagem ja compilada — NUNCA use --build aqui (dispara rebuild Rust completo de 45-55min)
& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" compute ssh homeserver --zone=southamerica-east1-a --command="cd /home/ronal/SafraCafe && sudo docker compose -f docker-compose.saas.yml up -d"

# 4. Reiniciar apenas o stack de e-mail/web (sem afetar o SaaS)
& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" compute ssh homeserver --zone=southamerica-east1-a --command="cd /home/ronal/SafraCafe && sudo docker compose -f docker-compose.mail.yml up -d"
```

Para deploy de uma nova versão do binário (mudança de código Rust), seguir o **Padrão Mandatório de Deploy Soberano** documentado abaixo (build local + `docker save | ssh`), nunca `build: .` direto na VM.
