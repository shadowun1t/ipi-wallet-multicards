<p align="center">
  <a href="#ipi-card-vault--shared-wallet-for-multiple-cards"><img src="docs/assets/multicards-mark.svg" width="208" alt="Several physical IPI cards connected to a single vault"></a>
  &nbsp;&nbsp;&nbsp;&nbsp;
  <a href="#ipi-payment-relay--five-hop-payment-forwarding"><img src="docs/assets/privacy-relay-mark.svg" width="208" alt="An anonymized figure surrounded by five payment relays"></a>
</p>

<h1 align="center">IPI Wallet Multicards</h1>

**Card Vault** gives several physical IPI cards control of one on-chain
balance. **Payment Relay** forwards a payment through five contracts so the
recipient sees the last relay as the sender of the final bank transfer.

> **Unaudited testnet software.** Use only test funds. Any active card can
> spend the entire vault balance. Anyone can trace the complete payment route,
> including the vault, controller, recipient, amount and payment ID.

This Rust workspace contains the two CosmWasm contracts, tests, optimized Wasm
files and deployment records. The contracts run on-chain. The separate
`ipi-wallet` desktop app prepares transactions signed with the card. Card
firmware and issuance are maintained separately.

## Shared NFT custody in the lab

[Card Vault V2](vault-v2/README.md) is a standalone candidate for a stable
shared owner of IPI, IPI Digital purchases and optional physical NFTs.
It has its own build and [specification](openspec/specs/card-vault-v2/spec.md).
Controllers pay their own fees. There is no V2 deployment in these records.
Keep NFTs away from V1 because V1 has no NFT release operation. The rest
of this page describes the original Card Vault and Payment Relay.

## Wallet application rules

