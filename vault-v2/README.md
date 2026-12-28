# Card Vault V2

This is an isolated, unaudited CosmWasm lab candidate. There is no public deployment record for V2. The existing V1 release, Relay and their build workspace remain separate.

One vault address owns the IPI balance and NFTs from the first purchase. A card authorizes an operation. The vault executes it on the collection. When a second card accepts an invitation, it can use the same balance and inventory immediately. Removing a card revokes its authority while the vault keeps the assets. Every active card can spend everything, list or transfer digital NFTs, invite another controller and remove any other member. Each controller needs an independently funded account for transaction fees. V2 grants no sponsorship or invitation funds.

## Build and check

From the repository root with Docker and Linux AMD64 support, run the following command.

```sh
bash vault-v2/check.sh
```

The script pins the optimizer image and uses Rust 1.86.0, a standalone Cargo workspace and a locked dependency graph. It checks formatting, Clippy and tests, generates `vault-v2/schema/ipi-vault-v2.json`, builds `vault-v2/artifacts/ipi_vault_v2.wasm` and verifies [the candidate SHA-256](candidate.sha256). Generated outputs stay local. With a populated Docker image and Cargo registry volume, the dependency checks can run offline.

```sh
CARGO_NET_OFFLINE=true IPI_VAULT_CARGO_CACHE=ipi_nft_optimizer_017_registry bash vault-v2/check.sh
```

The [native Rust tests](tests/vault.rs) use collection doubles with fixture
checksums. They inspect outbound calls and rejection behavior. The
[V2 specification](../openspec/specs/card-vault-v2/spec.md) separates
contract authority from the Wallet's local records.

### Compare Wallet with the candidate

From the Multicards root in the prepared workspace, run
`npm --prefix ../ipi-ecosystem-integration run verify:rom`. The Vault
test compares Wallet's pinned digest with [candidate.sha256](candidate.sha256)
and decodes the deposit and purchase messages. After the build above, the
same test also checks the Wasm bytes and generated execute schema.

The desktop lab can replay signed group actions against the embedded
contract and compare its final membership with [ROM replay](../rom/roster.rs).
For the separate in-memory chain trial with all three Wasm files, follow
`../ipi-ecosystem-integration/tests/nft-wallet/README.md` from the
Multicards root. That trial uses software accounts and simulated chip
proofs. Physical qualification and live deployment require separate evidence.

## Create and verify

Use the following shape for an administrator-free instance. Substitute independently verified addresses on the same chain. Omit `physical` or use `null` to disable the physical release path.

```json
{"expected_chain_id":"<chain ID>","digital":"<IPI Digital address>","physical":"<IPI Objects v2 address>"}
```

The first member is the 20-byte instantiating account. The constructor checks the chain, accepts optional initial aipi, and verifies administrator-free 32-byte collections against the two Wasm checksums in [the contract](src/lib.rs). Multiple instances can share bytecode. Wallet must independently pin the intended collection addresses, vault code and network. Verify the vault has no administrator before funding it. The chain registers its contract info after instantiation, so V2 checks its own administrator on every execution.

## Card operations and custody

The [message types](src/msg.rs) define the API. Only creation can carry initial funds. Attach no funds to any execute message. Use the membership check below when moving personal assets into shared custody. Use decimal strings for aipi, listing IDs, block heights and action sequences. Tokens are identified by their collection and token ID.

| Execute action | Input and effect |
| --- | --- |
| `assert_member` | Empty object. Checks the sender is still a member. Emits action and controller attributes with no state or history change. |
| `invite_card` | `address` of a new 20-byte controller. Up to 32 invitations can be pending per inviter so removal stays bounded. |
| `accept_invitation` | Empty object. The invitee signs and joins with equal authority. |
| `cancel_invitation` | `address` of any pending invitee. |
| `remove_card` | `address` of any active controller. At least one must remain. This cancels that controller's pending invitations. |
| `transfer` | Pay a positive `amount` in aipi to `recipient`. |
| `buy` | `token_id`, `listing_id` and exact `price`. The vault sends its own aipi with the collection call and receives the NFT. |
| `list` | `token_id`, `expected_listing_id`, `price` and `expires_height`. The vault is the seller and receives the proceeds. |
| `cancel` | Cancel the active listing for `token_id` with a positive `expected_listing_id`. |
| `transfer_nft` | Send a digital `token_id` to `recipient` with `expected_listing_id`. The digital collection clears its listing on transfer. |
| `transfer_physical` | Supply `token_id`, `recipient` and `authorization` containing `sequence`, `expires_height` and base64 `signature`. The physical collection verifies the chip action bound to the vault as current owner. |

