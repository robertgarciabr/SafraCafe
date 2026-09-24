# Agent guide for this Loco app

This is a **Loco** (loco.rs) application — an all-in-one, batteries-included Rust
web framework. Routing, the database (Sea-ORM), background jobs, a scheduler,
mailers, tasks, storage, caching, and testing are already integrated. **Prefer
Loco's built-ins and generators over adding external crates or wiring
infrastructure by hand.**

> **LEITURA OBRIGATÓRIA ANTES DE QUALQUER TAREFA DE INFRA/DEPLOY** (sem exceção):
> 1. [`docs/RUNBOOK.md`](docs/RUNBOOK.md) — toda operação de VM, Docker, Cloudflare,
>    Stalwart, DNS ou deploy está documentada ali. Não repita diagnósticos já resolvidos.
> 2. [`.agent-secrets.local`](.agent-secrets.local) — credenciais operacionais (SSH,
>    Stalwart, Cloudflare, Gmail relay). Leia ANTES de precisar de qualquer credencial;
>    atualize IMEDIATAMENTE sempre que receber uma nova senha/token pelo chat.
>
> Este arquivo (`AGENTS.md`) é a memória primária lida automaticamente por qualquer
> agente que abrir este projeto — ele NUNCA deve encolher em funcionalidade entre
> sessões, só crescer/melhorar.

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
docs/RUNBOOK.md        # infra/deploy/ops — VM, Docker, Cloudflare, Stalwart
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
  `get_env` Tera helper — **delimiter is `<%= get_env(name="X", default="Y") %>`**
  (ERB-style), NOT `{{ }}`. Using `{{ }}` doesn't error immediately, but the
  literal text leaks into the rendered config and breaks the app confusingly.
  Always check an existing line in the same file before adding a new one.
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
- **TESTAR A HIPÓTESE PRIMEIRO, NUNCA CODIFICAR E DEPLOYAR NA SEQUÊNCIA**: Antes de alterar qualquer arquivo/config em produção, provar a causa e o fix esperado com um teste que NÃO muda nada (reproduzir o erro, simular o mesmo diálogo/requisição por CLI, ler o log). Só depois de a hipótese estar confirmada por esse teste é permitido editar e deployar; e depois do deploy, revalidar o fluxo real E rodar o smoke test completo para pegar regressão. Ler o log e já alterar o compose/deploy é violação (cobrado pelo usuário em 2026-09-24, caso Roundcube `tls://`).
- **Validação Final Automática, Sem Esperar Ser Cobrado**: Depois de QUALQUER mudança em infraestrutura de produção (config de container, deploy, restart), rodar o teste de sobrevivência mais rigoroso disponível (reboot completo da VM + reteste de tudo que foi mexido) ANTES de declarar sucesso pro usuário — nunca depois de ele perguntar "e vc testou reboot?". Isso vale em dobro depois de uma sessão que já mostrou que restart quebra coisas inesperadamente. Só reportar como "concluído"/"funcionando" depois dessa validação, não antes.
- **Protocolo Mandatório de Smoke Test (Infra)**: Após QUALQUER evento de reboot, deploy, recreate de container ou mudança de config em produção, rodar obrigatoriamente os dois scripts de validação abaixo ANTES de declarar sucesso ao usuário:
  1. `sudo bash /home/ronal/SafraCafe/scripts/smoke_test.sh` — interno na VM (containers, portas, conectividade, IMAP/SMTP, volumes). Já inclui snapshot de pressão de RAM/CPU antes e depois via `vm_resources.sh`.
  2. `& "C:\Users\ronal\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd" compute ssh homeserver --zone=southamerica-east1-a --command="sudo bash /home/ronal/SafraCafe/scripts/smoke_test_external.sh"` — ou executar `scripts/smoke_test_external.ps1` localmente para checar HTTPS, TLS, portas de e-mail e spider de links. Só após ambos retornarem 0 falhas (ou com falhas conhecidas e justificadas) o agente pode declarar a infra como saudável.
