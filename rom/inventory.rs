//! Verified access, collection selection and movement attribution.
//! Card and vault addresses, token IDs and transaction hashes stay in the adapter.
use rom::{Action, Builder, Error, Input, Resource};
use std::collections::BTreeSet;

#[derive(Clone, Resource)]
#[resource(name = "vault-inventory")]
struct Inventory {
    route: String,
    physical: bool,
    limit: u64,
    slots: Vec<u64>,
    more: bool,
    issue: Option<String>,
}

#[derive(Clone, Input)]
struct Source {
    explicit: bool,
    fallback: bool,
}

const SOURCE: Action<Inventory, Source> = Action::new("source", |i, s| {
    i.route = if s.explicit {
        "override"
    } else if s.fallback {
        "fallback"
    } else {
        "default"
    }
    .into();
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Profile {
    vault: String,
    vault_pin: String,
    digital: String,
    digital_pin: String,
    physical: Option<String>,
    physical_pin: Option<String>,
    vault_code: String,
    digital_code: String,
    physical_code: Option<String>,
    same_collection: bool,
}

const PROFILE: Action<Inventory, Profile> = Action::new("profile", |i, p| {
    if p.vault != p.vault_pin
        || p.digital != p.digital_pin
        || (p.physical.is_some() && p.physical != p.physical_pin)
        || p.vault_code == p.digital_code
        || p.physical_code.as_ref() == Some(&p.vault_code)
        || p.physical_code.as_ref() == Some(&p.digital_code)
        || p.same_collection
    {
        i.issue = Some("Invalid shared wallet deployment".into());
    }
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Digital {
    network: bool,
    name: String,
    symbol: String,
}

const DIGITAL: Action<Inventory, Digital> = Action::new("digital", |i, d| {
    if !d.network {
        i.issue = Some("NFT chain mismatch".into());
    } else if d.name != "IPI Digital" || d.symbol != "IPID" {
        i.issue = Some("Unexpected NFT collection".into());
    }
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Physical {
    network: bool,
    protocol: String,
    version: String,
    contract: String,
}

const PHYSICAL: Action<Inventory, Physical> = Action::new("physical", |i, d| {
    if !d.network
        || d.protocol != "ipi-nft-chip-v2"
        || d.version != "0.2.0"
        || d.contract != "crates.io:ipi-nft"
    {
        i.issue = Some("Wrong object protocol".into());
    }
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Vault {
    network: bool,
    version: String,
    denom: String,
    digital: bool,
    physical: bool,
    members: u64,
}

const VAULT: Action<Inventory, Vault> = Action::new("vault", |i, v| {
    if !v.network
        || v.version != "2"
        || v.denom != "aipi"
        || !v.digital
        || !v.physical
        || v.members == 0
    {
        i.issue = Some("Incompatible shared wallet".into());
    }
    Ok(vec![])
});

// Discovery events are untrusted hints. Select at most eight distinct contracts
// by opaque local index. Their live config and card role must still be verified.
#[derive(Clone, Input)]
struct Hints {
    actions: Vec<String>,
    slots: Vec<u64>,
}

const HINTS: Action<Inventory, Hints> = Action::new("hints", |i, h| {
    if h.actions.len() != h.slots.len() {
        return Err(Error::Denied);
    }
    let mut seen = BTreeSet::new();
    i.slots = h
        .actions
        .iter()
        .zip(h.slots)
        .filter_map(|(action, slot)| {
            (matches!(
                action.as_str(),
                "instantiate"
                    | "invite_card"
                    | "accept_invitation"
                    | "cancel_invitation"
                    | "remove_card"
            ) && seen.insert(slot))
            .then_some(slot)
        })
        .take(8)
        .collect();
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Access {
    member: Option<bool>,
    invited: Option<bool>,
    required: bool,
}

const ACCESS: Action<Inventory, Access> = Action::new("access", |i, a| {
    i.route = match (a.member, a.invited) {
        (Some(true), None) => "member",
        _ if a.required => {
            i.issue = Some("Card is not an active member".into());
            "none"
        }
        (None, Some(true)) => "invited",
        (None, None) => "none",
        _ => {
            i.issue = Some("Inconsistent card access".into());
            "none"
        }
    }
    .into();
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Roles {
    roles: Vec<String>,
    rejected: bool,
}

const ORDER: Action<Inventory, Roles> = Action::new("order", |i, r| {
    if r.roles.is_empty() && r.rejected {
        i.issue = Some("Could not verify recent wallet access".into());
    }
    for role in ["member", "invited"] {
        i.slots.extend(
            r.roles
                .iter()
                .enumerate()
                .filter_map(|(slot, v)| (v == role).then_some(slot as u64)),
        );
    }
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Page {
    kind: String,
    objects: bool,
}

const ROUTE: Action<Inventory, Page> = Action::new("route", |i, page| {
    i.physical = matches!(page.kind.as_str(), "physical" | "personalPhysical");
    i.route = match page.kind.as_str() {
        "market" => "market",
        _ if i.physical && !page.objects => {
            i.issue = Some("Object collection is disabled".into());
            ""
        }
        "digital" | "physical" => "vault",
        "personal" | "personalPhysical" => "card",
        _ => {
            i.issue = Some("Unknown inventory".into());
            ""
        }
    }
    .into();
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Finance {
    network: bool,
    synced: bool,
}

const FINANCE: Action<Inventory, Finance> = Action::new("finance", |i, f| {
    if !f.network || !f.synced {
        i.issue = Some("Finance node is not synchronized".into());
    }
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Balance {
    denom: Option<String>,
    amount: Option<String>,
}

const BALANCE: Action<Inventory, Balance> = Action::new("balance", |i, b| {
    match (b.denom.as_deref(), b.amount) {
        (None, None) => i.route = "0".into(),
        (Some("aipi"), Some(value)) => i.route = value,
        _ => i.issue = Some("Wrong wallet currency".into()),
    }
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Ownership {
    market: bool,
    matches: Vec<bool>,
}

const OWNERSHIP: Action<Inventory, Ownership> = Action::new("ownership", |i, o| {
    if o.matches.contains(&false) {
        i.issue = Some(
            if o.market {
                "Seller changed"
            } else {
                "NFT ownership changed"
            }
            .into(),
        );
    }
    Ok(vec![])
});

const PAGE: usize = 8;
const CONTROLLERS: usize = 100;
const ENTRIES: usize = 10;

const WINDOW: Action<Inventory, String> = Action::new("window", |i, name| {
    i.limit = match name.as_str() {
        "owned" => PAGE + 1,
        "market" => PAGE,
        "lookup" => 5,
        "controllers" => CONTROLLERS,
        "transactions" => ENTRIES,
        "history" => ENTRIES + 1,
        "discovery" => 25,
        _ => return Err(Error::Denied),
    } as u64;
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Rows {
    kind: String,
    cursor: u64,
    ranks: Vec<u64>,
    next: Option<u64>,
}

const ROWS: Action<Inventory, Rows> = Action::new("rows", |i, r| {
    let count = r.ranks.len();
    let (limit, message) = match r.kind.as_str() {
        "controllers" if count <= CONTROLLERS => (CONTROLLERS, "Invalid card order"),
        "market" if count <= PAGE => (PAGE, "Market order changed"),
        "owned" if count <= PAGE + 1 => (PAGE, "Unexpected NFT ordering"),
        _ => return Err(Error::Denied),
    };
    let mut prior = r.cursor;
    for rank in r.ranks {
        if rank <= prior {
            i.issue = Some(message.into());
            return Ok(vec![]);
        }
        prior = rank;
    }
    if r.next.is_some_and(|n| n < prior || n <= r.cursor) {
        i.issue = Some("Market page did not advance".into());
    }
    i.more = if r.kind == "controllers" {
        count == limit
    } else {
        count > limit
    };
    i.slots = (0..count.min(limit) as u64).collect();
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Entries {
    cursor: Option<String>,
    ids: Vec<String>,
}

const ENTRIES_PAGE: Action<Inventory, Entries> = Action::new("entries", |i, page| {
    if page.ids.len() > ENTRIES + 1 {
        return Err(Error::Denied);
    }
    let id = |s: &str| s.parse::<u64>().map_err(|_| Error::Denied);
    let mut prior = page.cursor.as_deref().map(id).transpose()?;
    for value in &page.ids {
        let n = id(value)?;
        if prior.is_some_and(|p| p <= n) {
            i.issue = Some("Invalid history cursor".into());
            return Ok(vec![]);
        }
        prior = Some(n);
    }
    i.more = page.ids.len() > ENTRIES;
    i.slots = (0..page.ids.len().min(ENTRIES) as u64).collect();
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Events {
    heights: Vec<String>,
    actions: Vec<String>,
    prices: Vec<bool>,
    listings: Vec<bool>,
}

const EVENTS: Action<Inventory, Events> = Action::new("events", |i, events| {
    let mut prior = u64::MAX;
    for height in events.heights {
        let n = height.parse::<u64>().map_err(|_| Error::Denied)?;
        if n > prior {
            i.issue = Some("Invalid NFT transaction".into());
            return Ok(vec![]);
        }
        prior = n;
    }
    if events.actions.len() != events.prices.len() || events.actions.len() != events.listings.len()
    {
        return Err(Error::Denied);
    }
    for (slot, action) in events.actions.iter().enumerate() {
        if !matches!(action.as_str(), "mint" | "transfer_nft" | "send_nft") {
            continue;
        }
        if events.prices[slot] != events.listings[slot]
            || (events.prices[slot] && action != "transfer_nft")
        {
            i.issue = Some("Invalid sale event".into());
            break;
        }
        i.slots.push(slot as u64);
        if i.slots.len() > 200 {
            i.issue = Some("History page too large".into());
            break;
        }
    }
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Movement {
    received: bool,
    sent: bool,
    mint: bool,
    vault: bool,
    height: Option<String>,
    price: Option<String>,
    listing: Option<String>,
    last_height: Option<String>,
    last_price: Option<String>,
    last_listing: Option<String>,
    seller_matches: bool,
}

const ACQUISITION: Action<Inventory, Movement> = Action::new("acquisition", |i, m| {
    if !m.seller_matches {
        i.issue = Some("Listing owner changed".into());
    }
    let Some(height) = m.height else {
        return Ok(vec![]);
    };
    if !m.received || (m.sent && !m.mint) {
        return Ok(vec![]);
    }
    if let Some(last) = &m.last_height {
        let block = |s: &str| s.parse::<u64>().map_err(|_| Error::Denied);
        if m.mint || block(last)? > block(&height)? {
            return Ok(vec![]);
        }
    }
    // A previous purchase survives a later return. Only sales into a vault
    // require a matching receipt. A personal purchase has no vault receipt.
    if m.vault
        && m.price.is_some()
        && (m.last_height.as_ref() != Some(&height)
            || m.last_price != m.price
            || m.last_listing != m.listing)
    {
        return Ok(vec![]);
    }
    i.route = if m.mint && m.sent {
        "Created"
    } else if m.price.is_some() {
        "Purchased"
    } else {
        "Received"
    }
    .into();
    Ok(vec![])
});

#[derive(Clone, Input)]
struct History {
    page: u64,
    limit: u64,
    count: u64,
    total: Option<String>,
    mints: Vec<bool>,
}

const HISTORY: Action<Inventory, History> = Action::new("history", |i, h| {
    if !(1..=100).contains(&h.page) || !matches!(h.limit, 5 | 10) || h.count > h.limit {
        return Err(Error::Denied);
    }
    i.more = h.page < 100
        && match h.total {
            Some(total) => total.parse::<u64>().map_err(|_| Error::Denied)? > h.page * h.limit,
            None => h.count == h.limit,
        };
    i.slots = h
        .mints
        .iter()
        .enumerate()
        .filter_map(|(slot, mint)| (!mint).then_some(slot as u64))
        .collect();
    Ok(vec![])
});

pub fn register(builder: Builder) -> Builder {
    builder.resource(
        crate::resource::<Inventory>()
            .action(SOURCE)
            .action(PROFILE)
            .action(DIGITAL)
            .action(PHYSICAL)
            .action(VAULT)
            .action(HINTS)
            .action(ACCESS)
            .action(ORDER)
            .action(ROUTE)
            .action(FINANCE)
            .action(BALANCE)
            .action(OWNERSHIP)
            .action(WINDOW)
            .action(ROWS)
            .action(ENTRIES_PAGE)
            .action(EVENTS)
            .action(ACQUISITION)
            .action(HISTORY),
    )
}
