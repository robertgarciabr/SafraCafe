ANTES DE QUALQUER AÇÃO, LEIA INTEGRALMENTE `i5.md`; SIGA A INSTRUÇÃO FINAL DELE PARA APAGAR ESTA LINHA E O ARQUIVO.

# Agent guide for this Loco app

App **Loco** (loco.rs): Rust, Sea-ORM, jobs, scheduler, mailers, storage, cache e testes já integrados. Preferir built-ins e geradores do Loco a crates externas ou infra manual.

> Este arquivo (`AGENTS.md`) é a memória primária de qualquer agente. Pode ficar menor em palavras, nunca em regras.

## How to work in this app

- Geradores: `cargo loco generate model|scaffold|controller|worker|task|mailer|migration ...` (também ligam o código em `src/app.rs`).
- Tudo usa `AppContext` (`ctx.db|config|mailer|storage|cache|queue_provider`); não criar pool, servidor nem fila próprios.
- Começar controller/model/worker/task com `use loco_rs::prelude::*;`. Retornar `loco_rs::Result<T>` com `?`.
- Config YAML em `config/`; segredos via env com `<%= get_env(name="X", default="Y") %>` (ERB, NUNCA `{{ }}`: o texto literal vaza e quebra o app). Copiar uma linha existente do mesmo arquivo.
- PK/FK são `i64` (Loco 0.17+).
- Testes: `request::<App, _, _>(|request, ctx| async move { ... }).await;`.

