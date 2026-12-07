# The server image (docs/05 §2): cortex-server and its cortex-extract helper on a slim
# Debian with git and OpenSSH for the Git worker's commits and backup pushes. Build from
# the repository root: docker build -f deploy/Dockerfile -t cortex-server .

FROM docker.io/library/rust:1.100-slim-trixie AS build
WORKDIR /src

# Dependencies first, from the manifests and stub sources, so they build once and stay
# cached until a manifest changes. Only cortex-server's dependencies are downloaded, never
# the desktop app's; the registry and target folders are cache mounts.
COPY Cargo.toml Cargo.lock ./
COPY crates/vault-core/Cargo.toml crates/vault-core/
COPY crates/cortex-mcp/Cargo.toml crates/cortex-mcp/
COPY crates/cortex-server/Cargo.toml crates/cortex-server/
COPY crates/cortex-sync-client/Cargo.toml crates/cortex-sync-client/
COPY src-tauri/Cargo.toml src-tauri/
RUN mkdir -p crates/vault-core/src/bin crates/cortex-mcp/src crates/cortex-server/src src-tauri/src \
        crates/cortex-sync-client/src \
    && touch crates/vault-core/src/lib.rs crates/cortex-mcp/src/lib.rs src-tauri/src/lib.rs \
        crates/cortex-server/src/lib.rs crates/cortex-sync-client/src/lib.rs \
    && echo 'fn main() {}' > crates/vault-core/src/bin/cortex-extract.rs \
    && echo 'fn main() {}' > crates/cortex-server/src/main.rs
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p cortex-server --bin cortex-server

COPY crates crates
# The stubs' build outputs are older than the real sources, so cargo rebuilds only these.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    touch crates/vault-core/src/lib.rs crates/cortex-mcp/src/lib.rs crates/cortex-server/src/lib.rs \
        crates/cortex-server/src/main.rs crates/vault-core/src/bin/cortex-extract.rs \
    && cargo build --release --locked -p cortex-server --bin cortex-server \
    && cargo build --release --locked -p vault-core --bin cortex-extract \
    && mkdir /out \
    && cp target/release/cortex-server target/release/cortex-extract /out/

FROM docker.io/library/debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates git openssh-client \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home --home-dir /home/cortex cortex \
    && mkdir /data \
    && chown cortex:cortex /data
# The extractor sits beside the server, where vault-core looks for it.
COPY --from=build /out/cortex-server /out/cortex-extract /usr/local/bin/
USER cortex
ENV CORTEX_DATA_DIR=/data \
    CORTEX_LISTEN=0.0.0.0:8080 \
    RUST_LOG=info
VOLUME /data
EXPOSE 8080
ENTRYPOINT ["cortex-server"]
CMD ["serve"]
