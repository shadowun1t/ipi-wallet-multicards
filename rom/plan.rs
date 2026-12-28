//! Exact Vault V2 budgets and public offer terms. The chain is authoritative.
use crate::wallet::amounts::units;
use num_bigint::BigUint;
use rom::{Action, Builder, Error, Input, Resource};
use std::collections::BTreeSet;

const PRICE: u64 = 1_500_000_000;
const CREATE: u64 = 1_500_000;
const ACTION: u64 = 1_000_000;

#[derive(Clone, Resource)]
#[resource(name = "vault-budgets")]
struct Budget {
    create: String,
    standard: String,
    reserve: String,
    deposit: String,
    funded: bool,
}

const BUDGET: Action<Budget, String> = Action::new("budget", |b, balance| {
    let card = units(&balance)?;
    let fee = BigUint::from(CREATE * PRICE);
    let reserve = BigUint::from(10 * ACTION * PRICE);
    let cost = &fee + &reserve;
    b.create = fee.to_string();
    b.standard = (ACTION * PRICE).to_string();
    b.reserve = reserve.to_string();
    b.funded = card >= fee;
    b.deposit = if card > cost {
        (card - cost).to_string()
    } else {
        "0".into()
    };
    Ok(vec![])
});

#[derive(Clone, Resource)]
#[resource(name = "vault-plans")]
struct Plan {
    fee: String,
    gas: u64,
    remaining: String,
    low: bool,
    issue: Option<String>,
}

#[derive(Clone, Input)]
struct Spend {
    operation: String,
    card: String,
    balance: String,
    amount: String,
    items: Vec<String>,
}

const QUOTE: Action<Plan, Spend> = Action::new("quote", |p, s| {
    let mut gas = ACTION;
    let card = units(&s.card)?;
    let amount = units(&s.amount)?;
    let mut cost = BigUint::default();
    match s.operation.as_str() {
        "create" | "deposit" => {
            if s.operation == "create" {
                gas = CREATE;
            }
            cost = amount;
        }
        "send" | "buy" if amount > units(&s.balance)? => {
            p.issue = Some("Insufficient shared balance".into());
            return Ok(vec![]);
        }
        "migrate" => {
            let n = s.items.len();
            if !(1..=8).contains(&n) || s.items.iter().collect::<BTreeSet<_>>().len() != n {
                p.issue = Some("Choose one to eight distinct NFTs".into());
                return Ok(vec![]);
            }
            gas += (n as u64 - 1) * 500_000;
        }
        "send" | "buy" | "physical" | "accept" | "invite" | "remove" | "cancelInvite" | "list"
        | "cancel" | "transfer" => {}
        _ => return Err(Error::Denied),
    }
    let fee = gas * PRICE;
    cost += fee;
    if card < cost {
        p.issue = Some("Fund this card address on Finance for the deposit and network fee".into());
        return Ok(vec![]);
    }
    let remaining = card - cost;
    p.gas = gas;
    p.fee = fee.to_string();
    p.remaining = remaining.to_string();
    p.low = remaining < BigUint::from(ACTION * PRICE);
    p.issue = None;
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Offer {
    operation: String,
    owner: bool,
    seller: bool,
    listed: bool,
    same_listing: bool,
    same_price: bool,
    height: String,
    expiry: Option<String>,
    next: Option<String>,
}

const CHECK: Action<Plan, Offer> = Action::new("check", |p, t| {
    let height = units(&t.height)?;
    let expired = t
        .expiry
        .as_deref()
        .map(units)
        .transpose()?
        .is_some_and(|v| v <= height);
    let next = t.next.as_deref().map(units).transpose()?;
    p.issue = match t.operation.as_str() {
        "buy"
            if !t.listed
                || !t.same_listing
                || !t.same_price
                || !t.owner
                || !t.seller
                || expired =>
        {
            Some("This offer is no longer available")
        }
        _ if !t.owner || !t.seller => Some("NFT owner changed"),
        "list" | "cancel" | "transfer"
            if !t.same_listing || (t.operation == "cancel" && !t.listed) || expired =>
        {
            Some("Listing changed. Refresh My NFTs and review again.")
        }
        "list" if next.is_none_or(|v| v <= height) => Some("Choose a future expiry block"),
        _ => None,
    }
    .map(String::from);
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Handoff {
    from_vault: bool,
    from_card: bool,
    to_vault: bool,
    same_owner: bool,
    current: bool,
    height: String,
    expiry: String,
}

const HANDOFF: Action<Plan, Handoff> = Action::new("handoff", |p, t| {
    let height = units(&t.height)?;
    let expiry = units(&t.expiry)?;
    p.issue = if !(t.from_vault || t.from_card && t.to_vault) {
        Some("Expected a transfer into or out of this wallet".into())
    } else if t.same_owner || !t.current || expiry <= height || expiry > height + 1000u32 {
        Some("Stale object transfer".into())
    } else {
        None
    };
    Ok(vec![])
});

pub fn register(builder: Builder) -> Builder {
    builder
        .resource(crate::resource::<Budget>().action(BUDGET))
        .resource(
            crate::resource::<Plan>()
                .action(QUOTE)
                .action(CHECK)
                .action(HANDOFF),
        )
}
