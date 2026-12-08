# The server image (docs/05 §2): cortex-server and its cortex-extract helper on a slim
# Debian with git and OpenSSH for the Git worker's commits and backup pushes, and the
# public-link web view's built files. Build from the repository root:
# docker build -f deploy/Dockerfile -t cortex-server .

# md-codec's WASM build for the web view (docs/06 §10, One Codec), as
# scripts/build-codec-wasm.mjs makes it: wasm-bindgen-cli at the version Cargo.lock pins,
# then the module and its glue. The workspace loads from its manifests and stub sources.
FROM docker.io/library/rust:1.100-slim-trixie AS codec
WORKDIR /src
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    rustup target add wasm32-unknown-unknown \
    && cargo install wasm-bindgen-cli --version 0.2.130 --locked
COPY Cargo.toml Cargo.lock ./
COPY crates/vault-core/Cargo.toml crates/vault-core/
COPY crates/cortex-mcp/Cargo.toml crates/cortex-mcp/
COPY crates/cortex-server/Cargo.toml crates/cortex-server/
COPY crates/cortex-sync-client/Cargo.toml crates/cortex-sync-client/
COPY crates/github-sync/Cargo.toml crates/github-sync/
COPY crates/app-core/Cargo.toml crates/app-core/
COPY crates/app-bridge/Cargo.toml crates/app-bridge/
COPY crates/spell-check/Cargo.toml crates/spell-check/
COPY src-tauri/Cargo.toml src-tauri/
RUN mkdir -p crates/vault-core/src/bin crates/cortex-mcp/src crates/cortex-server/src src-tauri/src \
        crates/cortex-sync-client/src crates/github-sync/src crates/app-core/src crates/app-bridge/src \
        crates/spell-check/src \
    && touch crates/vault-core/src/lib.rs crates/cortex-mcp/src/lib.rs src-tauri/src/lib.rs \
        crates/cortex-server/src/lib.rs crates/cortex-sync-client/src/lib.rs \
        crates/github-sync/src/lib.rs crates/app-core/src/lib.rs crates/app-bridge/src/lib.rs \
        crates/spell-check/src/lib.rs \
    && echo 'fn main() {}' > crates/vault-core/src/bin/cortex-extract.rs \
    && echo 'fn main() {}' > crates/cortex-server/src/main.rs
COPY crates/md-codec crates/md-codec
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --locked -p md-codec --lib --features wasm --target wasm32-unknown-unknown \
        --profile wasm \
    && wasm-bindgen --target web --out-dir /out/codec --out-name md_codec \
        --remove-name-section --remove-producers-section \
        target/wasm32-unknown-unknown/wasm/md_codec.wasm

# The web view (docs/06 §10, Web View): only what its Vite entry needs, dependencies first
# so they stay cached until the lockfile changes.
FROM docker.io/library/node:24-slim AS webview
WORKDIR /src
COPY package.json yarn.lock ./
RUN --mount=type=cache,target=/usr/local/share/.cache/yarn \
    yarn install --frozen-lockfile --ignore-scripts --network-timeout 600000
COPY vite.config.js webview.html ./
COPY src src
COPY --from=codec /out/codec src/webview/codec
# The codec is built above, so only Vite's half of `yarn build:webview` runs here.
RUN yarn vite build --mode webview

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
COPY crates/github-sync/Cargo.toml crates/github-sync/
COPY crates/md-codec/Cargo.toml crates/md-codec/
COPY crates/app-core/Cargo.toml crates/app-core/
COPY crates/app-bridge/Cargo.toml crates/app-bridge/
COPY crates/spell-check/Cargo.toml crates/spell-check/
COPY src-tauri/Cargo.toml src-tauri/
# Every workspace member needs a manifest and a stub here, or cargo can't load the workspace.
RUN mkdir -p crates/vault-core/src/bin crates/cortex-mcp/src crates/cortex-server/src src-tauri/src \
        crates/cortex-sync-client/src crates/github-sync/src crates/md-codec/src crates/app-core/src \
        crates/app-bridge/src crates/spell-check/src \
    && touch crates/vault-core/src/lib.rs crates/cortex-mcp/src/lib.rs src-tauri/src/lib.rs \
        crates/cortex-server/src/lib.rs crates/cortex-sync-client/src/lib.rs \
        crates/github-sync/src/lib.rs crates/md-codec/src/lib.rs crates/app-core/src/lib.rs \
        crates/app-bridge/src/lib.rs crates/spell-check/src/lib.rs \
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
        crates/github-sync/src/lib.rs crates/cortex-server/src/main.rs crates/vault-core/src/bin/cortex-extract.rs \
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
# Read-only to the server: owned by root.
COPY --from=webview /src/dist-webview /app/webview
USER cortex
# The public listener opens only with CORTEX_PUBLIC_LINKS=true.
ENV CORTEX_DATA_DIR=/data \
    CORTEX_LISTEN=0.0.0.0:8080 \
    CORTEX_PUBLIC_LISTEN=0.0.0.0:8081 \
    CORTEX_WEBVIEW_DIR=/app/webview \
    RUST_LOG=info
VOLUME /data
EXPOSE 8080 8081
ENTRYPOINT ["cortex-server"]
CMD ["serve"]
