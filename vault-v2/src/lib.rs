mod msg;

use cosmwasm_std::{
    coin, entry_point, to_json_binary, Addr, BankMsg, Binary, Checksum, Deps, DepsMut, Env,
    MessageInfo, Order, Response, StdError, StdResult, Storage, Uint128, Uint64, WasmMsg,
};
use cw_storage_plus::{Bound, Item, Map};
pub use msg::*;

const DIGITAL_SHA: &str = "d315bbd60df038f07eba2d748a683ca7b947d6379f9384edc8870e9678e30031";
const PHYSICAL_SHA: &str = "31c5713031532e33e5718107d03c2e44264058c98c9f2fd455464dcbe97d1d77";
const DENOM: &str = "aipi";
const CONFIG: Item<ConfigResponse> = Item::new("config");
const MEMBERS: Map<&Addr, ()> = Map::new("members");
const INVITATIONS: Map<&Addr, Addr> = Map::new("invitations");
// Keep removal bounded even when other controllers have numerous outstanding invitations.
const ISSUED: Map<(&Addr, &Addr), ()> = Map::new("issued");
const MAX_PENDING_PER_CONTROLLER: usize = 32;
const LAST_ID: Item<u64> = Item::new("last_id");
const HISTORY: Map<u64, HistoryEntry> = Map::new("history");
const PURCHASES: Map<&str, Purchase> = Map::new("purchases");

fn invalid(reason: &str) -> StdError {
    StdError::generic_err(reason)
}

fn card(deps: Deps, raw: &str) -> StdResult<Addr> {
    let addr = deps.api.addr_validate(raw)?;
    if deps.api.addr_canonicalize(addr.as_str())?.len() != 20 {
        return Err(invalid("Expected a 20-byte controller"));
    }
    Ok(addr)
}

fn immutable_code_id(deps: Deps, address: &Addr) -> StdResult<u64> {
    let info = deps.querier.query_wasm_contract_info(address)?;
    if info.admin.is_some() {
        return Err(invalid("Mutable contract"));
    }
    Ok(info.code_id)
}

fn collection(deps: Deps, raw: &str, digest: &str) -> StdResult<Addr> {
    let addr = deps.api.addr_validate(raw)?;
    let id = immutable_code_id(deps, &addr)?;
    if deps.api.addr_canonicalize(raw)?.len() != 32
        || deps.querier.query_wasm_code_info(id)?.checksum != Checksum::from_hex(digest)?
    {
        return Err(invalid("Unexpected collection deployment"));
    }
    Ok(addr)
}

fn destination(
    deps: Deps,
    env: &Env,
    cfg: &ConfigResponse,
    our_code: u64,
    raw: &str,
) -> StdResult<Addr> {
    let addr = deps.api.addr_validate(raw)?;
    match deps.api.addr_canonicalize(raw)?.len() {
        20 => Ok(addr),
        32 if addr != env.contract.address && immutable_code_id(deps, &addr)? == our_code => {
            let other: ConfigResponse =
                deps.querier.query_wasm_smart(&addr, &QueryMsg::Config {})?;
            if other.version != cfg.version
                || other.chain_id != cfg.chain_id
                || other.digital != cfg.digital
                || other.physical != cfg.physical
                || other.denom != DENOM
                || other.member_count == 0
            {
                return Err(invalid("Incompatible destination vault"));
            }
            Ok(addr)
        }
        _ => Err(invalid("Expected a controller or compatible vault")),
    }
}

#[entry_point]
pub fn instantiate(
    deps: DepsMut,
    env: Env,
    info: MessageInfo,
    msg: InstantiateMsg,
) -> StdResult<Response> {
    if msg.expected_chain_id != env.block.chain_id
        || msg.expected_chain_id.is_empty()
        || info.funds.iter().any(|f| f.denom != DENOM)
    {
        return Err(invalid("Wrong chain or initial funds"));
    }
    let sender = card(deps.as_ref(), info.sender.as_str())?;
    let cfg = ConfigResponse {
        version: "2".into(),
        digital: collection(deps.as_ref(), &msg.digital, DIGITAL_SHA)?,
        physical: msg
            .physical
            .map(|a| collection(deps.as_ref(), &a, PHYSICAL_SHA))
            .transpose()?,
        member_count: 1,
        chain_id: env.block.chain_id,
        denom: DENOM.into(),
    };
    CONFIG.save(deps.storage, &cfg)?;
    MEMBERS.save(deps.storage, &sender, &())?;
    // Expose the first card under the same index key as later invitations
    // and acceptances. Readers still have to query current membership.
    Ok(record(
        deps.storage,
        env.block.height,
        &sender,
        "instantiate",
        None,
        None,
        None,
    )?
    .add_attribute("card", sender))
}

