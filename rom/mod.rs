//! Local Vault V2 routing. On-chain membership and transaction results remain authoritative.
use rom::{Builder, Error, Resource};

#[derive(Clone, Resource)]
#[resource(name = "vault-links")]
struct Link {
    vault: Option<String>,
    hash: Option<String>,
    timeout: Option<String>,
    invitee: Option<String>,
    resolved: Option<String>,
}

fn valid_pending(row: &Link) -> bool {
    match (&row.hash, &row.timeout) {
        (None, None) => row.invitee.is_none(),
        (Some(hash), Some(timeout)) => {
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
                && timeout
                    .parse::<u64>()
                    .is_ok_and(|n| n > 0 && n.to_string() == *timeout)
        }
        _ => false,
    }
}

pub fn register(builder: Builder) -> Builder {
    builder.resource(
        crate::resource::<Link>().validate_transition(|_, old, new| {
            let next = new.ok_or(Error::Denied)?;
            if !valid_pending(next)
                || next.resolved.as_ref() != old.and_then(|prior| prior.hash.as_ref())
            {
                return Err(Error::Denied);
            }
            if let Some(prior) = old {
                // A pending operation can only be cleared by its own hash. Vault creation
                // has no address until the node returns a verified result.
                if prior.hash.is_some() {
                    if next.hash.is_some() || (prior.vault.is_some() && prior.vault != next.vault) {
                        return Err(Error::Denied);
                    }
                } else if next.hash.is_some() && next.vault != prior.vault {
                    return Err(Error::Denied);
                }
            }
            Ok(())
        }),
    )
}

mod controllers;
mod inventory;
mod plan;
mod roster;
mod submission;

pub fn decisions(builder: Builder) -> Builder {
    let builder = inventory::register(builder);
    let builder = controllers::register(builder);
    let builder = submission::register(builder);
    plan::register(roster::register(builder))
}