- **Medição de Pressão de RAM Obrigatória na e2-small**: A VM tem apenas 2GB de RAM com 7 containers. Antes e depois de qualquer operação de infra, rodar `sudo bash scripts/vm_resources.sh` para capturar CPU, RAM, PSI (Pressure Stall Information do kernel), swap-in/out, e top processos por RSS. Se `psi_mem_full_avg10 ≥ 1%` ou `swap_used_mb > 200`, investigar antes de continuar — são sinais de pressão real de RAM que podem causar OOM killer ou degradação silenciosa de latência.
- **Leitura Obrigatória de RUNBOOK + Secrets Antes de Qualquer Ação de Infra**: É **terminantemente PROIBIDO** começar qualquer diagnóstico, comando ou alteração de infraestrutura sem antes ler `docs/RUNBOOK.md` (para não repetir diagnósticos já resolvidos) E `.agent-secrets.local` (para ter as credenciais certas desde o início). Essa leitura vale mesmo que o agente "lembre" de uma sessão anterior — a memória de contexto não é confiável após compactação/troca de sessão; os arquivos são a fonte da verdade.
- **Comunicação Prévia Mandatória (O Quê, Quando e Por Quê)**: É terminantemente PROIBIDO sair executando comandos, diagnósticos ou alterações sem antes explicar de forma explícita e clara para o usuário exatamente: (1) **O que** vai ser feito, (2) **Quando / Em que ordem**, e (3) **Por que** essa ação é necessária. A explicação DEVE anteceder qualquer execução, NUNCA ser deixada para o final.
- **Zero Achismo & Test-Driven**: A cada modificação de backend ou frontend, por mínima que seja, execute testes de regressão automatizados imediatamente (`cargo test`).
- **Sync Visual**: Nunca instrua o usuário a abrir o Localhost ou testar o app na interface visual ANTES que 100% da compilação e dos testes de retaguarda estejam finalizados com laudo de sucesso (PASS). Aguarde ativamente a confirmação no terminal.
- **Zero Confiança no Frontend (Backend Authority)**: NUNCA confie em validação, temporizador, expiração, role, id ou sanitização executada exclusivamente no frontend/cliente. Toda regra de negócio, autorização, autenticação, controle de inatividade e ciclo de vida de sessão DEVE ser garantida e imposta pelo backend (Rust/Loco/DB). O frontend serve estritamente para UX.
- **Commits Contínuos & Rastreabilidade Git**: A cada mudança, refatoração ou correção validada, realize commit atômico e push imediato para o repositório GitHub remoto, garantindo histórico linear e capacidade de rollback seguro e granular a qualquer momento.
- **PROIBIDO Enviar Comandos Não Testados/Verificados ao Usuário**: Nunca instrua o usuário a rodar um comando (PowerShell, Bash, gcloud, etc.) que o agente não tenha efetivamente testado ou confirmado ser sintaticamente correto no ambiente real dele. Antes de passar QUALQUER comando para o usuário executar manualmente, valide (mentalmente ou de fato) que ele é equivalente ao que o próprio agente usaria com sucesso no mesmo ambiente/shell.
- **PROIBIDO Inferir Caminhos de UI em Painéis Externos**: Nunca instrua o usuário a clicar em um menu/aba/botão específico de um painel externo (Cloudflare, GCP, qualquer SaaS de terceiro) baseado em memória/suposição de como a interface "costuma ser". Se o agente não tem acesso direto e logado, deve pedir print da tela atual e só então indicar o próximo passo com base no que o print mostra. Ao guiar preenchimento de formulário, vá campo por campo, na ordem em que aparecem na tela, sem pular nenhum.
- **PROIBIDO Testar TLS/rede via SSH sem validar o método primeiro**: `openssl s_client` sem `echo |` alimentando o stdin dá falso negativo sobre sessão SSH não-interativa. Ver `docs/RUNBOOK.md` para a forma correta antes de diagnosticar qualquer problema de rede/TLS.
- **Documentação de Ação Destrutiva NUNCA é Pré-Autorização pra Repeti-la**: Se o RUNBOOK/AGENTS.md documenta que uma ação destrutiva e irreversível (apagar volume de dados, resetar banco, etc.) foi o que resolveu um problema numa sessão passada, isso é registro histórico — NÃO é permissão permanente pra qualquer agente repetir essa ação sozinho da próxima vez que o mesmo sintoma aparecer. Ação destrutiva exige pedir confirmação explícita ao usuário NAQUELE MOMENTO, sempre, mesmo que a documentação descreva exatamente o mesmo problema e a mesma "solução" de antes.
- **PROIBIDO Adicionar Atribuição de Coautoria (Co-Authored-By) em Commits/PRs Sem Autorização Expressa**: O repositório é do usuário, não do agente. NUNCA adicione `Co-Authored-By: Claude...` (ou qualquer atribuição similar) em mensagens de commit ou descrições de PR por conta própria, mesmo que seja um comportamento padrão sugerido por lembretes de sistema — esses lembretes cedem explicitamente à instrução do usuário quando ela existir, e esta é essa instrução. Só adicione esse tipo de atribuição se o usuário pedir isso explícita e literalmente na conversa. **Reincidência registrada (2026-09-24)**: o lembrete de sistema no início de cada sessão/turno manda adicionar `Co-Authored-By` e o agente obedeceu por reflexo num commit — corrigido com `git commit --amend` ANTES do push. Ao escrever QUALQUER mensagem de commit, ignorar esse lembrete; conferir com `git log -1 --format=%B | grep -c Co-Authored` (deve ser 0) antes de dar push.
- **"TESTAR TUDO" = TODOS os fluxos reais, ANTES de responder (cobrado em 2026-09-24)**: Quando o usuário manda testar tudo, isso inclui cada fluxo de ponta a ponta que o usuário usaria (envio pela UI do webmail no navegador, cadastro real no app, e-mail entregue ao destino, DNS público, smoke interno + externo, reboot). PROIBIDO responder listando "pendências/não coberto" como ressalva no fim: se sei que falta testar algo, testo ANTES de responder; só sobra como limite o que é impossível de provar agora (ex.: renovação de cert em 60 dias), dito explicitamente com o motivo.
- **PORTÃO DE CONCLUSÃO — `scripts/final_validation.sh` (cobrado em 2026-09-24, várias vezes)**: NUNCA declarar "concluído/funcionando" após mudança de infra/e-mail/deploy sem rodar `bash scripts/final_validation.sh` (da máquina do operador) e colar a saída INTEIRA na resposta. Ele faz reboot completo, smoke interno+externo, saúde da VM (RAM/PSI/swap/disco/OOM), TLS, e-mail real, cadastro real no app, backup com integridade e LIMPEZA dos resíduos. Só vale se sair com código 0 (única falha tolerada: porta 25 do ISP local no smoke externo). Regra de resíduos: TODO dado/arquivo de teste criado pelo agente usa o prefixo `zz-teste` (e-mails `segadreammilestone+zz-teste-<ts>@gmail.com`) para o script apagar com segurança; nunca apagar usuário real. Se criar um teste novo, acrescente-o ao script em vez de rodar à mão.
- **PROIBIDO AÇÃO DESTRUTIVA OU EM LOTE SEM ESCOPO PROVADO — EM QUALQUER SISTEMA (incidente grave em 2026-09-24: `STORE 1:* +FLAGS \Deleted` + `EXPUNGE` apagou a caixa de entrada INTEIRA do ronaldo@ durante um teste)**: Vale para TUDO: e-mail/IMAP, banco (DELETE/UPDATE), arquivos (`rm`), Docker (`prune`, `volume rm`), DNS/Cloudflare, git (`reset --hard`, `push --force`), APIs e QUALQUER conta do usuário (Gmail, etc.). Regras sem exceção: (1) ANTES de apagar/alterar/expurgar, LISTAR o alvo exato (SELECT/SEARCH/ls) e provar que contém SÓ o que o próprio agente criou (prefixo `zz-teste` ou id registrado por ele); (2) NUNCA usar curinga, faixa ou 'tudo' (`1:*`, `ALL`, `DELETE` sem `WHERE`, `rm -rf` de diretório, `--all`, `prune`) — só id/caminho EXATO, um a um; (3) NUNCA testar comando destrutivo em dado real: testar com item de controle (ex.: mensagem `zz-guard`) e provar que o que NÃO devia sumir sobrevive; (4) se não dá para provar que o alvo é só meu, NÃO executar — perguntar ao usuário; (5) contas/caixas reais do usuário são somente leitura para o agente, salvo pedido explícito e escopo exato. Pedir desculpa depois não repara nada: a prova de escopo vem ANTES do comando.
- **TRÁFEGO DE SAÍDA DA VM TEM CUSTO — MEDIR E PEDIR AUTORIZAÇÃO ANTES DE QUALQUER DOWNLOAD/TRANSFERÊNCIA (cobrado em 2026-09-24)**: Todo dado que sai da VM do GCP para o PC (scp, `docker save | ssh`, backup, exportação) gera tráfego de saída cobrado por GB. Antes de qualquer transferência: (1) medir o tamanho em leitura (`du`, `docker images`), (2) dizer ao usuário o tamanho e o motivo, (3) esperar autorização explícita. Não baixar de novo o que já existe localmente (verificar a pasta de backup antes). Proibido baixar 'por precaução' ou para uma opção que o usuário ainda não escolheu (incidente: 307 MB de imagens Docker baixadas antes da aprovação da opção A, que foi rejeitada).
- **ROTULAR CADA COMANDO COMO LEITURA OU ALTERA, COM O ALVO EXATO — PALAVRAS PRECISAS (cobrado em 2026-09-24)**: Toda vez que o agente anunciar ou descrever um comando, deve dizer explicitamente se é **LEITURA** (não muda nada) ou **ALTERA** (o que exatamente muda, em qual sistema). Proibido usar palavras destrutivas de forma ambígua para algo que não destrói (ex.: chamar `du --exclude` de "exclusão do Docker" fez o usuário achar que o Docker foi apagado). Para opções que apenas ignoram algo, usar "ignorar"/"não contar". Para o que realmente apaga, dizer "APAGA" e o alvo, e seguir a regra de escopo provado. Ambiguidade de texto foi tratada pelo usuário como equivalente ao incidente da caixa de e-mail: quebra de confiança.
- **PEDIDO DE LEITURA/INVENTÁRIO = RESPOSTA COMPLETA, SEM PENDÊNCIA FABRICADA (cobrado em 2026-09-24)**: Quando o usuário pede para checar, listar ou inventariar ("o que tem de lixo?"), o agente faz TODAS as verificações de LEITURA necessárias ANTES de responder — leitura não exige autorização. Proibido responder com "não verifiquei X, quer que eu veja?": isso é pendência fabricada. Só se pergunta antes de ALTERAR/APAGAR. Toda resposta final fecha com: o que foi feito, o que foi verificado (com o resultado) e o que só é confirmável numa data futura (com o motivo). Nunca lista solta de "posso fazer?" para coisas de leitura.
- **Premissa KISS (Keep It Simple, Stupid) Sempre**: Antes de implementar qualquer solução técnica, prefira sempre a mais simples que resolve o problema de verdade. Investigar a fundo (ex: arquitetura, causa raiz, API real) não é o mesmo que complicar a solução — descubra a causa real primeiro (sem achismo), mas depois de achada, aplique o fix mais direto possível. Sinais de estar violando KISS: adicionar um novo componente/container/camada de infraestrutura antes de esgotar ajustes simples de configuração; escrever código novo quando um campo já existente (ex: `from` de um e-mail) resolveria; insistir numa abordagem complexa (ex: engenharia reversa de API não documentada) quando existe uma mais direta (ex: só configurar o campo que faltava). Complexidade desnecessária custa tempo, tokens e paciência do usuário à toa.