fn record(
    storage: &mut dyn Storage,
    height: u64,
    controller: &Addr,
    action: &str,
    token_id: Option<&str>,
    amount: Option<Uint128>,
    address: Option<&Addr>,
) -> StdResult<Response> {
    let id = LAST_ID
        .may_load(storage)?
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| invalid("History full"))?;
    HISTORY.save(
        storage,
        id,
        &HistoryEntry {
            id: id.into(),
            height: height.into(),
            action: action.into(),
            controller: controller.clone(),
            token_id: token_id.map(String::from),
            amount,
            address: address.cloned(),
        },
    )?;
    LAST_ID.save(storage, &id)?;
    let mut response = Response::new()
        .add_attribute("action", action)
        .add_attribute("controller", controller)
        .add_attribute("history_id", id.to_string());
    if let Some(token) = token_id {
        response = response.add_attribute("token_id", token);
    }
    Ok(response)
}

fn clear_invite(storage: &mut dyn Storage, target: &Addr) -> StdResult<()> {
    let inviter = INVITATIONS.load(storage, target)?;
    ISSUED.remove(storage, (&inviter, target));
    INVITATIONS.remove(storage, target);
    Ok(())
}

// IPID assigns a new positive ID on every listing, even at the same price.
// Check inside the transaction so another controller cannot change the offer
// between this check and the collection call. IPID omits expired offers.
fn check_listing(deps: Deps, env: &Env, digital: &Addr, msg: &ExecuteMsg) -> StdResult<()> {
    let (token_id, expected) = match msg {
        ExecuteMsg::List {
            token_id,
            expected_listing_id,
            ..
        }
        | ExecuteMsg::TransferNft {
            token_id,
            expected_listing_id,
            ..
        }
        | ExecuteMsg::Cancel {
            token_id,
            expected_listing_id,
        } => (token_id, *expected_listing_id),
        _ => return Ok(()),
    };
    if expected.is_zero() && matches!(msg, ExecuteMsg::Cancel { .. }) {
        return Err(invalid("Cancellation requires a live listing"));
    }
    let response: ListingResponse = deps.querier.query_wasm_smart(
        digital,
        &DigitalQuery::Listing {
            token_id: token_id.clone(),
        },
    )?;
    let matches = match response.listing {
        None => expected.is_zero(),
        Some(row) => {
            !expected.is_zero()
                && row.listing_id == expected
                && row.token_id == *token_id
                && row.seller == env.contract.address
                && row.expires_height.u64() > env.block.height
        }
    };
    if !matches {
        return Err(invalid("Digital listing changed"));
    }
    Ok(())
}