The local `ipi-rom` host compiles [the Rust modules in this repository](rom/mod.rs)
into the desktop runtime. Running `cargo test --workspace` here exercises the
V1 contracts. Use the [separate V2 build](vault-v2/README.md#build-and-check)
for the candidate and the integration command below for the client rules.

[Roster actions](rom/roster.rs)
evaluate membership, invitations and removals, including the replay of
verified lab records. [Plans](rom/plan.rs) check balances, gas, price,
listing identity, expiry and import batches. [Inventory](rom/inventory.rs)
selects verified ownership and history. [Submission](rom/submission.rs)
checks the signing snapshot and controls acknowledgement after timeout.
The [V1 controller checks](rom/controllers.rs) cover legacy grants and fees
without enabling the retired deployment. These actions run in memory.

## Local wallet recovery

The [vault-links ROM Resource](rom/mod.rs) stores the local link, pending
transaction hash, timeout and optional invitee. Wallet's
`electron/shared-store.ts` imports the old JSON on first access to each
deployment and card. Close Wallet before
backing up the entire `shared-wallets/` directory, including `links.sqlite`. Legacy
JSON remains a historical snapshot. Do not mix older clients with this database.

From this repository in a prepared IPI source workspace, run the following
checks. The integration command builds the host using Rust 1.99. It checks
one-aipi fee boundaries, listing changes, interrupted receipt archives and
the public five-hop receipt against both desktop clients.

```sh
npm --prefix ../ipi-ecosystem-integration run verify:rom
(cd ../ipi-wallet && npx --no-install vitest run electron/shared-store-rom.test.ts electron/shared-wallet.test.ts electron/vault-feegrant.test.ts)
```

These checks use simulated node replies. The link database cannot grant
membership or authorize payment. The deployed contracts retain authority.

## Historical IPI Testnet deployment

The `ipi-testnet-1` network has been retired. The records below preserve
the deployment history and wallet settings for that chain. Verify a fresh
deployment before configuring another network.

| Contract | Record for `ipi-testnet-1` | Historical wallet configuration |
| --- | --- | --- |
| Card Vault | [Verified deployment](deployments/ipi-testnet-1.json) with `Everybody` instantiate permission and an admin-free test instance | `IPI_CARD_VAULT_CODE_ID=2` |
| Payment Relay | [Deployment template](deployments/ipi-testnet-1-payment-relay.template.json) with no confirmed store transaction or code ID | Leave `IPI_PAYMENT_RELAY_CODE_ID` unset until the full route is verified |

The vault record includes the store transaction, code checksum, test address,
initial member and fee grant. Code IDs and addresses are chain-specific.
Deploying on another network, including Mainnet, requires storing and
verifying both artifacts again.

## IPI Card Vault — shared wallet for multiple cards

The following V1 and Relay examples describe the contract interfaces.
The R1 Finance Wallet disables both paths. Finance code ID 2 identifies
the digital collection. It cannot be used as a vault.

Use the **vault address** to receive shared funds. Each card keeps its own
private key and signs as a separate controller address. The contract stores
addresses and checks membership.

**One signature is enough.** The creator and every other member have equal
powers. Whoever has an active card and its credentials can transfer the full
balance, add a controller or remove another member. Review the address before
inviting a card. Pending invitations belong to the vault and survive removal
of the inviter.

### Create and manage a vault

Instantiate with `{}` and no administrator. The sender becomes the first
member. Optional initial funds must be in `aipi`. Keep enough in the vault for
invitations and fees. Attach **no funds** to any vault execute message.

Each row below is one [execute message](card-vault/src/msg.rs). Replace the
abbreviated addresses in all examples with valid addresses for the network.

| Message | Who signs and what happens |
| --- | --- |
| `{"invite_card":{"address":"ipi1..."}}` | A member invites an address with no membership or pending invitation. The vault sends it `1 aipi` and grants a fee allowance. |
| `{"accept_invitation":{}}` | The invited address accepts for itself and gains full membership. |
| `{"cancel_invitation":{"address":"ipi1..."}}` | Any member can cancel a pending invitation and revoke its grant. |
| `{"remove_card":{"address":"ipi1..."}}` | Any member can remove a member, including itself, and revoke its grant. At least one member must remain. |
| `{"transfer":{"recipient":"ipi1...","amount":"123"}}` | A member pays the recipient directly from the vault. Encode the positive integer amount in `aipi` as a decimal string. |

The [fee grants](card-vault/src/feegrant.rs) allow only
`/cosmwasm.wasm.v1.MsgExecuteContract`. This limits the message type while
leaving the target contract and action unrestricted. The invitation allowance
is capped at `2400000000000000 aipi`. Acceptance replaces it with a member
allowance without a spending cap. Cancellation leaves the initial `1 aipi`
with the invitee.

A sponsored acceptance must leave a positive allowance after the fee.
If only the exact fee remains, a funded controller can pay for acceptance
itself. The chain deletes an exhausted grant during fee deduction, before
the vault can revoke and replace it. Spending the final fee on a sponsored
retry charges the vault but leaves the invitation pending without a grant.
If the grant is already missing, both acceptance and cancellation fail
after charging fees. Wallet checks the invitee's grant before either action.

### Check membership

| Smart query | Response |
| --- | --- |
| `{"config":{}}` | `denom` and `member_count` |
| `{"member":{"address":"ipi1..."}}` | `member` containing the address or `null` |
| `{"invitation":{"address":"ipi1..."}}` | `invitation` containing the address or `null` |
| `{"members":{"start_after":null,"limit":30}}` | `members` in ascending address order |
| `{"invitations":{"start_after":null,"limit":30}}` | `invitations` in ascending address order |

For the next page, set `start_after` to the last address returned. The cursor
is exclusive. Both lists default to 30 entries and allow up to 100 per page.

## IPI Payment Relay — five-hop payment forwarding

**The route is public.** Forwarding changes the immediate sender shown to
the recipient. It provides no cryptographic anonymity or mixing. The five
events link the full route to a payment ID.

### Set up five instances

An active controller instantiates the same verified relay code five times
without funds or an administrator. Supply the vault address and use each
slot from `0` to `4` once.

```json
{"vault":"ipi1...","slot":0}
```

Check every instance with `{"config":{}}`. Verify the expected `vault`,
the distinct `slot`, `denom` of `aipi` and `relay_count` of `5`. Independently
check each instance's code ID and absence of an administrator on-chain.

### Forward a payment

The legacy payment flow submits two execute messages in **one transaction**.

1. An active controller calls the vault's `transfer` with its own address as
   recipient and the exact payment amount.
2. That controller calls `forward` on the first relay, attaching the entire
   amount as one positive `aipi` coin. The `route` lists the other four relays
   in forwarding order. The wallet can shuffle the five slots.

```json
{
  "forward": {
    "controller": "ipi1controller...",
    "route": ["ipi1relay1...", "ipi1relay2...", "ipi1relay3...", "ipi1relay4..."],
    "recipient": "ipi1recipient...",
    "payment_id": "0000000000000000000000000000000000000000000000000000000000000000"
  }
}
```

Use a 64-character lowercase hexadecimal `payment_id`. The [relay
contract](payment-relay/src/contract.rs) checks controller membership and
rejects duplicate addresses or slots. Each subsequent sender must be a relay
with matching code ID and vault, and no administrator. Each hop forwards the
full coin. The fifth relay sends it to the recipient. A failed hop rolls back
the transfers in the transaction.

> **Never send a regular bank transfer to a relay.** A relay forwards only
> funds attached to `forward`. It has no recovery function. A direct deposit
> can remain there permanently.

## Build and test locally

OpenSpec covers [Card Vault V1](openspec/specs/card-vault/spec.md),
[Card Vault V2](openspec/specs/card-vault-v2/spec.md) and
[Payment Relay](openspec/specs/payment-relay/spec.md). With the OpenSpec CLI
installed, run `openspec validate --all --strict --no-interactive` from the
repository root to check the specifications.

Use Rust `1.85.0` as pinned in [rust-toolchain.toml](rust-toolchain.toml).
From the repository root, install the toolchain and run the workspace checks.

```sh
rustup toolchain install 1.85.0 --profile minimal --target wasm32-unknown-unknown --component rustfmt,clippy
cargo fmt --all -- --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked --release --target wasm32-unknown-unknown
```

To focus on one contract or print the simulated payment receipt, run the
corresponding command.

```sh
cargo test --locked -p ipi-card-vault
cargo test --locked -p ipi-payment-relay
cargo test --locked -p ipi-payment-relay --test vault_route -- --nocapture
```

The [route test](payment-relay/tests/vault_route.rs) runs both contracts
without a node. It adds a second controller, checks rollback on a short
route, pays through five shuffled slots and checks rejection after removal.
It compares the five events with a [synthetic receipt](payment-relay/tests/fixtures/vault-route.json)
that clients can replay. The simulation accepts fee grants without charging
fees. Verify actual fee accounting on the target chain.

### Offline Card Vault fee accounting

With the matching `ipi-tokenomy` checkout beside this repository, run
`bash tests/verify-vault.sh`. The [test](tests/vault_feegrant_test.go)
uses the sibling chain's Go module with read-only dependencies. It requires a
C compiler, the cached Go 1.26.11 toolchain and the chain module cache. Set
`IPI_GO` to an installed Go executable if needed.

The runner checks the tracked Card Vault Wasm checksum and executes signed
blocks in a temporary in-memory IPI application. Three ephemeral accounts
exercise invitation, cancellation, acceptance, payment and removal. The
test checks exact vault, controller and fee collector balances, the spending
limit on the invitation, rejection of sponsored bank sends and the loss of
both sponsorship and spending authority after removal. It also checks
the exact allowance query response used by Wallet and compares a sponsored
retry with controller-paid acceptance when only one fee remains. It uses
no node, real cards or deployed accounts. Check the target deployment separately.

## Verify the deployment artifacts

Use Python 3.11+, the pinned Rust toolchain and Docker with Linux AMD64 support
to run the same checks as [CI](.github/workflows/ci.yml).

```sh
python3 -B -m unittest discover -s tests -p test_reproduce_wasm.py
python3 -B tests/reproduce_wasm.py
```

The [verification script](tests/reproduce_wasm.py) stages each contract as a
standalone package with the workspace release profile. Cargo prunes unused
lock entries offline. Every remaining package, checksum and dependency must
match the workspace lock. The script runs the digest-pinned
`cosmwasm/optimizer:0.16.1` on both packages explicitly and compares fresh
outputs byte for byte with the tracked files. Use the tracked files for deployment.

The optimizer's workspace discovery only includes members under `contracts/`.
The original releases also embed source paths relative to each package and
Rust line numbers. Moving a declaration, even by editing a comment above it,
can change the resulting Wasm.

| Contract source | Tracked Wasm | Size | SHA-256 |
| --- | --- | ---: | --- |
| [Card Vault](card-vault/src) | [ipi_card_vault.wasm](contracts/multicarding/ipi_card_vault.wasm) | 228947 B | `fcb5a4653163ca4e3613390bb93c009da1fc49541db21bb11fdea5f64bfec454` |
| [Payment Relay](payment-relay/src) | [ipi_payment_relay.wasm](contracts/anonymization/ipi_payment_relay.wasm) | 236954 B | `3ce3c4124544daf100f483110be4c5c9093d4f035fe14259bd2e3ceaef761553` |

```sh
(cd contracts/multicarding && sha256sum --check checksums.txt)
(cd contracts/anonymization && sha256sum --check checksums.txt)
```

**Stop on any checksum mismatch.** Both contracts hard-code `aipi`. A change
of denomination requires new artifacts. Instances without an administrator
cannot be upgraded by migration. A new release needs new code and instances.

### Operator checklist

1. Use a synchronized node and a separate funded operator account. Never use
   a validator consensus key. Verify the chain ID, native `aipi`, CosmWasm 2.x
   with `cosmwasm_2_0`, protobuf `Any` and the `feegrant` module.
2. Store each verified file once with `Everybody` instantiate permission.
   Wait for confirmation and check execution code `0`. Record the transaction
   hash, height, code ID and permission. Match the on-chain SHA-256 against
   the corresponding `checksums.txt`.
3. Instantiate without administrators and verify the code IDs and configs.
   Check the vault's first member and restricted grant.
4. Verify all five relay slots with a test payment. Check all five public
   events, the exact recipient balance increase and zero balances on all
   relays before and after the payment.
5. Save the evidence in [deployments](deployments) and independently verify
   the records before configuring the wallet for that chain.

## Security and license

Read [SECURITY.md](SECURITY.md) before reporting an issue. Keep passwords,
private keys, recovery credentials and private logs out of reports.
The source and artifacts are licensed under [Apache 2.0](LICENSE).
