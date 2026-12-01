# syntax=docker/dockerfile:1
# The release hub as an image: the Rust binary `vdp-release-ui` and the built frontend, served by `release serve`.
#
# Build context: the parent `src/` folder (`docker build -f release-ui/Dockerfile -t release-ui:local ..`, or via
# `compose.yaml`): the path dependencies of Cargo.toml point into ../vaultspeed-framework/ and ../vdp-rust-utils/.

ARG RUST_VERSION=1.96
ARG NODE_IMAGE=node:24-slim
# Same glibc as the rust:*-trixie build stage.
ARG RUNTIME_IMAGE=debian:trixie-slim

# ── frontend: SvelteKit static build ─────────────────────────────────────────────────────────────────────────────
FROM ${NODE_IMAGE} AS frontend
WORKDIR /app
COPY release-ui/frontend/package.json release-ui/frontend/package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci
COPY release-ui/frontend/ ./
RUN npm run build

# ── backend: cargo release build ─────────────────────────────────────────────────────────────────────────────────
# rust-toolchain.toml is not copied: the image's own toolchain is the pinned one, and it would ask for clippy/rustfmt.
FROM rust:${RUST_VERSION}-trixie AS build
# Limit the parallelism on a busy host (the framework crates bring tree-sitter, which compiles C).
# Not named CARGO_BUILD_JOBS: an ARG is an environment variable inside RUN, and cargo rejects an empty one.
ARG BUILD_JOBS=
WORKDIR /src/release-ui
COPY release-ui/Cargo.toml release-ui/Cargo.lock ./
COPY release-ui/crates crates
COPY vaultspeed-framework /src/vaultspeed-framework
COPY vdp-rust-utils /src/vdp-rust-utils
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/cargo-target \
    CARGO_TARGET_DIR=/cargo-target cargo build --release --locked ${BUILD_JOBS:+-j $BUILD_JOBS} -p vdp-release-ui-cli \
 && install -D /cargo-target/release/vdp-release-ui /out/vdp-release-ui

# ── runtime ──────────────────────────────────────────────────────────────────────────────────────────────────────
FROM ${RUNTIME_IMAGE}
# git and ssh: the hub clones and pushes with the git CLI. curl: the healthcheck.
RUN apt-get update \
 && apt-get install -y --no-install-recommends git openssh-client ca-certificates curl \
 && rm -rf /var/lib/apt/lists/*
# The hub runs as an unprivileged user. Its uid/gid default to the usual first host user so that a mounted ~/.ssh-like
# folder is readable (ssh refuses keys that belong to someone else); `make setup` passes the real ones.
ARG HUB_UID=1000
ARG HUB_GID=1000
RUN groupadd -g "$HUB_GID" hub \
 && useradd -m -u "$HUB_UID" -g "$HUB_GID" -s /usr/sbin/nologin hub \
 && install -d -o hub -g hub /data/dbt-vdp /data/vaultspeed /data/state \
 && install -d -m 700 -o hub -g hub /home/hub/.ssh
COPY --from=build /out/vdp-release-ui /usr/local/bin/vdp-release-ui
COPY --from=frontend /app/build /opt/release-ui/ui
USER hub
ENV HOME=/home/hub
EXPOSE 8765
HEALTHCHECK --interval=10s --timeout=3s --start-period=5s --retries=3 \
  CMD curl -fsS -o /dev/null http://127.0.0.1:8765/api/v1/status || exit 1
# Settings: [release_hub] etc. from the file named by $VDP_CONFIG (compose.yaml mounts it); secrets from the environment.
ENTRYPOINT ["vdp-release-ui"]
CMD ["--no-vault", "release", "serve", "--bind", "0.0.0.0", "--port", "8765", "--ui-dir", "/opt/release-ui/ui"]
