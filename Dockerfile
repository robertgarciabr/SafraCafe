# Etapa 1: Build
FROM rust:1-slim AS builder

WORKDIR /usr/src/app

# Instala dependências nativas para buildar (openssl, sqlite3, etc)
RUN apt-get update && \
    apt-get install -y pkg-config libssl-dev libsqlite3-dev build-essential

# Cache de dependências: copia só os manifestos primeiro e builda com
# código-fonte fake, pra que o Docker reaproveite essa camada (todas as
# dependências já compiladas) em builds futuros onde só o código muda,
# sem precisar recompilar tudo do zero (45-55min numa VM e2-small).
COPY Cargo.toml Cargo.lock ./
COPY migration/Cargo.toml ./migration/Cargo.toml
RUN mkdir -p src/bin migration/src && \
    echo "fn main() {}" > src/bin/main.rs && \
    echo "" > src/lib.rs && \
    echo "" > migration/src/lib.rs && \
    cargo build --release && \
    rm -rf src migration/src

# Agora copia o código real e compila de verdade. Só essa camada invalida
# quando o código muda; as dependências acima ficam cacheadas.
COPY . .
RUN touch src/lib.rs src/bin/main.rs migration/src/lib.rs && \
    cargo build --release

# Etapa 2: Runtime
FROM debian:trixie-slim

WORKDIR /usr/app

# Instala dependências de runtime e cria usuário não-root (Prevenção de Container Escape)
RUN apt-get update && \
    apt-get install -y ca-certificates libsqlite3-0 sqlite3 && \
    rm -rf /var/lib/apt/lists/* && \
    groupadd -g 10001 safracafe && \
    useradd -u 10001 -g safracafe -m -s /bin/bash appuser

# Copia o binário compilado
COPY --from=builder --chown=appuser:safracafe /usr/src/app/target/release/safracafe-cli /usr/app/safracafe

# Copia pastas de config, assets e migrations necessárias pro Loco
COPY --from=builder --chown=appuser:safracafe /usr/src/app/config /usr/app/config
COPY --from=builder --chown=appuser:safracafe /usr/src/app/assets /usr/app/assets

# Configura diretório de trabalho e pasta de dados com permissões adequadas
RUN mkdir -p /usr/app/data && chown -R appuser:safracafe /usr/app

# Muda para usuário não-privilegiado
USER appuser

# Configura a porta
ENV PORT=8080
ENV LOCO_ENV=production

EXPOSE 8080

CMD ["/usr/app/safracafe", "start"]
