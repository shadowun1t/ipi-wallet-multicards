"""Rebuild both deployed contracts in their original standalone package layout."""

import hashlib
import shutil
import subprocess
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
IMAGE = (
    "cosmwasm/optimizer:0.16.1@sha256:"
    "b9c92b2900b7ebaab3499203615c1b8589592bc557355ed3432e48851ffde69e"
)
CONTRACTS = {
    "card-vault": Path("contracts/multicarding/ipi_card_vault.wasm"),
    "payment-relay": Path("contracts/anonymization/ipi_payment_relay.wasm"),
}


def read_toml(path):
    with path.open("rb") as stream:
        return tomllib.load(stream)


def metadata(directory, flag):
    subprocess.run(
        ["cargo", "metadata", "--format-version=1", flag],
        cwd=directory, check=True, stdout=subprocess.DEVNULL,
    )


def locked_packages(lock):
    packages = {}
    for item in lock["package"]:
        key = (item["name"], item["version"], item.get("source"), item.get("checksum"))
        packages[key] = set(item.get("dependencies", ()))
    return packages


def verify_lock(member, workspace, projected):
    # Cargo drops unreachable packages and the dev dependencies of path
    # dependencies, e.g. Vault's cw-multi-test when building Relay.
    for package, dependencies in projected.items():
        if package not in workspace or not dependencies <= workspace[package]:
            raise ValueError(f"{member} changed locked package {package[0]}")


def prepare(root, stage):
    manifest = (root / "Cargo.toml").read_text()
    workspace = tomllib.loads(manifest)
    if set(workspace["workspace"]["members"]) != set(CONTRACTS):
        raise ValueError("Update the release checks for the workspace members")
    # Copy the release settings verbatim. Reject unrelated sections in the tail.
    profile = manifest[manifest.index("[profile.release]"):]
    if tomllib.loads(profile) != {"profile": workspace["profile"]}:
        raise ValueError("Expected the release profile at the end of Cargo.toml")

    # Prime Cargo's cache and reject a stale workspace lock before staging.
    metadata(root, "--locked")
    locked = locked_packages(read_toml(root / "Cargo.lock"))
    shutil.copyfile(root / "rust-toolchain.toml", stage / "rust-toolchain.toml")
    for member in CONTRACTS:
        package = stage / member
        package.mkdir()
        shutil.copytree(root / member / "src", package / "src")
        member_manifest = (root / member / "Cargo.toml").read_text()
        (package / "Cargo.toml").write_text(member_manifest + "\n" + profile)
        shutil.copyfile(root / "Cargo.lock", package / "Cargo.lock")

    # Relay depends on Vault in tests, so both packages must already exist.
    for member in CONTRACTS:
        package = stage / member
        metadata(package, "--offline")
        verify_lock(member, locked, locked_packages(read_toml(package / "Cargo.lock")))
    (stage / "artifacts").mkdir()


def optimize(stage):
    # The optimizer only auto-discovers workspace members below contracts/.
    # Build each standalone manifest explicitly to retain the release source paths.
    subprocess.run(
        [
            "docker", "run", "--rm", "--platform=linux/amd64",
            "--mount", f"type=bind,source={stage},target=/code,readonly",
            "--mount", f"type=bind,source={stage / 'artifacts'},target=/code/artifacts",
            "--entrypoint", "sh", IMAGE, "-ec",
            """
            toolchain=1.85.0-x86_64-unknown-linux-musl
            rustup toolchain install "$toolchain" --profile minimal --target wasm32-unknown-unknown --no-self-update
            rustup default "$toolchain"
            cd /code
            for package in "$@"; do
                /usr/local/bin/optimize.sh "$package"
            done
            """,
            "sh", *CONTRACTS,
        ],
        check=True,
    )


def compare(root, stage):
    verified = {}
    for release in CONTRACTS.values():
        built = stage / "artifacts" / release.name
        if built.is_symlink() or not built.is_file() or built.stat().st_size == 0:
            raise ValueError(f"Optimizer produced no {release.name}")
        data = built.read_bytes()
        if data != (root / release).read_bytes():
            raise ValueError(f"Rebuilt {release.name} differs from {release}")
        verified[release.name] = hashlib.sha256(data).hexdigest()
    return verified


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="ipi-wasm-") as directory:
        stage = Path(directory)
        prepare(ROOT, stage)
        optimize(stage)
        for name, digest in compare(ROOT, stage).items():
            print(f"{name} verified, SHA-256 {digest}")