#[entry_point]
pub fn execute(deps: DepsMut, env: Env, info: MessageInfo, msg: ExecuteMsg) -> StdResult<Response> {
    let mut cfg = CONFIG.load(deps.storage)?;
    if !info.funds.is_empty() || cfg.chain_id != env.block.chain_id {
        return Err(invalid("Unexpected funds or chain"));
    }
    let sender = &info.sender;
    if !matches!(msg, ExecuteMsg::AcceptInvitation {}) && !MEMBERS.has(deps.storage, sender) {
        return Err(invalid("Only an active controller may perform this action"));
    }
    // wasmd registers the vault after instantiate, so check its admin here.
    let code_id = immutable_code_id(deps.as_ref(), &env.contract.address)?;
    check_listing(deps.as_ref(), &env, &cfg.digital, &msg)?;
    let digital = cfg.digital.to_string();
    let height = env.block.height;
    match msg {
        // A leading assertion in a multi-message deposit keeps the membership check
        // and every subsequent transfer in the same transaction. No state is written.
        ExecuteMsg::AssertMember {} => Ok(Response::new()
            .add_attribute("action", "assert_member")
            .add_attribute("controller", sender)),
        ExecuteMsg::InviteCard { address } => {
            let target = card(deps.as_ref(), &address)?;
            if MEMBERS.has(deps.storage, &target) || INVITATIONS.has(deps.storage, &target) {
                return Err(invalid("Card already active or invited"));
            }
            if ISSUED
                .prefix(sender)
                .keys(deps.storage, None, None, Order::Ascending)
                .take(MAX_PENDING_PER_CONTROLLER)
                .count()
                >= MAX_PENDING_PER_CONTROLLER
            {
                return Err(invalid("Too many pending invitations for this controller"));
            }
            INVITATIONS.save(deps.storage, &target, sender)?;
            ISSUED.save(deps.storage, (sender, &target), &())?;
            Ok(record(
                deps.storage,
                height,
                sender,
                "invite_card",
                None,
                None,
                Some(&target),
            )?
            .add_attribute("card", target))
        }
        ExecuteMsg::AcceptInvitation {} => {
            clear_invite(deps.storage, sender)?;
            MEMBERS.save(deps.storage, sender, &())?;
            cfg.member_count += 1;
            CONFIG.save(deps.storage, &cfg)?;
            Ok(record(
                deps.storage,
                height,
                sender,
                "accept_invitation",
                None,
                None,
                Some(sender),
            )?
            .add_attribute("card", sender))
        }
        ExecuteMsg::CancelInvitation { address } => {
            let target = card(deps.as_ref(), &address)?;
            clear_invite(deps.storage, &target)?;
            Ok(record(
                deps.storage,
                height,
                sender,
                "cancel_invitation",
                None,
                None,
                Some(&target),
            )?
            .add_attribute("card", target))
        }
        ExecuteMsg::RemoveCard { address } => {
            let target = card(deps.as_ref(), &address)?;
            if cfg.member_count <= 1 || !MEMBERS.has(deps.storage, &target) {
                return Err(invalid("Cannot remove the last or an inactive card"));
            }
            let pending = ISSUED
                .prefix(&target)
                .keys(deps.storage, None, None, Order::Ascending)
                .collect::<StdResult<Vec<_>>>()?;
            for invitee in &pending {
                clear_invite(deps.storage, invitee)?;
            }
            MEMBERS.remove(deps.storage, &target);
            cfg.member_count -= 1;
            CONFIG.save(deps.storage, &cfg)?;
            Ok(record(
                deps.storage,
                height,
                sender,
                "remove_card",
                None,
                None,
                Some(&target),
            )?
            .add_attribute("card", target)
            .add_attribute("invalidated", pending.len().to_string()))
        }
        ExecuteMsg::Transfer { recipient, amount } => {
            if amount.is_zero() {
                return Err(invalid("Amount must be positive"));
            }
            let to = destination(deps.as_ref(), &env, &cfg, code_id, &recipient)?;
            Ok(record(
                deps.storage,
                height,
                sender,
                "transfer",
                None,
                Some(amount),
                Some(&to),
            )?
            .add_attribute("recipient", &to)
            .add_attribute("amount", amount)
            .add_message(BankMsg::Send {
                to_address: to.into(),
                amount: vec![coin(amount.u128(), DENOM)],
            }))
        }
        ExecuteMsg::Buy {
            token_id,
            listing_id,
            price,
        } => {
            if price.is_zero() || listing_id.is_zero() {
                return Err(invalid("Expected positive price and listing ID"));
            }
            // The unhandled downstream failure rolls back the purchase record as well as funds.
            PURCHASES.save(
                deps.storage,
                &token_id,
                &Purchase {
                    listing_id,
                    price,
                    height: Uint64::new(env.block.height),
                    controller: sender.clone(),
                },
            )?;
            Ok(record(
                deps.storage,
                height,
                sender,
                "buy",
                Some(&token_id),
                Some(price),
                None,
            )?
            .add_attribute("listing_id", listing_id)
            .add_attribute("price_aipi", price)
            .add_message(WasmMsg::Execute {
                contract_addr: digital,
                msg: to_json_binary(&CollectionMsg::Buy {
                    token_id,
                    listing_id,
                })?,
                funds: vec![coin(price.u128(), DENOM)],
            }))
        }
        ExecuteMsg::List {
            token_id,
            price,
            expires_height,
            ..
        } => Ok(record(
            deps.storage,
            height,
            sender,
            "list",
            Some(&token_id),
            Some(price),
            None,
        )?
        .add_message(WasmMsg::Execute {
            contract_addr: digital,
            msg: to_json_binary(&CollectionMsg::List {
                token_id,
                price,
                expires_height,
            })?,
            funds: vec![],
        })),
        ExecuteMsg::Cancel { token_id, .. } => Ok(record(
            deps.storage,
            height,
            sender,
            "cancel",
            Some(&token_id),
            None,
            None,
        )?
        .add_message(WasmMsg::Execute {
            contract_addr: digital,
            msg: to_json_binary(&CollectionMsg::Cancel { token_id })?,
            funds: vec![],
        })),
        ExecuteMsg::TransferNft {
            ref token_id,
            ref recipient,
            ..
        }
        | ExecuteMsg::TransferPhysical {
            ref token_id,
            ref recipient,
            ..
        } => {
            let to = destination(deps.as_ref(), &env, &cfg, code_id, recipient)?;
            let (action, contract_addr, authorization) = match msg {
                ExecuteMsg::TransferPhysical { authorization, .. } => (
                    "transfer_physical",
                    cfg.physical
                        .ok_or_else(|| invalid("Physical collection disabled"))?
                        .into(),
                    Some(authorization),
                ),
                _ => ("transfer_nft", digital, None),
            };
            Ok(record(
                deps.storage,
                height,
                sender,
                action,
                Some(token_id),
                None,
                Some(&to),
            )?
            .add_attribute("recipient", &to)
            .add_message(WasmMsg::Execute {
                contract_addr,
                msg: to_json_binary(&CollectionMsg::TransferNft {
                    token_id: token_id.clone(),
                    recipient: to,
                    authorization,
                })?,
                funds: vec![],
            }))
        }
    }
}