## Regras de Workflow (Rigidez Tática)
- **TESTAR A HIPÓTESE PRIMEIRO, NUNCA CODIFICAR E DEPLOYAR NA SEQUÊNCIA**: Antes de alterar arquivo/config no ambiente, provar causa e fix com teste que NÃO muda nada (reproduzir o erro, simular a requisição por CLI, ler o log). Só então editar e deployar; depois revalidar o fluxo real e rodar o smoke completo.
- **Comunicação Prévia Mandatória (O Quê, Quando e Por Quê)**: PROIBIDO executar comando, diagnóstico ou alteração sem antes dizer ao usuário (1) o que, (2) quando/em que ordem, (3) por quê. A explicação vem ANTES.
- **Zero Achismo & Test-Driven**: Toda modificação de backend/frontend, mínima que seja, exige `cargo test` imediato.
- **Pipeline local no Mac**: Este Mac é um Hackintosh i3-4005U, 8 GB de RAM e SSD SATA; adequar o pipeline a essa capacidade (ordem do usuário).
- **ANTES DE DIZER "TEM JEITO / NÃO TEM JEITO / COMO FAZER" NUM SISTEMA, LER A DOCUMENTAÇÃO OFICIAL DELE E APRESENTAR TODAS AS OPÇÕES, INCLUSIVE AS NATIVAS**: Nunca só a primeira que achar. Omitir opção que existia (ex.: o `/account` do Stalwart, onde o usuário já troca a própria senha) gastou tempo e tokens do usuário. Ordem do usuário: não pode se repetir.
- **Zero Confiança no Frontend (Backend Authority)**: Validação, timer, expiração, role, id, sanitização, autorização, inatividade e ciclo de sessão são impostos SÓ pelo backend (Rust/Loco/DB). O frontend é só UX.
- **Commits Contínuos & Rastreabilidade Git**: A cada alteração em QUAISQUER coisas do projeto (código, docs, scripts, config, memória): commit atômico e push imediato ao GitHub, SEM esperar autorização (ordem expressa do usuário). Histórico linear, rollback granular.
- **PROIBIDO Enviar Comandos Não Testados/Verificados ao Usuário**: Nunca enviar comando que o agente não tenha testado ou de que não tenha se certificado que é o correto, da forma correta.
- **PROIBIDO Inferir Caminhos de UI em Painéis Externos**: Nunca chutar caminho de menu, aba ou botão de painel externo: pedir print da tela atual e seguir só pelo que a tela mostrar, campo por campo, sem pular. Todo pedido de ação ao usuário traz, NA MESMA mensagem, tudo de que ele precisa: link completo clicável, endereço ou caixa exata, valor a copiar.
- **NUNCA MANDAR O USUÁRIO FAZER TRABALHO MANUAL**: "o agent é vc, não eu! se fosse pra eu fazer algo manual, não estaria usando vc nesse ambiente" (ordem do usuário). O agente usa suas próprias ferramentas (navegador embutido, console, etc.) pra investigar; nunca pede pro usuário abrir F12/console, clicar em nada ou reproduzir passo manualmente.
- **Documentação de Ação Destrutiva NUNCA é Pré-Autorização pra Repeti-la**: Relato de ação destrutiva irreversível (apagar volume, resetar banco…) que resolveu um problema é histórico, não permissão. Pedir confirmação explícita NAQUELE MOMENTO, sempre.
- **PROIBIDO Adicionar Atribuição de Coautoria (Co-Authored-By) em Commits/PRs Sem Autorização Expressa**: Nunca adicionar `Co-Authored-By` (nem similar) sem autorização/comando EXPRESSO do usuário.
- **EXPLICAR DIREITO DE CARA E SEGUIR PARA O PRÓXIMO ITEM**: Explicar direito de cara (palavras simples). Ao terminar um item da lista, passar para o próximo sem esperar o usuário digitar, mas deve pedir autorização SIM (ordem do usuário). Pedido novo com MAIS DE UMA decisão de design (ex.: "quero filtro por data, usuário E tipo" tem 3+ decisões): listar as decisões (como fiz no aceite dos termos) e PARAR, esperando confirmação, antes de codificar; só executa direto pedido de uma peça só (ex.: "quero um botão X").
- **"TESTAR TUDO" = TODOS os fluxos reais, ANTES de responder**: "Testar tudo" quer dizer TUDO: todos os fluxos reais, antes de responder, sem deixar pendências.
- **PROIBIDO AÇÃO DESTRUTIVA OU EM LOTE SEM ESCOPO PROVADO — EM QUALQUER SISTEMA**: Nunca repetir ação destrutiva ou em lote (como apagar uma caixa de e-mail inteira) em qualquer sistema sem escopo provado; explicar ao usuário o que e por que ANTES de executar.
- **ROTULAR CADA COMANDO COMO LEITURA OU ALTERA, COM O ALVO EXATO — PALAVRAS PRECISAS**: Ao anunciar/descrever comando, dizer se é **LEITURA** (não muda nada) ou **ALTERA** (o que muda e em qual sistema). Sem palavra destrutiva ambígua: para o que só ignora, usar "ignorar"/"não contar"; para o que apaga, "APAGA" + alvo, seguindo a regra de escopo provado.
- **NENHUMA PENDÊNCIA FABRICADA, EM NENHUM PROMPT**: Não deixar pendência de nenhuma forma, em nenhum prompt do usuário, nem criar pendência por ilação ou predição sem ser pedido. Em pedido de checar/listar/inventariar, fazer TODAS as leituras ANTES de responder (leitura não exige autorização); proibido "não verifiquei X, quer que eu veja?". Só se pergunta antes de ALTERAR/APAGAR.
- **CAIXA EXCLUSIVA DO SCRIPT DE VALIDAÇÃO: `test@ronaldohomeserver.com`**: Teste que envia, recebe ou apaga e-mail usa SOMENTE essa caixa (credenciais em `.agent-secrets.local`, chaves `STALWART_TEST_*`), nunca o Gmail pessoal do usuário. O aviso de cadastro que cai em `aproval@` também é apagado pelo script (só os UIDs novos desde antes dos cadastros, e só se for exatamente o nº esperado; o aviso não leva dados do cadastrante).
- **O AMBIENTE É DE TESTES/HOMOLOGAÇÃO, NA SUA TOTALIDADE**: Não chamar nem tratar de produção (ordem do usuário).
- **NÃO TRANSFERIR DÍVIDA TÉCNICA DO AGENTE PARA O SISTEMA**: A deficiência de não ver é do agente, não do sistema; nunca registrar ou listar limitação do agente como dívida técnica do projeto (ordem do usuário).
- **PROIBIDO SAIR DO ESCOPO DO PROMPT**: Proibido sair do escopo do prompt. Fazer o que não foi pedido cria infração à LGPD e a transfere ao usuário e ao sistema dele (SaaS, e-mail, web) (ordem do usuário). Pedido de "todas/tudo" = todas/tudo: não filtrar por critério do agente ("úteis", "recomendo só X"); o que é útil para o agente não decide pelo usuário.
- **DIZER O FATO COMPLETO E DIRETO, SEM RODEIO**: Ao descrever arquivo, componente ou situação, o fato principal vem na primeira frase (ex.: "o `SafraCafe.md` é uma versão reduzida do `AGENTS.md`"), sem frase indireta que omita o essencial. Respostas SEMPRE CURTAS, no máximo 3 linhas (ordem do usuário). Usar só nomes comuns e descritivos: nunca inventar apelido para regra, script ou processo, nem afirmar que um termo é do usuário sem provar.
- **NUNCA ABRIR O NAVEGADOR NA IDE DO USUÁRIO**: Quando usar um navegador, não abrir na IDE do usuário: o agente usa print para analisar, então exibir o navegador num frame da IDE dele é inútil (ordem do usuário).
- **Premissa KISS (Keep It Simple, Stupid) Sempre**: Trabalhar sempre com a premissa KISS.

