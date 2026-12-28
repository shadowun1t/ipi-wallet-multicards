# Card Vault V2 Specification

## Purpose

Keep one on-chain owner for native IPI, digital NFT purchases and optional physical NFT custody across changes of controller cards. This standalone lab package has a separate lockfile, generated schema and artifact. The existing Card Vault and Payment Relay keep their original interfaces and release records.

## Requirements

### Requirement: Stable shared owner

The contract SHALL bind the supplied chain ID to the executing chain, its first 20-byte controller to the sender, and its collection addresses to immutable 32-byte contracts with the corresponding pinned IPI Digital and optional IPI Objects v2 checksums. It SHALL accept only aipi at creation. Execution SHALL reject a changed chain, a vault with an upgrade administrator and all attached funds. The contract SHALL issue no fee sponsorship.

#### Scenario: Creation with untrusted code

- **WHEN** a collection has an administrator or the physical bytecode is supplied for the digital collection
- **THEN** creation fails

#### Scenario: A second controller joins

- **WHEN** an invited address accepts
- **THEN** the vault address, balance, NFT ownership and purchase history remain in place
- **AND** the new member gains the same authority as the first member

### Requirement: Membership and revocation

Any active member SHALL be able to invite a new 20-byte account, cancel pending invitations or remove members while retaining at least one member. Duplicate invitations and invitations for active members SHALL fail. Only the invitee SHALL be able to accept. Removal SHALL invalidate invitations issued by the removed address. Each inviter SHALL have at most 32 pending invitations.

#### Scenario: A controller rejoins after removal

- **WHEN** an inviter is removed and subsequently readmitted
- **THEN** the old invitations remain invalid
- **AND** invitations issued by other active members remain usable

### Requirement: Atomic membership check for deposits

The contract SHALL accept `assert_member {}` only from active members under the same chain, immutability and zero-funds checks as other controller actions. A successful assertion SHALL emit action and controller attributes and leave vault state and history unchanged.

#### Scenario: Controller removal between review and execution

- **WHEN** a signed transaction starts with an assertion by a removed controller and then attempts a personal deposit or NFT import
- **THEN** the assertion fails before the bank or collection transfer can take effect

### Requirement: Controller discovery

The contract SHALL expose single membership and invitation queries and paginated lists in ascending address order with an exclusive cursor, default 30 and maximum 100. Creation, invitation, acceptance, cancellation and removal SHALL emit a `card` attribute identifying the affected card in the same Wasm event as the action.

#### Scenario: An existing card opens the wallet on another device

- **WHEN** the local transaction index is searched by the first controller's address
- **THEN** the creation event identifies the vault address and first card under the same index key used for later membership events
- **AND** current membership remains authoritative after a removal

#### Scenario: An invitation is accepted

- **WHEN** a card accepts a pending invitation
- **THEN** its address appears among members and disappears from pending invitations

### Requirement: Fixed asset actions

Any one member SHALL be able to transfer positive aipi amounts, buy an IPI Digital token with a positive price and listing ID, list, cancel, transfer a digital token or submit a physical transfer with chip authorization. The vault SHALL call the pinned collection as buyer or owner and fund purchases from its own balance. It SHALL reject arbitrary contract calls and unexpected fields.

#### Scenario: The digital collection rejects a purchase

- **WHEN** the listing has changed, the payment is wrong or the transfer of proceeds fails
- **THEN** the entire purchase rolls back, including the vault's local purchase and history records

#### Scenario: A physical NFT leaves custody

- **WHEN** an active member submits the action sequence, expiry and signature
- **THEN** the vault forwards the exact authorization to the pinned physical contract for verification
- **AND** a missing collection, unavailable authorization or invalid proof prevents the transfer

### Requirement: Match the reviewed offer at execution

The vault SHALL require `expected_listing_id` for `list`, `cancel` and `transfer_nft`. It SHALL query the pinned digital collection for the token during execution. Zero SHALL require no active listing and SHALL be invalid for cancellation. A positive ID SHALL match a live listing for this token and vault. The vault SHALL keep this check local to its own API.

#### Scenario: Another card relists at the same price

- **WHEN** a signed cancellation references a listing that has since been replaced at the same price
- **THEN** the vault refuses the transaction and leaves the replacement and history unchanged

#### Scenario: An offer expires

- **WHEN** the current block reaches the offer expiry
- **THEN** the former ID is invalid and a new listing or transfer can use zero

### Requirement: Transfer destinations

Transfer destinations SHALL be 20-byte account addresses or distinct administrator-free V2 vaults with the same code ID, chain, denomination and collection addresses and at least one controller.

#### Scenario: Incompatible vault

- **WHEN** a controller selects a target vault with a different physical collection
- **THEN** the vault refuses the transfer without changing ownership or history

### Requirement: Shared activity and last purchase

Creation and each successful state-changing action SHALL record a public entry with a monotonic ID, height, action, controller and applicable address, token ID and amount. History SHALL use newest-first order and an exclusive cursor, default 10 and maximum 30. The purchase query SHALL return null or the last vault purchase of a digital token with listing ID, price, height and controller. Current ownership SHALL be read from the collection.

#### Scenario: An NFT leaves and later returns by transfer

- **WHEN** a previously purchased token is transferred out and later returned without a purchase
- **THEN** the last purchase record still describes the original buy
- **AND** no new purchase is attributed to the inbound transfer

### Requirement: Local link and pending submission

The local ROM Resource SHALL preserve one routing link per deployment and controller and prevent replacing an outstanding submission with a different transaction. The Wallet SHALL import valid legacy links and require the exact pending hash to clear a submission. Local data grants no membership or spending authority.

#### Scenario: A stale receipt arrives

- **WHEN** a caller attempts to clear a pending operation with a different hash
- **THEN** ROM refuses the update and the original submission remains available after restart

#### Scenario: A controller tries to switch wallets during recovery

- **WHEN** a pending transaction already names a vault
- **THEN** the link cannot change to another address while that transaction is outstanding
- **AND** resolving it with a stale revision leaves the current record intact

### Requirement: Local Vault application rules

The ROM host SHALL supply the same membership rules to Wallet and the
offline lab. Only vault links and pending submission references MAY persist
in the Wallet ROM store. Legacy controller fee decisions SHALL stay separate
from the V2 controller-paid fee policy.

#### Scenario: A card that issued invitations is removed

- **WHEN** the verified journal removes an active controller
- **THEN** roster replay revokes its outstanding invitations

#### Scenario: The receipt remains missing at the timeout height

- **WHEN** the last observed height equals the transaction timeout
- **THEN** the submission action refuses acknowledgement until a later block

#### Scenario: A deposit spends the last available aipi

- **WHEN** the controller has exactly the deposit plus the quoted fee
- **THEN** the plan places the membership assertion before the bank transfer for the exact deposit
- **AND** a balance one aipi below the required total prevents the review

#### Scenario: A sale changes between review and execution

- **WHEN** the listing ID or price differs from the reviewed offer or the expiry height is reached
- **THEN** the local planner refuses to prepare a purchase against the changed terms
