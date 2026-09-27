FROM rust:1-slim AS builder
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /usr/src/app
COPY Cargo.toml .
RUN mkdir src && echo "fn main() {}" > src/main.rs && cargo build --release && rm -rf src
COPY src ./src
RUN touch src/main.rs && cargo build --release

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
RUN groupadd -g 10002 mailbkp && useradd -u 10002 -g mailbkp -M -s /usr/sbin/nologin mailbkp
COPY --from=builder --chown=mailbkp:mailbkp /usr/src/app/target/release/mailbkp /usr/local/bin/mailbkp
RUN mkdir -p /data /backups /vols && chown -R mailbkp:mailbkp /data /backups /vols
USER mailbkp
EXPOSE 8090
CMD ["/usr/local/bin/mailbkp"]