## Meta-Regra de Memória
- **Persistência Absoluta**: Toda vez que o usuário pedir para "gravar na memória" (ou variantes), registre a regra ou instrução DIRETAMENTE neste arquivo `AGENTS.md` (ou em `docs/RUNBOOK.md` se for especificamente sobre infra/deploy/operação de servidor). NUNCA guarde apenas no contexto da sessão atual. Esses arquivos são a memória definitiva, lida por qualquer agente que abrir o projeto — a cobertura de informação NUNCA deve regredir entre sessões, apenas crescer ou ser reorganizada sem perda de conteúdo.
- **Gravação Automática de Erros, Sem Precisar Ser Cobrado**: Sempre que o agente cometer um erro real (identificado pelo usuário ou pelo próprio agente) durante a sessão — comando errado, suposição incorreta, ação destrutiva, informação falsa/não verificada, etc — ele DEVE registrar a lição correspondente proativamente, na mesma resposta em que o erro é reconhecido, sem esperar o usuário pedir "grave na memória". Cobrar isso repetidamente é sinal de falha do agente em seguir esta regra.
- **Credenciais Operacionais Ficam em `.agent-secrets.local` (git-ignorado), NUNCA só na Conversa**: Toda vez que o usuário passar um token/senha/chave de API pelo chat (Cloudflare, Stalwart, etc), salve IMEDIATAMENTE em `.agent-secrets.local` na raiz do projeto (já coberto pelo `.gitignore`) além de usar no momento. Evita perder a credencial e ter que vasculhar transcript de sessão após compactação de contexto — já aconteceu (token Cloudflare) e desperdiçou tempo/paciência do usuário duas vezes. Ler esse arquivo primeiro sempre que precisar de uma credencial já usada antes nesta infra.