Transfers accept a 20-byte account address or a different V2 instance with identical code ID, collection addresses, chain and denomination, at least one active member and no upgrade administrator. Address length alone cannot establish that the intended person controls an account. Confirm the recipient before signing. An error in the downstream bank or NFT operation reverts the entire action, including its history entry. The network can still charge gas.

### Review the active offer

The three digital seller actions require `expected_listing_id` as a decimal string. Use the ID from the collection's `listing` query or `"0"` when there is no active offer. Only listing and sending allow zero. For example, `{"cancel":{"token_id":"item-1","expected_listing_id":"7"}}` can cancel only offer 7. The vault queries IPI Digital during execution. Replacement at the same price still creates a new ID. An expired offer counts as absent. A mismatch fails before history or custody changes. A zero value checks absence at execution and cannot detect an intervening sale offer that has already disappeared.

This changes the pre-release V2 message format and Wasm checksum. Rebuild Wallet with the matching release pins. The guard applies to vault actions and leaves the collection API and direct personal transfers unchanged.

### Move personal assets into shared custody

For card deposits and NFT imports, put `{"assert_member":{}}` as an execute message to the verified vault **first** in the same signed transaction. Follow it with the card's bank send or collection transfers to that exact vault address. A separate preliminary query or transaction cannot guard against removal before inclusion. If the card has been removed when the chain executes the batch, its membership check fails and the deposit or transfers do not occur. Gas may still be charged. An ordinary third-party payment or NFT transfer to the vault does not invoke this check.

For older NFTs held at a card address, the current owner must authorize a transfer to the verified V2 address. A physical transfer also requires a fresh proof from the item. Digital transfers cancel active listings. Verify the new owner before offering the item again. Never deposit NFTs into V1 or send physical NFTs to a V2 vault without the matching physical configuration. The sending collection can assign custody directly without checking whether the destination can subsequently release the item. V2 provides no generic execution, receiver callback, arbitrary approvals or rescue for unrelated assets.

## Query and reconcile

For wallet discovery, search indexed transactions by `wasm.card='<card address>'`. The creation event includes the first card. Invitation, acceptance, cancellation and removal events include the affected card. Check the action, card and `_contract_address` together in one successful Wasm event. Other contracts can emit the same attributes. Verify the candidate's immutable code and configuration, then query current membership or invitation before offering access. An index can be incomplete or out of date.

- `config {}` returns `version` equal to `"2"`, the two collection addresses, numeric `member_count`, `chain_id` and `denom` equal to `aipi`.
- `member` and `invitation` take `address` and return the corresponding object or null. `members` and `invitations` return ordered address objects with optional exclusive `start_after` and numeric `limit` (default 30, maximum 100).
- `purchase {"token_id":"item-1"}` returns `purchase` as null or the last successful vault purchase with `listing_id`, `price`, `height` and `controller`. It survives a later sale or return. A direct transfer to the vault cannot create a purchase record.
- `history {}` returns public `entries` in descending order. Pass the last decimal string `id` as exclusive `start_after` and an optional numeric `limit` (default 10, maximum 30). Each entry includes `id`, `height`, `action`, `controller`, and nullable `address`, `token_id` and `amount`.

History tracks creation and successful state-changing vault operations. Membership assertions are absent. External deposits, purchases by others of a listed item, and transfers into the vault can happen without calling it. Reconcile native balances with the bank module, current ownership with the collection's `tokens` and `owner_of` queries, and external sales and prior acquisition details with confirmed chain transactions.