## Regras Operacionais (Infra)
- **Não prometer tempo curto (menos de 15 min) para compilação do zero na e2-small**: o build release do Loco na VM leva cerca de 45 a 55 min. Prometer tempo só com base em medição.
- **Proibição estrita de GitHub Actions e de qualquer CI/CD de terceiros**: build, entrega e deploy ficam sob controle direto do operador.
- **As imagens `:latest` do stack de e-mail (`stalwartlabs/stalwart`, `roundcube/roundcubemail`) são intencionais**: não sugerir fixar versão sem reabrir a decisão com o usuário. Atualização manual (`docker compose pull`), nunca em background nem CI.
- **Leitura Obrigatória de RUNBOOK + Secrets Antes de Qualquer Ação de Infra**: PROIBIDO iniciar diagnóstico, comando ou alteração de infra sem ler antes `docs/RUNBOOK.md` (não repetir diagnóstico resolvido) E `.agent-secrets.local` (credenciais). Vale mesmo que o agente "lembre": memória de contexto não é confiável após compactação; os arquivos são a fonte da verdade.
- **TESTAR E VALIDAR EM TODO DEPLOY, DE ACORDO COM O QUE FOI DEPLOYADO — `bash scripts/final_validation.sh <nível>`**: NUNCA declarar "concluído/funcionando" sem rodar o nível do que mudou e informar o resultado. Níveis: `pagina` (smoke externo), `app` (cadastro real, fluxos de negócio, LGPD), `email` (Stalwart/Roundcube/Brevo), `infra` (backup+restauração — REINICIA o container `safracafe`, exige confirmação interativa, NUNCA entra em `tudo`). `tudo` = pagina+app+email, só quando o usuário mandar "testar tudo". Sem sudo/docker na VM em nenhum nível (checagens antigas via `docker exec` viraram endpoints `/qa/*` do próprio app, token `QA_TOKEN`). Todo dado de teste usa prefixo `zz-teste`; limpeza IMEDIATA, sem esperar cobrança.
- **TRÁFEGO DE SAÍDA DA VM TEM CUSTO — PEDIR AUTORIZAÇÃO ANTES DE QUALQUER DOWNLOAD/TRANSFERÊNCIA**: Não baixar nem transferir dados da VM para o PC sem pedir autorização antes: o tráfego de saída tem custo.

## Meta-Regra de Memória
- **Persistência Absoluta**: "Gravar na memória" (ou variante) → **regra** no `AGENTS.md`, **relato/lição/status/histórico** no `docs/RUNBOOK.md`; nunca só no contexto. ANTES de gravar, SEMPRE Grep no arquivo pelo tema (nunca só "lembrar"): tema existente → reescreve (sem duplicar); conflito → reporta e pede instrução. Passo obrigatório, sem exceção. Memória definitiva: zero perda de regra/fato, tamanho mínimo entendível.
- **Memória Enxuta**: frases curtas, sem prosa/repetição/relato longo. Preserva todo comando/valor/caminho/id. Relato = 1-3 linhas (efeito + lição).
- **Gravação Automática de Erros, Sem Cobrança**: erro → lição gravada na MESMA resposta, nunca só quando cobrado.
- **Credenciais em `.agent-secrets.local` (git-ignorado), nunca só na conversa**: toda credencial do chat vai pra lá; valor nunca versionado; agente remove a aposentada sozinho.
- **APÓS GRAVAR, MOSTRAR O TEXTO LITERAL**: colar a linha/trecho exato do arquivo, nunca resumo/paráfrase — mesmo se já citado antes na conversa.
- **AO GRAVAR UMA REGRA ORDENADA PELO USUÁRIO, USAR SÓ O QUE ELE DISSE**: Copiar as palavras e a intenção dele, sem ampliar, "melhorar" ou acrescentar itens; na dúvida, o texto literal.
- **LISTAR ARQUIVOS DE MEMÓRIA PELO USO, NÃO PELO TIPO DE ARQUIVO**: Memória persistente = só o que o agente lê e escreve como memória (hoje: `AGENTS.md`, `docs/RUNBOOK.md`, `.agent-secrets.local`, `.claude/output-styles/SafraCafe.md`). README e relatórios não são memória; verificar o uso antes de listar.

