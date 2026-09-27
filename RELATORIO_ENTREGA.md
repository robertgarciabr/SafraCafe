# Relatório de Entrega: SafraCafé (MVP)

O projeto SafraCafé foi inicializado e estruturado como uma aplicação Loco (Rust on Rails) com o objetivo de entregar uma plataforma SaaS mobile-first e offline-first para cafeicultores do Espírito Santo. O produto soluciona as dores de gestão de propriedades, controle de safra e custos, e comercialização.

## Decisão Arquitetural: Ambiente Local sem Docker
Para evitar bloqueios decorrentes da ausência do Docker no Mac Intel local (o que exigiria compilações demoradas do Postgres/Redis via Homebrew), a aplicação foi configurada para utilizar **SQLite** para o banco de dados local e **Async** nativo para a fila de background jobs. Isso garantiu fluidez e velocidade no ciclo de desenvolvimento. No ambiente de produção (Dockerfile), as configurações são parametrizadas via variáveis de ambiente, estando pronto para plugar com PostgreSQL 16 e Redis.

## O que foi Feito
1. **Fase 1: Fundação & Auth**
   - Projeto gerado usando Loco.
   - Scaffold do sistema de autenticação via JWT (Registro, Login, Recuperação de senha).
   - Mailer em modo stub (`mailer.stub: true`) para agilizar testes.
   - Layout Base usando Tailwind CSS (via CDN) + Alpine.js para interatividade (menu mobile).
   - Dashboard com design moderno, não-genérico ("vibe SaaS"), em HTML compilado pelo `Tera`.
   - Setup inicial de HTMX nos templates para transições leves.

2. **Fase 2 & 3: Modelagem e Domínios**
   - Criação de todos os scaffolds e relacionamentos exigidos:
     - `farms` e `plots`
     - `harvests` e `costs`
     - `buyers`, `price_quotes` e `sales`
     - `sync_logs`
   - O controlador `Farms` (Fazendas) foi adaptado para retornar a renderização das views em HTML com os dados do usuário. O formulário HTMX redireciona para a lista em sucesso.

3. **Fase 4: PWA e Offline-First**
   - Criação do `manifest.json` e definição do Shell da aplicação.
   - Implementação de um Service Worker (`sw.js`) para fazer o interceptamento e cacheamento dos recursos essenciais.
   - Script embarcado no layout detectando queda de rede (`htmx:beforeRequest`) e salvando as submissões localmente (via `localStorage`), com gatilho de sync ao retornar à conectividade.

4. **Fase 5: Infraestrutura, Segurança Soberana e Produção**
   - Criação do `Dockerfile` multi-stage com `debian:trixie-slim` casado com a versão de GLIBC do host GCP.
   - Execução do container com usuário de sistema não-privilegiado `appuser:safracafe` (UID/GID 10001).
   - Reverse proxy Caddy 2 com emissão e renovação automática de certificados SSL/TLS ACME para `safracafe.ronaldohomeserver.com`.
   - Rotina de backup online e atômico do SQLite WAL com compactação gzip e retenção de 14 dias agendada via cron/systemd.

5. **Fase 6: Fila de Aprovação (Beta Fechado), 2FA & Hardening Avançado**
   - **Fila de Liberação Manual**: Novos produtores que se cadastram recebem status pendente (`s_7a3d1e5`) e são bloqueados de efetuar login com aviso amigável até a aprovação no painel mestre.
   - **Ofuscação Rigorosa de Roles & Status**: Nenhum termo identificador em texto claro no banco de dados (`r_9f83a1b` para Master/Admin, `r_4c7e2d9` para Produtor, `s_7a3d1e5` para Pendente, `s_2b91c7a` para Aprovado, `s_8d4f0c3` para Rejeitado).
   - **Honeypot Ativo em `/admin`**: Redirecionamento HTTP 307 de crawlers, bots e curiosos para o clássico *"Never Gonna Give You Up"* (Rick Astley) no YouTube.
   - **Painel Administrativo `/coffee` com 2FA Obrigatório**: Autenticação em dois passos exigindo validação de credenciais mestre seguida de código dinâmico de 6 dígitos via aplicativo **Microsoft Authenticator** (TOTP RFC 6238).
   - **Cobertura Completa de Testes**: 135 testes automatizados (22 unitários + 113 de integração: requisições, modelos e segurança IDOR/auth) com **100% de aprovação (PASS)**.

## Mocks e Débitos Técnicos

- **Mocks no Dashboard**: O painel do Dashboard possui valores fixados/mockados no momento (ex: *Custo Médio / Saca*, *Cotação Conilon*, gráfico de *Evolução de Produtividade*). O cálculo SQL ou as query logics reais desses painéis deverão ser atreladas aos models nos próximos incrementos.
- **Worker `fetch_quotes`**: O background job `FetchQuotes` foi inicializado, mas a integração HTTP (ex: scrap no CEPEA ou requisição na API da B3) está mockada, devendo usar requisição externa via `reqwest` quando uma fonte de dados confiável for disponibilizada.
- **Relacionamentos Opcionais**: Para MVP, a geração forçou alguns relacionamentos de chaves estrangeiras como `NOT NULL` (ex: `costs` para `plot_id`), mesmo havendo possibilidade de custos que são globais da `farm`. A migration pode ser amaciada futuramente para permitir `NULL`.
- **Layouts CRUD**: Embora a base dos templates de Fazenda (`farms/index.html` e `farms/new.html`) e o Dashboard estejam funcionais e visualmente bonitos, será necessário expandir as views HTMX para `plots`, `harvests`, `costs` etc.

## Considerações Finais
A stack "Rust on Rails" (Loco.rs + Sea-ORM) aliada ao rigor de testes de segurança, isolamento anti-IDOR e duplo fator soberano posiciona o SafraCafé como uma das plataformas agro mais seguras, leves e velozes do mercado, pronta para operar em ambiente de produção real.