#[entry_point]
pub fn query(deps: Deps, _env: Env, msg: QueryMsg) -> StdResult<Binary> {
    match msg {
        QueryMsg::Config {} => to_json_binary(&CONFIG.load(deps.storage)?),
        QueryMsg::Member { address } => {
            let address = card(deps, &address)?;
            let member = MEMBERS
                .has(deps.storage, &address)
                .then_some(AddressView { address });
            to_json_binary(&MemberResponse { member })
        }
        QueryMsg::Invitation { address } => {
            let address = card(deps, &address)?;
            let invitation = INVITATIONS
                .has(deps.storage, &address)
                .then_some(AddressView { address });
            to_json_binary(&InvitationResponse { invitation })
        }
        QueryMsg::Members {
            ref start_after,
            limit,
        }
        | QueryMsg::Invitations {
            ref start_after,
            limit,
        } => {
            let start = start_after
                .as_ref()
                .map(|addr| card(deps, addr))
                .transpose()?;
            let bound = start.as_ref().map(Bound::exclusive);
            let take = limit.unwrap_or(30).min(100) as usize;
            if matches!(msg, QueryMsg::Members { .. }) {
                let members = MEMBERS
                    .keys(deps.storage, bound, None, Order::Ascending)
                    .take(take)
                    .map(|r| r.map(|address| AddressView { address }))
                    .collect::<StdResult<_>>()?;
                to_json_binary(&MembersResponse { members })
            } else {
                let invitations = INVITATIONS
                    .keys(deps.storage, bound, None, Order::Ascending)
                    .take(take)
                    .map(|r| r.map(|address| AddressView { address }))
                    .collect::<StdResult<_>>()?;
                to_json_binary(&InvitationsResponse { invitations })
            }
        }
        QueryMsg::History { start_after, limit } => {
            let end = start_after.map(|cursor| Bound::exclusive(cursor.u64()));
            let entries = HISTORY
                .range(deps.storage, None, end, Order::Descending)
                .take(limit.unwrap_or(10).min(30) as usize)
                .map(|pair| pair.map(|(_, entry)| entry))
                .collect::<StdResult<_>>()?;
            to_json_binary(&HistoryResponse { entries })
        }
        QueryMsg::Purchase { token_id } => to_json_binary(&PurchaseResponse {
            purchase: PURCHASES.may_load(deps.storage, &token_id)?,
        }),
    }
}