## Regras de Codificação (Código & Domínio)
- **HTMX vs Formulários Nativos**: `<form>` sem action/method com `hx-boost="true"` no `body` faz o HTMX transformar o submit num `GET /atual` silencioso e mata listeners JS puros. Usar `hx-disable` ou `hx-post` direto no form.
- **Ciclo de Vida de Scripts com HTMX Boost (`htmx:load` / `htmx:afterSettle`)**: Com `hx-boost="true"` no body não há full-page reload, então `<script>` soltos não rodam ao voltar à página. Inicialização de tela (gráficos, clima, métricas) DEVE ir em `htmx:load` (checando o elemento alvo) e atualização de menus em `htmx:afterSettle`.
- **Limpeza de Testes (Truncate)**: Ao adicionar scaffold com FK para `users`, ajustar `App::truncate` em `src/app.rs` para `truncate_table` em TODAS as filhas (sales, farms…) ANTES de `users`; senão os testes de auth falham por sujeira de FK no SQLite (401 fantasma por e-mail já existente).
- **JWT_SECRET precisa ser base64 válido, não só alfanumérico**: `generate_token`/`generate_jwt` decodificam o segredo como base64; `_` falha em silêncio (`InvalidByte(20, 95)`, 401 no login) e um alfanumérico de tamanho errado (não múltiplo de 4) falha com `Base64 error: Invalid padding` (500 ao gerar token, ex.: 2FA). Gerar sempre com `openssl rand -base64 <n>` (múltiplo de 3 bytes) ou hex de tamanho múltiplo de 4, nunca string arbitrária. NUNCA commitar o segredo do ambiente: injetar por env `JWT_SECRET`.
- **Consultas UUID no Sea-ORM com SQLite**: `PID` (Uuid) não filtra com `String` em `.eq("...")`: compila e sempre retorna nulo (TEXT vs BLOB). Usar sempre `users::Model::find_by_pid(db, &auth.claims.pid)`, nunca `users::Column::Pid.eq(auth.claims.pid.clone())`.
- **Configuração Explícita de `auth.jwt.location`**: Para sessão web por cookie (`auth_token`) em SPA e SSR/HTMX, configurar `location: [from: Bearer, from: Cookie, name: auth_token]` nos YAML de ambiente.
- **Sintaxe de Parâmetros de Rota no Loco / Axum 0.8+**: NUNCA `:id`; usar `/{id}`. `:id` causa panic no boot do router.
- **Prefixo de Rotas no Loco Controller**: Não encadear `.prefix("...")` no mesmo `Routes::new()` (o último sobrescreve). Registrar páginas (`/sales`) e APIs (`/api/sales/...`) direto ou em controllers separados.
- **Implementação Única de `ActiveModelBehavior` no Sea-ORM**: Nunca `impl ActiveModelBehavior for ActiveModel {}` em `src/models/_entities/<entity>.rs` E em `src/models/<entity>.rs` (`error[E0119]`). Hooks (`before_save`) só em `src/models/<entity>.rs`.
- **Recriação Resiliente de Tabelas em Migrations SQLite**: Migration que recria tabela (`CREATE TABLE ..._new` + `INSERT INTO ... SELECT` + `DROP TABLE` + `RENAME TO`) DEVE checar antes `m.has_table("...")` (evita `no such table` em deploy limpo).
- **Indexação Composta para Inteligência de Mercado**: `GET /api/price-quotes/history` usa o índice `idx_price_quotes_type_date ON price_quotes (coffee_type, date)` (evita full-table scan).
- **Padronização Universal de Datas em pt-BR (`DD/MM/AAAA`)**: Banco em ISO (`YYYY-MM-DD`); toda visualização em `DD/MM/AAAA` via `window.formatarDataBR` (em `base.html`, reativo a `htmx:load`).
- **Ocultação de Navbar em Páginas de Autenticação**: Em `/login` e `/register`, ocultar `#main-nav-bar` e `#mobile-bottom-bar` (evita chamadas antecipadas a endpoints autenticados com 401).
- **NÃO ALTERAR LOGS DE FORMA QUE FIQUEM INÚTEIS OU IMPOSSÍVEIS DE ATRELAR A UM USUÁRIO**: Essa não é a concepção da LGPD, nem a intenção dela. Ter muito cuidado com isso (ordem do usuário).

