//! Retired Card Vault still has offline interoperability fixtures. This policy
//! does not enable its release or supply a network, contract ID or signer.
use crate::wallet::amounts::units;
use num_bigint::BigUint;
use rom::{Action, Builder, Error, Input, Resource};

#[derive(Clone, Resource)]
#[resource(name = "vault-controllers")]
struct Decision {
    invitation: bool,
    covers: bool,
    sponsored: bool,
    issue: Option<String>,
}

#[derive(Clone, Input)]
struct Grant {
    present: bool,
    limit: Option<String>,
    expires: Option<i64>,
    now: i64,
    accepting: bool,
    fee: String,
    vault: Option<String>,
    controller: Option<String>,
    payer: Option<String>,
}

const FEE: Action<Decision, Grant> = Action::new("fee", |r, g| {
    let fee = units(&g.fee)?;
    let limit = g.limit.as_deref().map(units).transpose()?;
    let active = g.present && g.expires.is_none_or(|t| t > g.now);
    r.invitation = active && limit.is_some();
    // Spending the last unit deletes a grant. Acceptance still has to revoke it.
    r.covers = active && limit.is_none_or(|cap| if g.accepting { cap > fee } else { cap >= fee });
    let vault = g.vault.as_deref().map(units).transpose()?;
    let controller = g.controller.as_deref().map(units).transpose()?;
    r.sponsored = r.covers && vault.as_ref().is_some_and(|balance| balance >= &fee);
    r.issue = match g.payer.as_deref() {
        Some(_) if g.accepting && !r.invitation => {
            Some("Cannot verify an active invitation fee grant for the invited card")
        }
        Some("select") if !r.sponsored && controller.as_ref().is_none_or(|v| v < &fee) => {
            Some(if vault.is_none() {
                "This card address needs at least 0.00225 IPI to create the shared account"
            } else {
                "The shared wallet and active card address cannot pay the network fee"
            })
        }
        Some("vault") if !r.covers => Some("The shared wallet fee grant is no longer available"),
        Some("vault") if !r.sponsored => {
            Some("The shared wallet can no longer pay the network fee")
        }
        Some("card") if controller.as_ref().is_none_or(|v| v < &fee) => {
            Some("The active card address cannot pay the network fee")
        }
        _ => None,
    }
    .map(String::from);
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Operation {
    action: String,
    confirming: bool,
    member: bool,
    invited: bool,
    members: u64,
    active_target: bool,
    invited_target: bool,
    balance: String,
    fee: String,
    amount: Option<String>,
}

const AUTHORIZE: Action<Decision, Operation> = Action::new("authorize", |r, o| {
    let balance = units(&o.balance)?;
    let fee = units(&o.fee)?;
    let issue = match o.action.as_str() {
        "accept" if o.member => Some("This card is already active in the vault"),
        "accept" if !o.invited => Some(if o.confirming {
            "The invitation is no longer valid"
        } else {
            "This card has no pending invitation"
        }),
        "accept" => None,
        _ if !o.member && o.confirming => Some("The active card is no longer a vault member"),
        _ if !o.member => Some("Only an active vault card can use this operation"),
        "invite" if o.active_target => Some("This card is already active in the vault"),
        "invite" if o.invited_target => Some("This card already has a pending invitation"),
        "invite" if balance <= fee => Some(if o.confirming {
            "The shared wallet can no longer initialize the invited card controller"
        } else {
            "The shared wallet needs enough IPI to initialize the invited card controller"
        }),
        "remove" if o.members <= 1 => Some("The final active card cannot be removed"),
        "remove" if !o.active_target => Some("This card is no longer active in the vault"),
        "relay-transfer" => {
            let amount = o
                .amount
                .as_deref()
                .map(units)
                .transpose()?
                .unwrap_or_default();
            if amount == BigUint::default() || amount + fee > balance {
                Some(if o.confirming {
                    "The vault balance changed after review"
                } else {
                    "Amount plus the network fee exceeds the shared vault balance"
                })
            } else {
                None
            }
        }
        "remove" | "invite" | "cancel" | "setup-relays" | "relay-pool" => None,
        _ => return Err(Error::Denied),
    };
    r.issue = issue.map(String::from);
    Ok(vec![])
});

pub fn register(builder: Builder) -> Builder {
    builder.resource(crate::resource::<Decision>().action(FEE).action(AUTHORIZE))
}
