//! Controller IDs are local indices into the caller's verified address book.
//! Signed journals and network reads use the same membership rules.
use rom::{Action, Builder, Error, Input, Resource};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Resource)]
#[resource(name = "vault-rosters")]
struct Roster {
    members: Vec<u64>,
    invited: Vec<u64>,
    role: String,
    issue: Option<String>,
}

fn role(members: &[u64], invited: &[u64], card: u64) -> String {
    if members.contains(&card) {
        "member"
    } else if invited.contains(&card) {
        "invited"
    } else {
        "none"
    }
    .into()
}

#[derive(Clone, Input)]
struct Access {
    card: u64,
    count: u64,
    linked: bool,
    operation: Option<String>,
    target: Option<u64>,
}

fn permission(
    op: &str,
    role: &str,
    linked: bool,
    active: bool,
    pending: bool,
    count: u64,
) -> Option<&'static str> {
    match op {
        "create" if linked || role != "none" => Some("A wallet is already linked"),
        "create" => None,
        _ if !linked || role != if op == "accept" { "invited" } else { "member" } => {
            Some("Card access changed")
        }
        "invite" if active || pending => Some("Card already linked or invited"),
        "remove" if !active || count <= 1 => Some("Cannot remove the last or an inactive card"),
        "cancelInvite" if !pending => Some("No pending invitation"),
        "accept" | "invite" | "remove" | "cancelInvite" | "deposit" | "send" | "buy" | "list"
        | "cancel" | "transfer" | "migrate" | "physical" => None,
        _ => Some("Unknown shared wallet operation"),
    }
}

const ACCESS: Action<Roster, Access> = Action::new("access", |r, a| {
    r.role = role(&r.members, &r.invited, a.card);
    let distinct = r.members.iter().chain(&r.invited).collect::<BTreeSet<_>>();
    r.issue = if r.members.len() as u64 != a.count
        || distinct.len() != r.members.len() + r.invited.len()
    {
        Some("Membership changed. Refresh the wallet.")
    } else {
        a.operation.as_deref().and_then(|op| {
            permission(
                op,
                &r.role,
                a.linked,
                a.target.is_some_and(|id| r.members.contains(&id)),
                a.target.is_some_and(|id| r.invited.contains(&id)),
                a.count,
            )
        })
    }
    .map(String::from);
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Journal {
    actions: Vec<String>,
    controllers: Vec<u64>,
    targets: Vec<u64>,
}

const REPLAY: Action<Roster, Journal> = Action::new("replay", |r, j| {
    let count = j.actions.len();
    if !(1..=64).contains(&count) || j.controllers.len() != count || j.targets.len() != count {
        return Err(Error::Denied);
    }
    let mut members = BTreeSet::new();
    let mut invites = BTreeMap::new();
    for (i, action) in j.actions.iter().enumerate() {
        let sender = j.controllers[i];
        let target = j.targets[i];
        let op = match action.as_str() {
            "instantiate" if i == 0 && target == 0 => "create",
            "accept_invitation" if target == 0 => "accept",
            "invite_card" if target != 0 => "invite",
            "remove_card" if target != 0 => "remove",
            "cancel_invitation" if target != 0 => "cancelInvite",
            _ => return Err(Error::Denied),
        };
        let role = if members.contains(&sender) {
            "member"
        } else if invites.contains_key(&sender) {
            "invited"
        } else {
            "none"
        };
        if sender == 0
            || permission(
                op,
                role,
                i > 0,
                members.contains(&target),
                invites.contains_key(&target),
                members.len() as u64,
            )
            .is_some()
        {
            return Err(Error::Denied);
        }
        match op {
            "create" | "accept" => {
                invites.remove(&sender);
                members.insert(sender);
            }
            "invite" => {
                if invites.values().filter(|issuer| **issuer == sender).count() >= 32 {
                    return Err(Error::Denied);
                }
                invites.insert(target, sender);
            }
            "remove" => {
                members.remove(&target);
                invites.retain(|_, issuer| *issuer != target);
            }
            "cancelInvite" => {
                invites.remove(&target);
            }
            _ => return Err(Error::Denied),
        }
    }
    r.members = members.into_iter().collect();
    r.invited = invites.into_keys().collect();
    r.role = "none".into();
    r.issue = None;
    Ok(vec![])
});

pub fn register(builder: Builder) -> Builder {
    builder.resource(crate::resource::<Roster>().action(ACCESS).action(REPLAY))
}
