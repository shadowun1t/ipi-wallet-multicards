//! Inclusion is final only with a matching indexed receipt. Absence can be
//! acknowledged strictly after the last block in which inclusion was possible.
use rom::{Action, Builder, Error, Input, Resource};

#[derive(Clone, Resource, Default)]
#[resource(name = "vault-submissions")]
struct Decision {
    timeout: String,
    acknowledge: bool,
    state: String,
    issue: Option<String>,
}

fn block(raw: &str) -> rom::Result<u64> {
    raw.parse::<u64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == raw)
        .ok_or(Error::Denied)
}

const PREPARE: Action<Decision, String> = Action::new("prepare", |r, height| {
    r.timeout = block(&height)?
        .checked_add(100)
        .ok_or(Error::Denied)?
        .to_string();
    r.state = "review".into();
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Sign {
    height: String,
    snapshot: bool,
    account: bool,
    chain: bool,
    auth: bool,
    body: bool,
}

const SIGN: Action<Decision, Sign> = Action::new("sign", |r, v| {
    if block(&v.height)? >= block(&r.timeout)?
        || !v.snapshot
        || !v.account
        || !v.chain
        || !v.auth
        || !v.body
    {
        r.issue = Some("Transaction state changed. Review again.".into());
    } else {
        r.state = "sign".into();
    }
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Receipt {
    stage: String,
    code: Option<String>,
    height: Option<String>,
    matched: bool,
}

const OBSERVE: Action<Decision, Receipt> = Action::new("observe", |r, t| {
    let timeout = block(&r.timeout)?;
    let height = t.height.as_deref().map(block).transpose()?;
    r.acknowledge = false;
    r.issue = None;
    r.state = match (t.stage.as_str(), t.code.as_deref(), height) {
        ("posted", None | Some("0"), None) => "pending",
        ("posted", Some(_), None) => "rejected",
        ("missing", None, Some(current)) => {
            r.acknowledge = current > timeout;
            if r.acknowledge { "expired" } else { "pending" }
        }
        ("indexed", Some(_), Some(_)) if !t.matched => {
            r.issue = Some("Refresh the wallet to see the latest receipt".into());
            "stale"
        }
        ("indexed", Some("0"), Some(_)) => "confirmed",
        ("indexed", Some(_), Some(_)) => "failed",
        _ => return Err(Error::Denied),
    }
    .into();
    Ok(vec![])
});

#[derive(Clone, Input)]
struct Access {
    role: String,
    requested: bool,
    pending: bool,
    busy: bool,
    unchanged: bool,
}

const LINK: Action<Decision, Access> = Action::new("link", |r, s| {
    r.state = match s.role.as_str() {
        "none" if s.requested => {
            r.issue = Some("This card has no membership or invitation at this address".into());
            "denied"
        }
        _ if s.pending => "pending",
        _ if s.busy || !s.unchanged => {
            r.issue = Some("Wallet changed. Refresh to continue.".into());
            "stale"
        }
        "none" => "unlink",
        "invited" => "invited",
        "member" => "member",
        _ => return Err(Error::Denied),
    }
    .into();
    Ok(vec![])
});

pub fn register(builder: Builder) -> Builder {
    builder.resource(
        crate::resource::<Decision>()
            .action(PREPARE)
            .action(SIGN)
            .action(OBSERVE)
            .action(LINK),
    )
}