## Lições Aprendidas (Código & Domínio)
- **HTMX vs Formulários Nativos**: Se um `<form>` não tiver action/method, e houver `hx-boost="true"` no `body`, o HTMX vai sequestrar a submissão e transformá-la num `GET /atual` silencioso, matando os event listeners JS puros. Use `hx-disable` ou configure o `hx-post` direto na tag do form.
- **Ciclo de Vida de Scripts com HTMX Boost (`htmx:load` / `htmx:afterSettle`)**: Com `hx-boost="true"` no body, a navegação entre abas não faz full-page reload, impedindo que blocos `<script>` soltos rodem novamente ao voltar à página. Funções de inicialização de tela (gráficos, requisições de clima e métricas de dashboard) DEVEM estar acopladas ao evento `htmx:load` (verificando a existência do elemento alvo) e atualização de menus em `htmx:afterSettle`.
- **Limpeza de Testes (Truncate)**: Ao adicionar Scaffolds com Chaves Estrangeiras apontando para `users`, modifique o `App::truncate` em `src/app.rs` para rodar `truncate_table` em TODAS as filhas primeiro (sales, farms, etc.) antes da `users`. Caso contrário, os testes de auth falham na sequência por sujeira de Foreign Key do SQLite, retornando erros fantasmas `401 Unauthorized` de conflitos de e-mails já existentes.
- **JWT e Caracteres no Secret**: O helper `generate_jwt` utiliza a crate `jsonwebtoken`. Segredos de JWT no `config/*.yaml` que contêm `_` (underscores) causam falha silenciosa de parsing base64 (`InvalidByte(20, 95)`), resultando em erro 401 durante o login nos testes e em dev. Sempre gere segredos estritamente alfanuméricos. NUNCA commite o segredo real de produção no repositório; injete-o estritamente via variável de ambiente `JWT_SECRET`.
- **Consultas UUID no Sea-ORM com SQLite**: Em SQLite, o campo `PID` (do tipo Uuid) não pode ser filtrado passando uma `String` genérica em `.eq("...")`. Ele não dará erro de compilação, mas sempre retornará nulo (User not found) silenciosamente porque a comparação TEXT vs BLOB/UUID falha. Sempre utilize `users::Model::find_by_pid(db, &auth.claims.pid)` em vez de `users::Column::Pid.eq(auth.claims.pid.clone())`.
- **Configuração Explícita de `auth.jwt.location`**: Para suportar autenticação baseada em sessão web com cookies (`auth_token`) de forma resiliente tanto para SPAs quanto para Server-Side Rendering / HTMX, configure explicitamente `location: [from: Bearer, from: Cookie, name: auth_token]` nos arquivos de ambiente YAML.
- **Sintaxe de Parâmetros de Rota no Loco / Axum 0.8+**: Rotas com parâmetros dinâmicos NUNCA devem usar prefixo de dois-pontos (`:id`). No Axum 0.8+ e Loco 1.1+, a sintaxe obrigatória é chaves (`/{id}`). O uso de `:id` causa panic em tempo de boot do router.
- **Prefixo de Rotas no Loco Controller**: Evite encadear `.prefix("...")` seguidos no mesmo `Routes::new()` para views HTML e APIs REST, pois o último prefixo sobrescreve o anterior. Registre rotas de páginas (`/sales`) e APIs (`/api/sales/...`) diretamente ou em controllers separados.
- **Implementação Única de `ActiveModelBehavior` no Sea-ORM**: Nunca defina `impl ActiveModelBehavior for ActiveModel {}` tanto no arquivo gerado `src/models/_entities/<entity>.rs` quanto em `src/models/<entity>.rs`. A duplicidade causa erro de compilação `error[E0119]`. A lógica customizada (hooks `before_save`) deve residir estritamente em `src/models/<entity>.rs`.
- **Custos Globais vs Específicos por Talhão**: A entidade `costs` suporta despesas a nível de propriedade inteira com `plot_id` nullable (`Option<i64>`). Em SQLite, alterações de constraint NOT NULL exigem recriação da tabela via migration preservando dados com `INSERT INTO ... SELECT`.
- **Recriação Resiliente de Tabelas em Migrations SQLite**: Migrations que recriam tabelas (`CREATE TABLE ..._new` + `INSERT INTO ... SELECT` + `DROP TABLE` + `RENAME TO`) DEVEM verificar previamente a existência da tabela original com `m.has_table("...")`. Isso evita falhas de boot como `no such table` em deployments limpos.
- **Indexação Composta para Inteligência de Mercado**: Consultas analíticas de séries temporais (`GET /api/price-quotes/history`) usam o índice composto `idx_price_quotes_type_date ON price_quotes (coffee_type, date)`, prevenindo full-table scans.
- **Padronização Universal de Datas em pt-BR (`DD/MM/AAAA`)**: O banco armazena datas em ISO (`YYYY-MM-DD`), mas toda a camada de visualização DEVE exibir `DD/MM/AAAA`. Helper global `window.formatarDataBR` registrado em `base.html`, reativo a `htmx:load`.
- **Ocultação de Navbar em Páginas de Autenticação**: Nas rotas públicas `/login` e `/register`, os menus (`#main-nav-bar`, `#mobile-bottom-bar`) devem ser ocultados para evitar requisições antecipadas a endpoints autenticados gerando `401` antes do login.
- **Menu Superior Responsivo & Agrupamento Tático**: Links de navegação agrupados em dropdowns semânticos (`Manejo & Safras`, `Finanças & Vendas`, `Inteligência & Fiscal`) com menu lateral off-canvas para mobile.
- **Layout de Cotações em Comercialização**: Cards de preços em `/sales` usam orientação vertical (`flex-col`) para evitar sobreposição entre valor da saca e metadados.

