# ☕ SafraCafé

<div align="center">

[![Rust](https://img.shields.io/badge/Rust-1.85+-orange.svg?style=flat&logo=rust)](https://www.rust-lang.org/)
[![Loco.rs](https://img.shields.io/badge/Loco-1.1.0-blue.svg?style=flat)](https://loco.rs)
[![Database](https://img.shields.io/badge/Sea--ORM-SQLite-brightgreen.svg?style=flat&logo=sqlite)](https://www.sea-ql.org/SeaORM/)
[![License](https://img.shields.io/badge/license-MIT-green.svg?style=flat)](LICENSE)
[![Creator](https://img.shields.io/badge/Created%20by-Robert%20Garcia-success.svg?style=flat&logo=github)](https://github.com/robertgarciabr)

**Plataforma Integrada de Gestão de Safra, Custos e Comercialização Cafeeira**  
*Integrated Platform for Harvest Management, Costs & Coffee Trading*

[Português](#-português) • [English](#-english)

</div>

---

## 🇧🇷 Português

### 📖 Sobre o Projeto
O **SafraCafé** é um sistema completo e de alta performance desenvolvido em **Rust** utilizando o framework **Loco.rs** e **Sea-ORM**. A plataforma foi desenhada sob medida para atender produtores rurais, cooperativas e gestores cafeeiros, com foco especial na cafeicultura do **Espírito Santo** (Pólo do Conilon em Cachoeiro de Itapemirim / Baixadas e Pólo do Arábica no Caparaó / Montanhas).

A arquitetura segue o princípio estrito de **Backend Authority** e **Zero Confiança no Frontend**: todas as regras de negócio, cálculos de estoque, rate limiting, controle de sessão, permissões e validações são rigorosamente impostas no servidor.

---

### ✨ Funcionalidades Principais

1. **Gestão de Fazendas e Talhões**
   * Cadastro completo de propriedades rurais com área total em hectares e localização.
   * Mapeamento de talhões com área útil, espaçamento e variedades cultivadas (Conilon Vitória, Arábica Catuaí, etc.).

2. **Apuração de Colheita e Rendimento**
   * Registro de colheitas por ano/safra e por talhão específico.
   * Controle preciso de sacas colhidas de 60kg e indicadores de sacas/hectare.

3. **Gestão do Ciclo Cafeeiro de Custos & Ponto de Equilíbrio (Break-Even)**
   * Mapeamento integral das **6 Etapas Agronômicas da Lavoura**: *1. Preparo do Solo*, *2. Plantio / Implantação*, *3. Tratos Culturais & Manejo*, *4. Colheita & Panha*, *5. Pós-Colheita & Secagem* e *6. Estocagem & Comercialização*.
   * Controle por **Safra de Referência** plurianual (ex: `2024/2025`, `2025/2026`) e tipos de custo padronizados (Insumos, Mão de Obra, Combustível/Energia, Manutenção, Frete/Serviços, Taxas).
   * Apuração automática do **Ponto de Equilíbrio (Break-Even)** por saca de 60kg em confronto em tempo real com a cotação física regional.


4. **Módulo de Comercialização & Painel de Vendas**
   * Registro de vendas de café com indicação de comprador/cooperativa, preço unitário e data.
   * **Prevenção de Double-Spend / Overselling**: O backend audita o estoque restante real do lote (`total_colhido - já_vendido`), bloqueando qualquer tentativa de venda excedente.
   * Cálculo em tempo real de sacas em estoque disponível e receita acumulada.

5. **Cotações em Tempo Real, Curva de Mercado & Análise Histórica**
   * Monitoramento duplo regional: **Conilon Tipo 7/8 (Cooabriel / CCCV / ES)** e **Arábica Tipo 6 (Caparaó e Montanhas do ES)**.
   * **Curva de Tendência Temporal**: Gráfico interativo com alternância rápida (7 dias, 30 dias, 90 dias e 1 ano/safra) e sobreposição da linha de Break-Even individual.
   * **Relatório de Mercado Aprofundado (Progressive Disclosure)**: Painel sob demanda com preços mínimos, máximos, médios e variação percentual acumulada no período.
   * Worker resiliente com fallback inteligente: fonte primária de mercado físico regional e contingência em tempo real para mercado futuro (ICE NY KC=F via Yahoo Finance + USD/BRL AwesomeAPI/Banco Central).


6. **Centro de Relatórios, Exportações & Fiscal (LCDPR)**
   * Emissão de balanço geral consolidado com contadores de fazendas, talhões, sacas colhidas e despesas totais.
   * Exportações em formato **CSV** para **Custos**, **Vendas** e **Colheitas**.
   * Exportador oficial do **LCDPR (Livro Caixa Digital do Produtor Rural)** formatado em padrão TXT (`0000`, `0030`, `Q100`, `9999`) para comprovação contábil e Receita Federal.
   * Suporte a impressão direta e salvamento em formato **PDF**.

7. **Gestão de Panha & Turma de Apanhadores**
   * Cadastro e controle de diaristas e apanhadores temporários de café.
   * Apontamento diário de volume de colheita em **latas/medidas**, preço por lata acordado, vales/adiantamentos e fechamento financeiro automático.

8. **Rastreabilidade por QR Code para Cafés Especiais**
   * Certificação de micro-lotes com identificação única (`ES-XXXXXXXX`).
   * Ficha pública (`/trace/{code}`) para leitura em sacas e pacotes com fotos, terroir, altitude, variedade, processo de pós-colheita, pontuação SCA e laudo sensorial.

9. **PWA & Sincronização Offline-First**
   * Instalação direta no celular ou desktop via Service Worker e Web App Manifest.
   * Interceptação de submissões offline com fila local em `localStorage` e endpoint de lote (`POST /api/sync`) com conciliação transacional e tolerância a falhas parciais.
   * Indicador visual de conectividade em tempo real (Online/Offline) no cabeçalho.

10. **Segurança Avançada e Hardening**
   * **Isolamento Multiusuário e Anti-IDOR**: Cadeia estrita de propriedade validada pelo JWT do usuário autenticado.
   * **Proteção Anti-Brute Force**: Rate limiting por IP e bloqueio de conta por 15 minutos após 5 tentativas incorretas (`locked_until`), com alertas estruturados `tracing::warn!`.
   * **Invalidação Server-Side e Refresh Token Rotation (RTR)**: Bumping de `token_version` no logout e revogação de famílias de tokens comprometidos.
   * **CORS Restrito**: Allowlist configurável via variável de ambiente `CORS_ALLOWED_ORIGIN`.
   * **Prevenção de Container Escape**: Dockerfile com usuário não-privilegiado `appuser:safracafe` (UID/GID 10001).

11. **Fila de Aprovação (Beta Fechado), 2FA & Painel Soberano**
   * **Aprovação Manual de Contas**: Novos cadastros nascem com status pendente e aguardam liberação no painel administrativo antes de autenticar.
   * **Roles e Status Ofuscados**: Proteção contra vazamento de banco via códigos opacos (`r_9f83a1b` para Master/Admin, `s_7a3d1e5` para Pendente, etc.).
   * **Honeypot Ativo**: A rota pública `/admin` redireciona atacantes e scanners diretamente para o YouTube ("Never Gonna Give You Up" - Rick Roll) com status HTTP 307.
   * **Painel Administrativo `/coffee` com 2FA**: Autenticação em dois fatores obrigatória via TOTP RFC 6238 compatível com **Microsoft Authenticator**, gerada com QR Code e desafiada a cada sessão.

---

### 🚀 Começando

#### Pré-requisitos
* **Rust** 1.85+ (`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`)
* **Loco CLI** (opcional, mas recomendado): `cargo install loco-cli`

#### Instalação e Execução
```bash
# Clone o repositório
git clone https://github.com/robertgarciabr/SafraCafe.git
cd SafraCafe

# Execute as migrações do banco de dados
cargo loco db migrate

# Inicie o servidor em modo desenvolvimento
cargo loco start
```
O servidor estará acessível em: `http://localhost:5150`
O ambiente de produção oficial está ativo em: **`https://safracafe.ronaldohomeserver.com`**

##### Executando Testes Automatizados
```bash
# Executa a suíte completa de 121 testes automatizados (unitários, integração e segurança)
cargo test
```

---

### 👤 Autor & Criador
Desenvolvido por **Robert Garcia**:
* **GitHub:** [@robertgarciabr](https://github.com/robertgarciabr)
* **Projeto:** [SafraCafé](https://github.com/robertgarciabr/SafraCafe)

---

## 🇺🇸 English

### 📖 About the Project
**SafraCafé** is an integrated, high-performance coffee farm management and trading platform built in **Rust** using the **Loco.rs** web framework and **Sea-ORM**. It is specifically tailored for coffee growers, cooperatives, and agribusiness managers, with regionalized support for the coffee hubs of Espírito Santo, Brazil (Conilon in Cachoeiro de Itapemirim / lowlands and Arabica in Caparaó / mountains).

The architecture strictly adheres to **Backend Authority** and **Zero Trust in the Client**: all business logic, stock balances, rate limits, session lifecycles, and access controls are server-enforced.

---

### ✨ Key Features

1. **Farm & Plot Management**
   * Multi-farm registry with total area (hectares) and geographical boundaries.
   * Plot-level breakdown tracking coffee varieties (Conilon, Arabica), spacing, and plant count.

2. **Harvest Tracking & Yields**
   * Harvest logging per season/year and plot.
   * Automatic calculation of 60kg bags harvested and productivity (bags/ha).

3. **Agronomic 6-Stage Cost Cycle & Break-Even Analysis**
   * Full mapping across the **6 Agronomic Crop Stages**: *1. Soil Preparation*, *2. Planting & Crop Establishment*, *3. Crop Care & Management*, *4. Harvesting & Picking*, *5. Post-Harvest & Drying*, and *6. Warehousing & Commercialization*.
   * Multi-year reference harvest support (e.g. `2024/2025`, `2025/2026`) and standardized cost types (Inputs, Labor, Fuel/Energy, Maintenance, Freight/Services, Fees).
   * Real-time automated calculation of **Break-Even Cost per 60kg Bag** contrasted against live physical cash quotes.

4. **Commercialization & Coffee Trading Module**
   * Coffee sales logging linked to buyers and cooperatives with price and date.
   * **Double-Spend / Overselling Prevention**: The server computes real unsold inventory (`total_harvested - already_sold`), instantly rejecting over-allocation attempts.
   * Real-time available bag stock and total revenue metrics.

5. **Real-Time Market Quotes, Price History Curves & Deep Analytics**
   * Dual regional market tracking: **Conilon Type 7/8 (Cooabriel / CCCV / ES)** and **Arabica Type 6 (Caparaó & ES Mountains)**.
   * **Interactive Trend Curve**: Chart.js visualization with 1-click intervals (7d, 30d, 90d, 1-year season) and farmer's Break-Even threshold overlay.
   * **On-Demand Deep Market Report (Progressive Disclosure)**: Expandable metrics dashboard with min/max/average prices and period percentage changes.
   * Background worker with automatic fallback from physical cash markets to ICE NY KC=F futures + USD/BRL currency conversion.


6. **Reporting Center, Data Exports & LCDPR Compliance**
   * Overview balance sheet showing farm counts, plot counts, total harvested bags, and total expenses.
   * Direct **CSV** spreadsheet exports for **Costs**, **Sales**, and **Harvests**.
   * Native **LCDPR (Livro Caixa Digital do Produtor Rural)** export compliant with the Brazilian Federal Revenue format (`0000`, `0030`, `Q100`, `9999`).
   * One-click **PDF** print/save support for farm audits and accounting.

7. **Harvester & Daily Picking Management**
   * Registration and daily management of seasonal coffee pickers.
   * Daily harvest tracking by **volume (measures/buckets)**, negotiated rate, cash advances, and automated payroll settlement.

8. **Specialty Coffee Batch Tracing with QR Code**
   * Micro-lot certification with unique lot identifiers (`ES-XXXXXXXX`).
   * Public page (`/trace/{code}`) accessible without authentication for roasters and consumers to inspect terroir, altitude, variety, post-harvest drying, SCA score, and cupping notes.

9. **PWA & Offline-First Data Sync**
   * Mobile-first installation support via Service Worker and Web App Manifest.
   * Network interruption detection with local record queuing in `localStorage`.
   * Resilient batch synchronization endpoint (`POST /api/sync`) with partial-failure tolerance.
   * Real-time online/offline connectivity badge on the navigation bar.

10. **Enterprise Security & Hardening**
   * **Multi-Tenant Ownership & Anti-IDOR**: All data access is scoped to the authenticated user JWT PID.
   * **Brute-Force Defense**: IP-based rate limiting, 15-minute account lockout after 5 consecutive failures, and structured `tracing::warn!` security logging.
   * **Server-Side Session Invalidation & RTR**: Logout bumps `token_version` to invalidate legacy JWTs; Refresh Token Rotation detects reuse attempts.
   * **Strict CORS**: Production allowlist controlled via `CORS_ALLOWED_ORIGIN`.
   * **Container Escape Prevention**: Non-root Docker execution via unprivileged `appuser:safracafe` (UID/GID 10001).

11. **Closed Beta Approval Queue, 2FA & Sovereign Admin Panel**
   * **Manual Account Approval**: New registrations start with pending status and must be unlocked through the admin dashboard before logging in.
   * **Obfuscated Roles & Statuses**: Protection against database leaks using opaque values (`r_9f83a1b` for Master/Admin, `s_7a3d1e5` for Pending, etc.).
   * **Active Honeypot**: The `/admin` path intercepts unauthorized scanners and bots, redirecting with HTTP 307 to Rick Astley ("Never Gonna Give You Up") on YouTube.
   * **`/coffee` Admin Dashboard with 2FA**: Mandatory Two-Factor Authentication via RFC 6238 TOTP compatible with **Microsoft Authenticator**, provisioned via QR code.

---

### 🚀 Getting Started

#### Prerequisites
* **Rust** 1.85+ (`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`)
* **Loco CLI** (optional): `cargo install loco-cli`

#### Setup & Launch
```bash
# Clone the repository
git clone https://github.com/robertgarciabr/SafraCafe.git
cd SafraCafe

# Run database migrations
cargo loco db migrate

# Start development server
cargo loco start
```
The application will be running at `http://localhost:5150`.
The official production deployment is live at: **`https://safracafe.ronaldohomeserver.com`**

#### Running Tests
```bash
# Run the full suite of 121 automated regression and security tests
cargo test
```

---

### 👤 Author & Creator
Created by **Robert Garcia**:
* **GitHub:** [@robertgarciabr](https://github.com/robertgarciabr)
* **Repository:** [SafraCafé](https://github.com/robertgarciabr/SafraCafe)

---

### 📄 License
This project is licensed under the MIT License.
