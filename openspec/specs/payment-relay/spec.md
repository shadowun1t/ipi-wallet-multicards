# Payment Relay Specification

## Purpose

Forward a payment through five public hops so the recipient sees the last relay as the immediate sender. The simulation tests in `payment-relay/tests/relay.rs` and `payment-relay/tests/vault_route.rs` cover route validation, rollback and the synthetic receipt. They do not simulate actual fee collection.

## Requirements

### Requirement: Compatible relay instances

Relay creation SHALL require a member of an `aipi` vault, a slot from 0 to 4 and no attached funds. Every hop SHALL check current controller membership. A controller starting a payment SHALL supply the other four relays. Each relay SHALL reject duplicate route addresses or slots. It SHALL verify that the other relays in the remaining route and any relay sender have no administrator and match its code ID, vault, denomination and relay count.

#### Scenario: An incompatible relay appears in the route

- **WHEN** a listed relay has an administrator or duplicates a slot
- **THEN** forwarding fails before the payment reaches the recipient

### Requirement: Atomic forwarding and public receipts

Each hop SHALL accept exactly one positive `aipi` coin and a 64-character lowercase hexadecimal payment ID. It SHALL forward the full attached amount and emit a public event linking the payment ID, vault, controller, relay, slot, next address, recipient, amount, denomination and remaining hop count. The final relay SHALL pay the recipient by bank transfer. Direct deposits have no recovery operation.

#### Scenario: Successful shuffled route

- **WHEN** a controller pays through five compatible instances in a shuffled slot order
- **THEN** the recipient receives the exact amount, the relays retain none of that payment and the five events reveal the route

#### Scenario: A combined vault and relay transaction fails

- **WHEN** a controller withdraws from the vault and starts an incomplete route in the same transaction
- **THEN** both the vault transfer and forwarding roll back

### Requirement: Verify public receipt evidence across applications

For the fixture in `payment-relay/tests/fixtures/vault-route.json`, Wallet
and Pokédex SHALL use the local `station-relays` rules to reconstruct a
single linked route from the reviewed vault to the observed final hop.
Wallet SHALL additionally match the reviewed amount, recipient, payment
identifier and ordered relay slots. The Finance profile keeps Relay disabled.

#### Scenario: Events arrive in a different order

- **WHEN** all five links and slots agree with the review but the transaction index changes their event order
- **THEN** both clients reconstruct the same ordered route from plain or Base64 attributes

#### Scenario: The final transfer looks valid but an interior link is missing

- **WHEN** the receipt omits a hop or repeats a relay in a cycle
- **THEN** neither client accepts the route as verified