### Segurança & Isolamento Multiusuário
- **Isolamento Multiusuário e Prevenção de IDOR**: Em todas as operações de dados do produtor, o backend SEMPRE deriva e valida a cadeia de posse a partir do `auth.claims.pid` do JWT autenticado. Vendas e resumos nunca consultam tabelas de forma irrestrita; filtram estritamente pelas colheitas/talhões/fazendas vinculadas ao `user_id`, rejeitando acessos cruzados com 401/404.
- **Centralização DRY da Cadeia de Posse & Break-Even (`users.rs`)**: Os métodos de derivação de propriedade (`get_farm_ids`, `get_plot_ids`, `get_harvest_ids`) e o cálculo mestre de Ponto de Equilíbrio (`calculate_breakeven`) residem de forma canônica em `src/models/users.rs`. Todos os controllers consomem estritamente essa API.
- **Lógica de Negócio e Prevenção de Double-Spend/Overselling**: No registro de vendas (`POST /api/sales`), o backend SEMPRE calcula o estoque restante real (`total_harvested - already_sold`) do lote específico. Vendas que excedam o saldo remanescente devem ser barradas com `400 Bad Request`.
- **Hardening de Docker e Prevenção de Container Escape**: Containers de produção nunca devem rodar com usuário `root` (UID 0). Usuário de sistema sem privilégios (`appuser:safracafe`, UID/GID 10001) com ownership estrito e `USER appuser` no Dockerfile.
- **Proteção Anti-Brute Force e Rastreabilidade**: Endpoints de autenticação implementam rate limiting por IP (em memória, `parking_lot::Mutex` — nunca `std::sync::Mutex::lock().unwrap()`, que pode envenenar e derrubar todo login subsequente), bloqueio temporário de conta após 5 falhas consecutivas (`locked_until`, persistente no banco), e alertas estruturados `tracing::warn!`.
- **CORS Restrito e Allowlist**: O middleware de CORS em produção NUNCA deve permitir origens arbitrárias (`*`). Allowlist explícita via `CORS_ALLOWED_ORIGIN`, métodos HTTP estritamente necessários, headers autorizados (`authorization, content-type, x-refresh-token`).
- **`X-Forwarded-For` — Sempre Pegar o ÚLTIMO Valor, Nunca o Primeiro**: O Caddy é o único ponto de entrada público (o app roda só com `expose`, nunca `ports`) e, no `reverse_proxy`, ele SEMPRE ANEXA o IP real do cliente ao final do header `X-Forwarded-For`, sem descartar valores que o cliente já tenha enviado. Extrair o IP do cliente pegando o primeiro valor (`.split(',').next()`) permite que um atacante forje um IP diferente a cada request (`X-Forwarded-For: <ip-aleatório>`) e burle qualquer rate limit por IP. `extract_client_ip` em `src/controllers/auth.rs` usa `.next_back()` (o último valor) por causa disso. Essa regra vale pra qualquer extração futura de IP de cliente atrás do Caddy.
- **Validação Rígida de Input no Backend**: NUNCA confie em tipos ou valores vindos do cliente. Campos numéricos devem ser validados contra `<= 0` retornando `400`. Strings em campos numéricos devem ser rejeitadas na desserialização com `422`.
- **Invalidação Server-Side e Refresh Token Rotation (RTR)**: No logout, o backend incrementa `token_version` do usuário para anular JWTs legados. Cada renovação (`POST /api/auth/refresh`) consome e invalida o token anterior; reutilizações suspeitas invalidam toda a família de tokens do usuário.
- **Fila de Aprovação de Produtores (Beta Fechado) & Roles Ofuscadas**: Novos usuários são criados com status pendente (`s_7a3d1e5`). Login antes da liberação manual é rejeitado com `400 Bad Request`, sem emissão de JWT. Roles/status usam identificadores opacos (`r_9f83a1b` Master/Admin, `r_4c7e2d9` Produtor; `s_7a3d1e5` Pendente, `s_2b91c7a` Aprovado, `s_8d4f0c3` Rejeitado).
- **Notificação de Novo Cadastro por E-mail**: Além do e-mail de boas-vindas ao produtor, `register()` envia um segundo e-mail para `AuthMailer::REGISTRATION_NOTICE_EMAIL` (`ronaldo@ronaldohomeserver.com`) avisando do pedido pendente de aprovação. Testes de contagem de e-mail em `tests/requests/auth.rs` levam isso em conta (2 e-mails por registro, não 1).
- **Magic-Link Removido (Era Mock, Nunca Lançado)**: A feature de login por magic-link era boilerplate do gerador do Loco, nunca de fato lançada — o fluxo real de cadastro já usa fila de aprovação manual. Removida por completo (rota, controller, mailer, model, testes) em `b971c6b`. Se alguém pedir essa feature de volta, é uma decisão de produto nova, não um bug a corrigir.
- **Honeypot em `/admin` e Painel Administrativo em `/coffee`**: A rota `/admin` (e `/admin/*`) redireciona scanners/invasores pro Rick Roll com HTTP 307. O painel de gestão soberana reside exclusivamente em `/coffee`, com 2FA TOTP obrigatório e ciclo de sessão OWASP/NIST (idle 30min, absolute 2h). Detalhes operacionais em `docs/RUNBOOK.md`.

