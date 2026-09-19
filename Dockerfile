# Etapa 1: Build
FROM rust:1-slim AS builder

WORKDIR /usr/src/app

# Instala dependências nativas para buildar (openssl, sqlite3, etc)
RUN apt-get update && \
    apt-get install -y pkg-config libssl-dev libsqlite3-dev build-essential

# Copia os arquivos
COPY . .

# Compila para release
RUN cargo build --release

# Etapa 2: Runtime
FROM debian:bookworm-slim

WORKDIR /usr/app

# Instala dependências de runtime
RUN apt-get update && \
    apt-get install -y ca-certificates libsqlite3-0 && \
    rm -rf /var/lib/apt/lists/*

# Copia o binário compilado
COPY --from=builder /usr/src/app/target/release/safracafe-cli /usr/app/safracafe

# Copia pastas de config, assets e migrations necessárias pro Loco
COPY --from=builder /usr/src/app/config /usr/app/config
COPY --from=builder /usr/src/app/assets /usr/app/assets

# Configura a porta
ENV PORT=8080
ENV LOCO_ENV=production

EXPOSE 8080

CMD ["/usr/app/safracafe", "start"]
