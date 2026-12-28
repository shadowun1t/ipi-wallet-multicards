# Card Vault Specification

## Purpose

Describe the original Card Vault V1 contract. Tests in `card-vault/src/contract.rs` and `card-vault/src/feegrant.rs` cover authority and fee messages. The offline chain test in `tests/vault_feegrant_test.go` checks fee deduction and grant exhaustion. [Card Vault V2](../card-vault-v2/spec.md) has separate controller and fee rules.

## Requirements

### Requirement: Equal spending authority

The vault SHALL accept only `aipi` at instantiation and register the sender as its first member. A single active member SHALL be able to transfer any positive amount up to the available balance to a valid address. The vault SHALL reject execute messages with attached funds.

#### Scenario: An invited controller has yet to accept

- **WHEN** the invitee attempts to transfer funds
- **THEN** the vault refuses the transfer

### Requirement: Vault membership

The vault SHALL restrict invitations, cancellations and removals to active members. It SHALL reject duplicate invitations and invitations for existing members. Only the invited address can accept its invitation. At least one member SHALL remain. Member and invitation listings SHALL use ascending address order and an exclusive cursor, defaulting to 30 entries with a maximum of 100.

#### Scenario: The inviter leaves

- **WHEN** another member removes the inviter
- **THEN** invitations issued by the removed member remain valid and the removed address loses spending authority

### Requirement: Fee sponsorship

The vault SHALL grant fees only for `MsgExecuteContract` without restricting the target contract. An invitation SHALL send the invitee `1 aipi` and cap sponsorship at `2400000000000000 aipi`. Acceptance SHALL replace the invitation grant with an uncapped member grant. Cancellation and removal SHALL revoke the corresponding grant.

#### Scenario: A sponsored acceptance exhausts the allowance

- **WHEN** fee deduction deletes the invitation grant before the vault can revoke it
- **THEN** acceptance fails and the invitation remains pending without sponsorship
- **AND** the fee remains charged

### Requirement: Legacy sponsorship review

The local `vault-controllers` fee action SHALL distinguish an invitation
grant from a member grant. Sponsored acceptance SHALL require an active
capped grant strictly larger than the fee and a vault balance covering it.
These checks SHALL leave V1 unavailable in the Finance Wallet profile.

#### Scenario: An invitation allowance equals the expected fee

- **WHEN** a caller reviews acceptance with a grant that would be exhausted by the charge
- **THEN** the local review refuses to use the vault as fee payer
- **AND** an ordinary sponsored action may still use the same allowance when the balance covers the fee
