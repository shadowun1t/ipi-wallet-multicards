#!/usr/bin/env bash
# Build the isolated V2 lab candidate. No node, keys, deployment or V1 build involved.
set -euo pipefail
cd "$(dirname "$0")"
image=ipi-vault-v2-check:0.17.0
docker build --platform linux/amd64 -t "$image" .
docker run --rm --platform linux/amd64 \
  --mount "type=bind,source=$PWD,target=/code" \
  --mount type=volume,source=ipi_vault_v2_targets,target=/target \
  --mount "type=volume,source=${IPI_VAULT_CARGO_CACHE:-ipi_vault_v2_registry},target=/usr/local/cargo/registry" \
  --env CARGO_TARGET_DIR=/target --env "CARGO_NET_OFFLINE=${CARGO_NET_OFFLINE:-false}" \
  --entrypoint sh "$image" -ec '
    cargo fmt --all -- --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked
    cargo run --locked --example schema
    chown -R "$1:$2" schema
    cargo build --lib --release --locked --target wasm32-unknown-unknown
    mkdir -p artifacts
    wasm-opt -Oz --converge /target/wasm32-unknown-unknown/release/ipi_vault_v2.wasm -o artifacts/ipi_vault_v2.wasm
    chown -R "$1:$2" artifacts
    sha256sum -c candidate.sha256
  ' sh "$(id -u)" "$(id -g)"