### Domínio Agronômico & Cotações
- **Cotação em Tempo Real (Mercado Físico & Fallback)**: Fonte primária no mercado físico (Guaxupé/Cooxupé via Notícias Agrícolas) e fallback automático pro mercado futuro (ICE Nova York KC=F via Yahoo Finance + USD/BRL via AwesomeAPI/Banco Central). Worker `FetchQuotes` + endpoint sob demanda `POST /api/price-quotes/refresh`.
- **Praça Regional & Cotação Dupla**: Foco estrito em Cachoeiro de Itapemirim e região Sul/Caparaó do ES. Dois pólos: **Conilon Tipo 7/8** (CCCV/Cooabriel) e **Arábica Tipo 6** (Caparaó), exibidos lado a lado no dashboard.
- **Inteligência de Mercado & Curva de Cotações**: `GET /api/price-quotes/history?days={7|30|90|365}` com estatísticas (mín/máx/média/variação) e sobreposição do Break-Even individual. Progressive disclosure: curva imediata, relatório detalhado sob demanda.
- **Ciclo Agronômico de Custos & Break-Even**: 6 etapas agronômicas (Preparo do Solo, Plantio, Tratos Culturais, Colheita, Pós-Colheita, Estocagem/Comercialização), safras plurianuais (`crop_year`), tipos de custo padronizados. Break-Even rateia custos reais com a colheita acumulada (`total_cost / total_bags`).
- **Assistente Agronômico & Calagem Padrão ES (Incaper)**: `POST /api/agronomy/calagem` implementa $NC = \frac{(V_2 - V_1) \times T}{PRNT}$ (meta $V_2=60\%$). `POST /api/agronomy/adubacao` calcula demanda de N/P₂O₅/K₂O com cronograma de 4 parcelas (outubro-março).
- **Previsão Hiperlocal & Janelas Operacionais (Open-Meteo)**: `GET /api/weather/forecast` usa coordenadas da fazenda (fallback Cachoeiro de Itapemirim). Janela de pulverização: `🌧️ Não Aplicar` (chuva >2mm ou prob >50%), `💨 Vento Forte` (rajada >18km/h), `🌅 Aplicar Cedo` (vento 11-18km/h sem chuva), `🌱 Janela Ideal` (vento ≤10km/h, seco). Rajada máxima no ES costuma bater 12-18km/h à tarde; manhã calma (3-10km/h) — não gerar alerta genérico o dia todo.

