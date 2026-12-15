#!/usr/bin/env bash
# Run only against the sibling IPI application and the tracked Card Vault artifact.
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
chain="$root/../ipi-tokenomy/lab/r1_native/chain"
if [[ ! -f "$chain/go.mod" ]]; then
  echo "Missing sibling ipi-tokenomy/lab/r1_native/chain checkout" >&2
  exit 1
fi

export GOWORK=off GOPROXY=off GONOPROXY=none GOENV=off GOTELEMETRY=off GOFLAGS=
if [[ -n "${IPI_GO:-}" ]]; then
  export GOTOOLCHAIN="${GOTOOLCHAIN:-local}"
else
  # The Go resolver requires the cached toolchain's checksum, even offline.
  if [[ "${GOSUMDB:-}" == off ]]; then unset GOSUMDB; fi
  export GOTOOLCHAIN="${GOTOOLCHAIN:-go1.26.11}"
fi
export IPI_VAULT_TEST_WASM="$root/contracts/multicarding/ipi_card_vault.wasm"
(cd "$root/contracts/multicarding" && sha256sum --check checksums.txt)
cd "$chain"
exec "${IPI_GO:-go}" test -mod=readonly -p 2 -count=1 -timeout=90s -v "$root/tests/vault_feegrant_test.go"