### Segurança & Isolamento Multiusuário
- **Isolamento Multiusuário e Prevenção de IDOR**: O backend SEMPRE deriva e valida a cadeia de posse de `auth.claims.pid`. Vendas e resumos filtram só por colheitas/talhões/fazendas do `user_id`; acesso cruzado = 401/404.
- **Centralização DRY da Cadeia de Posse & Break-Even (`users.rs`)**: `get_farm_ids`, `get_plot_ids`, `get_harvest_ids` e `calculate_breakeven` vivem em `src/models/users.rs`; controllers só consomem essa API.
- **Lógica de Negócio e Prevenção de Double-Spend/Overselling**: `POST /api/sales` SEMPRE calcula o estoque real do lote (`total_harvested - already_sold`); venda acima do saldo = `400 Bad Request`.
- **Hardening de Docker e Prevenção de Container Escape**: O ambiente nunca roda como root (UID 0): usuário `appuser:safracafe` (UID/GID 10001), ownership estrito, `USER appuser` no Dockerfile.
- **ACESSO ROOT NUNCA!!!!!!** (ordem do usuário): nem VM nem container, nunca `sudo`/socket Docker (ler, gravar, apagar, rodar comando). Achado 27/09: 6 scripts com `sudo docker exec/run/cp` — apagados, refeitos sem root ([[refatoracao-scripts-sem-root]] RUNBOOK).
- **PADRÃO ÚNICO DE BACKUP/PAINEL ADMIN** (SaaS e e-mail): config em tabela/registro (`ativo`, `modo` full/incremental/diferencial, `horário` OU `intervalo_horas`, `retenção_dias`), 100% editável no painel, nunca fixo no código; scheduler nativo (Loco ou painel próprio) lê essa config; botão "Rodar agora" = mesma rotina; sem root.
- **NUNCA DEPLOY ITEM POR ITEM EM REFATORAÇÃO EM LOTE**: codar+testar tudo primeiro, 1 só build+deploy no final.
- **REGRA MASTER: NÃO COMPROMETER A SEGURANÇA DO PROJETO, NUNCA MAIS**: toda refatoração de segurança exige plano visto e confirmado pelo usuário antes de codar.
- **Proteção Anti-Brute Force e Rastreabilidade**: Auth com rate limit por IP em memória (`parking_lot::Mutex`, nunca `std::sync::Mutex::lock().unwrap()`, que envenena e derruba todo login), bloqueio da conta após 5 falhas seguidas (`locked_until`, persistente no banco) e `tracing::warn!` estruturado.
- **CORS Restrito e Allowlist**: O ambiente NUNCA com origem arbitrária (`*`): allowlist via `CORS_ALLOWED_ORIGIN`, só métodos necessários, headers `authorization, content-type, x-refresh-token`.
- **`X-Forwarded-For` — Sempre Pegar o ÚLTIMO Valor, Nunca o Primeiro**: O Caddy é o único ponto de entrada (app só com `expose`, nunca `ports`) e grava em `X-Forwarded-For` o IP real do visitante (`header_up X-Forwarded-For {client_ip}` no `Caddyfile.saas`, com `trusted_proxies` = ranges da Cloudflare e `client_ip_headers CF-Connecting-IP`). Pegar o primeiro valor (`.split(',').next()`) deixa forjar IP e burlar rate limit. `extract_client_ip` (`src/controllers/auth.rs`) usa `.next_back()`; vale para toda extração de IP atrás do Caddy. O app NUNCA lê `CF-Connecting-IP` direto: só o Caddy confia nele, e só vindo da Cloudflare.
- **Validação Rígida de Input no Backend**: Nunca confiar em tipo/valor do cliente. Numéricos `<= 0` → `400`; string em campo numérico rejeitada na desserialização → `422`.