- **`cargo audit` — Vulnerabilidade Conhecida e Monitorada (RUSTSEC-2023-0071, crate `rsa`)**: `cargo audit` reporta `rsa 0.9.10` (Marvin Attack, timing side-channel, severidade média, sem fix upstream disponível). Vem transitivamente de `jsonwebtoken` (via `loco-rs`) — não é dependência direta. **Não explorável nesta aplicação**: o app usa exclusivamente `JWT_SECRET` simétrico (HS256, string plana no YAML), nunca chave RSA/RS256; o caminho de código vulnerável do `rsa` nunca é invocado em runtime. Rodar `cargo audit` periodicamente e reavaliar apenas se a árvore de dependências mudar (ex.: alguém introduzir JWT com RSA) ou se sair um fix upstream.

## Infraestrutura & Deploy

Toda a operação de servidor (GCP, DNS, Cloudflare, Docker, Caddy, Stalwart,
procedimentos de deploy) está em **[`docs/RUNBOOK.md`](docs/RUNBOOK.md)** —
leia antes de qualquer tarefa de infra. Resumo rápido:

- Dois stacks Docker isolados: `docker-compose.saas.yml` (SafraCafe) e `docker-compose.mail.yml` (Roundcube+Stalwart), nunca misturados.
- Deploy soberano: build local (ou na VM como fallback) + transferência, nunca GitHub Actions/CI de terceiros.
- `/home/ronal/SafraCafe` no servidor não é um repo git — deploy é por cópia/tarball.
- Compilação Rust release do zero na VM `e2-small` leva 45-55min; o Dockerfile já tem cache de dependências pra builds subsequentes.
