// The collection doubles capture calls, inject failures and advertise fixture checksums.
// Run the separate native-chain integration to exercise real collection Wasm and fees.
use cosmwasm_std::{
    coin, coins, to_json_binary, Addr, Api, Binary, Checksum, Deps, DepsMut, Empty, Env,
    MessageInfo, Response, StdError, StdResult, Uint128,
};
use cw_multi_test::{App, ContractWrapper, Executor};
use cw_storage_plus::Item;
use ipi_vault_v2::{execute, instantiate, query};
use serde_json::{json, Value};

const DIGITAL: &str = "d315bbd60df038f07eba2d748a683ca7b947d6379f9384edc8870e9678e30031";
const PHYSICAL: &str = "31c5713031532e33e5718107d03c2e44264058c98c9f2fd455464dcbe97d1d77";
const CALL: Item<Value> = Item::new("last");

fn controller(i: u8) -> Addr {
    cosmwasm_std::testing::MockApi::default()
        .addr_humanize(&vec![i; 20].into())
        .unwrap()
}

fn capture(deps: DepsMut, _: Env, info: MessageInfo, msg: Value) -> StdResult<Response> {
    if msg.get("buy").is_some()
        && (info.funds != coins(123, "aipi") || msg["buy"]["listing_id"] != "1")
    {
        return Err(StdError::generic_err("Rejected by collection"));
    }
    CALL.save(
        deps.storage,
        &json!({"sender":info.sender,"msg":msg,"funds":info.funds}),
    )?;
    Ok(Response::new())
}

fn collection(app: &mut App, checksum: &str, admin: Option<String>) -> Addr {
    let contract = ContractWrapper::new(
        capture,
        |_: DepsMut, _: Env, _: MessageInfo, _: Empty| -> StdResult<Response> {
            Ok(Response::new())
        },
        |deps: Deps, env: Env, msg: Value| -> StdResult<Binary> {
            if let Some(query) = msg.get("listing") {
                if let Some(last) = CALL.may_load(deps.storage)? {
                    let list = &last["msg"]["list"];
                    if list["token_id"] == query["token_id"]
                        && list["expires_height"]
                            .as_str()
                            .unwrap()
                            .parse::<u64>()
                            .unwrap()
                            > env.block.height
                    {
                        return to_json_binary(&json!({"listing":{
                            "token_id":list["token_id"],"seller":last["sender"],"listing_id":"7",
                            "price":list["price"],"expires_height":list["expires_height"]
                        }}));
                    }
                }
                return to_json_binary(&json!({"listing":null}));
            }
            to_json_binary(&CALL.load(deps.storage)?)
        },
    )
    .with_checksum(Checksum::from_hex(checksum).unwrap());
    let id = app.store_code(Box::new(contract));
    app.instantiate_contract(id, controller(1), &Empty {}, &[], "fixture", admin)
        .unwrap()
}

struct Fixture {
    app: App,
    vault_id: u64,
    vault: Addr,
    digital: Addr,
    physical: Addr,
    init: Value,
}

impl Fixture {
    fn new() -> Self {
        let mut app = App::new(|router, _, store| {
            router
                .bank
                .init_balance(store, &controller(1), coins(5000, "aipi"))
                .unwrap();
        });
        let digital = collection(&mut app, DIGITAL, None);
        let physical = collection(&mut app, PHYSICAL, None);
        let vault_id = app.store_code(Box::new(ContractWrapper::new(execute, instantiate, query)));
        let init = json!({"expected_chain_id":app.block_info().chain_id,"digital":digital,"physical":physical});
        let vault = app
            .instantiate_contract(
                vault_id,
                controller(1),
                &init,
                &coins(1000, "aipi"),
                "vault",
                None,
            )
            .unwrap();
        Self {
            app,
            vault_id,
            vault,
            digital,
            physical,
            init,
        }
    }
    fn call(&mut self, i: u8, msg: Value) {
        self.app
            .execute_contract(controller(i), self.vault.clone(), &msg, &[])
            .unwrap();
    }
    fn refuse(&mut self, i: u8, msg: Value) {
        let before = self.history();
        assert!(
            self.app
                .execute_contract(controller(i), self.vault.clone(), &msg, &[])
                .is_err(),
            "{msg}"
        );
        assert_eq!(self.history(), before);
    }
    fn read(&self, msg: Value) -> Value {
        self.app.wrap().query_wasm_smart(&self.vault, &msg).unwrap()
    }
    fn last(&self, addr: &Addr) -> Value {
        self.app.wrap().query_wasm_smart(addr, &Empty {}).unwrap()
    }
    fn history(&self) -> Value {
        self.read(json!({"history":{}}))["entries"].clone()
    }
    fn balance(&self, addr: &Addr) -> Uint128 {
        self.app.wrap().query_balance(addr, "aipi").unwrap().amount
    }
    fn invite(&mut self, i: u8) {
        self.call(1, json!({"invite_card":{"address":controller(i)}}));
    }
}

#[test]
fn discovery_events_point_to_the_affected_card() {
    let mut f = Fixture::new();
    let sender = controller(1);
    let second = controller(2);
    let result = f
        .app
        .instantiate_contract(
            f.vault_id,
            sender.clone(),
            &f.init,
            &[],
            "second wallet",
            None,
        )
        .unwrap();
    assert_eq!(
        f.app
            .wrap()
            .query_wasm_smart::<Value>(&result, &json!({"member":{"address":sender}}))
            .unwrap()["member"]["address"],
        sender.as_str()
    );
    for (actor, msg, action) in [
        (
            sender.clone(),
            json!({"invite_card":{"address":second}}),
            "invite_card",
        ),
        (
            second.clone(),
            json!({"accept_invitation":{}}),
            "accept_invitation",
        ),
        (
            sender,
            json!({"remove_card":{"address":second}}),
            "remove_card",
        ),
    ] {
        let response = f
            .app
            .execute_contract(actor, result.clone(), &msg, &[])
            .unwrap();
        let event = response.events.iter().find(|e| e.ty == "wasm").unwrap();
        for (key, value) in [
            ("action", action),
            ("card", second.as_str()),
            ("_contract_address", result.as_str()),
        ] {
            assert!(event
                .attributes
                .iter()
                .any(|a| a.key == key && a.value == value));
        }
    }
}

#[test]
fn one_owner_any_active_controller_no_sponsorship() {
    let mut f = Fixture::new();
    let chain = f.app.block_info().chain_id;
    assert_eq!(
        f.read(json!({"config":{}})),
        json!({"version":"2","digital":f.digital,"physical":f.physical,"chain_id":chain,"member_count":1,"denom":"aipi"})
    );
    let invited = controller(2);
    let transfer = json!({"transfer":{"recipient":controller(3),"amount":"70"}});
    f.refuse(1, json!({"remove_card":{"address":controller(1)}}));
    f.refuse(1, json!({"invite_card":{"address":controller(1)}}));
    f.refuse(1, json!({"invite_card":{"address":f.vault}}));
    f.invite(2);
    f.refuse(1, json!({"invite_card":{"address":invited}}));
    f.refuse(3, json!({"accept_invitation":{}}));
    f.refuse(2, transfer.clone());
    assert_eq!(f.balance(&invited), Uint128::zero());
    let addr = json!({"address":invited});
    assert_eq!(f.read(json!({"invitation":addr}))["invitation"], addr);
    f.call(2, json!({"accept_invitation":{}}));
    assert_eq!(
        f.read(json!({"invitation":addr}))["invitation"],
        Value::Null
    );
    assert_eq!(f.read(json!({"member":addr}))["member"], addr);
    assert_eq!(f.read(json!({"config":{}}))["member_count"], 2);
    assert_eq!(f.balance(&f.vault), Uint128::new(1000));
    f.refuse(2, json!({"accept_invitation":{}}));
    f.call(2, transfer.clone());
    assert_eq!(f.balance(&controller(3)), Uint128::new(70));
    f.call(1, json!({"remove_card":addr}));
    f.refuse(2, transfer.clone());
    f.refuse(
        2,
        json!({"buy":{"token_id":"x","listing_id":"1","price":"123"}}),
    );
    assert_eq!(f.history()[0]["action"], "remove_card");
    assert_eq!(f.history()[1]["address"], controller(3).as_str());
    assert_eq!(f.read(json!({"member":addr}))["member"], Value::Null);
    assert_eq!(f.balance(&f.vault), Uint128::new(930));
    f.refuse(
        1,
        json!({"transfer":{"recipient":controller(3),"amount":"0"}}),
    );
    f.refuse(
        1,
        json!({"transfer":{"recipient":controller(3),"amount":"931"}}),
    );
    assert!(f
        .app
        .execute_contract(
            controller(1),
            f.vault.clone(),
            &transfer,
            &[coin(1, "aipi")]
        )
        .is_err());
}

#[test]
fn removing_and_readding_an_inviter_cannot_revive_pending_invites() {
    let mut f = Fixture::new();
    f.invite(2);
    f.call(2, json!({"accept_invitation":{}}));
    for n in 3..35 {
        f.invite(n);
    }
    f.refuse(1, json!({"invite_card":{"address":controller(35)}}));
    f.call(2, json!({"cancel_invitation":{"address":controller(3)}}));
    f.invite(35);
    f.call(2, json!({"invite_card":{"address":controller(36)}}));
    let pending = f.read(json!({"invitations":{}}));
    assert_eq!(pending["invitations"].as_array().unwrap().len(), 30);
    let next = f.read(json!({"invitations":{"start_after":pending["invitations"][29]["address"]}}));
    assert_eq!(next["invitations"].as_array().unwrap().len(), 3);
    f.call(2, json!({"remove_card":{"address":controller(1)}}));
    f.call(2, json!({"invite_card":{"address":controller(1)}}));
    f.call(1, json!({"accept_invitation":{}}));
    f.refuse(35, json!({"accept_invitation":{}}));
    assert_eq!(
        f.read(json!({"invitations":{}}))["invitations"],
        json!([{"address":controller(36)}])
    );
    f.call(36, json!({"accept_invitation":{}}));
    let first = f.read(json!({"members":{"limit":1}}))["members"][0]["address"].clone();
    assert_eq!(
        f.read(json!({"members":{"start_after":first}}))["members"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let page = f.history();
    assert_eq!(page.as_array().unwrap().len(), 10);
    let cursor = page[9]["id"].as_str().unwrap().parse::<u64>().unwrap();
    let next = f.read(json!({"history":{"start_after":cursor.to_string(),"limit":1000}}));
    assert_eq!(next["entries"].as_array().unwrap().len(), 30);
    assert_eq!(next["entries"][0]["id"], (cursor - 1).to_string());
    assert_eq!(
        f.read(json!({"history":{"start_after":"1"}})),
        json!({"entries":[]})
    );
}

#[test]
fn vault_buys_and_other_controller_manages_the_same_nft() {
    let mut f = Fixture::new();
    let buy = |price: &str, listing: &str| json!({"buy":{"token_id":"a","listing_id":listing,"price":price}});
    let purchase = json!({"purchase":{"token_id":"a"}});
    f.refuse(1, buy("123", "2"));
    f.refuse(1, buy("122", "1"));
    assert_eq!(f.balance(&f.vault), Uint128::new(1000));
    assert_eq!(f.read(purchase.clone()), json!({"purchase":null}));
    f.call(1, buy("123", "1"));
    let receipt = json!({"purchase":{"price":"123","listing_id":"1","height":f.app.block_info().height.to_string(),"controller":controller(1)}});
    assert_eq!(f.read(purchase.clone()), receipt);
    assert_eq!(f.balance(&f.vault), Uint128::new(877));
    assert_eq!(
        f.last(&f.digital),
        json!({"sender":f.vault,"funds":[{"denom":"aipi","amount":"123"}],"msg":{"buy":{"token_id":"a","listing_id":"1"}}})
    );
    f.invite(2);
    f.call(2, json!({"accept_invitation":{}}));
    for (msg, expected) in [
        (
            json!({"list":{"token_id":"a","price":"250","expires_height":"123456"}}),
            "0",
        ),
        (json!({"cancel":{"token_id":"a"}}), "7"),
        (
            json!({"transfer_nft":{"token_id":"a","recipient":controller(3)}}),
            "0",
        ),
    ] {
        let mut guarded = msg.clone();
        guarded
            .as_object_mut()
            .unwrap()
            .values_mut()
            .next()
            .unwrap()["expected_listing_id"] = expected.into();
        f.call(2, guarded);
        assert_eq!(
            f.last(&f.digital),
            json!({"sender":f.vault,"funds":[],"msg":msg})
        );
    }
    f.refuse(2, buy("123", "3"));
    assert_eq!(f.read(purchase), receipt);
    let history = f.history();
    assert_eq!(history[0]["action"], "transfer_nft");
    assert_eq!(history[0]["controller"], controller(2).as_str());
    assert_eq!(history[2]["amount"], "250");
    assert_eq!(history[5]["token_id"], "a");
    assert_eq!(history[6]["id"], "1");
    assert_eq!(history[6]["action"], "instantiate");
}

#[test]
fn seller_actions_require_the_reviewed_active_listing() {
    let mut f = Fixture::new();
    let list = |id: &str| json!({"list":{"token_id":"a","price":"250","expires_height":"123456","expected_listing_id":id}});
    let cancel = |id: &str| json!({"cancel":{"token_id":"a","expected_listing_id":id}});
    let send = |id: &str| json!({"transfer_nft":{"token_id":"a","recipient":controller(3),"expected_listing_id":id}});
    f.refuse(
        1,
        json!({"list":{"token_id":"a","price":"250","expires_height":"123456"}}),
    );
    f.refuse(
        1,
        json!({"transfer_nft":{"token_id":"a","recipient":controller(3)}}),
    );
    f.refuse(1, list("7"));
    f.call(1, list("0"));
    let original = f.last(&f.digital);
    f.refuse(1, json!({"cancel":{"token_id":"a"}}));
    for id in ["0", "6", "8"] {
        f.refuse(1, list(id));
        f.refuse(1, cancel(id));
        f.refuse(1, send(id));
    }
    assert_eq!(f.last(&f.digital), original);
    f.app.update_block(|b| b.height = 123456);
    f.refuse(1, list("7"));
    f.refuse(1, cancel("7"));
    f.refuse(1, cancel("0"));
    f.refuse(1, send("7"));
    f.call(1, send("0"));
}

#[test]
fn physical_proof_is_forwarded_to_the_pinned_contract_only() {
    let mut f = Fixture::new();
    let fields = json!({"token_id":"item","recipient":controller(2),"authorization":{"sequence":"0","expires_height":"12450","signature":"AQID"}});
    let action = json!({"transfer_physical":fields});
    f.refuse(2, action.clone());
    f.refuse(
        1,
        json!({"transfer_physical":{"token_id":"item","recipient":controller(2)}}),
    );
    f.call(1, action.clone());
    assert_eq!(
        f.last(&f.physical),
        json!({"sender":f.vault,"funds":[],"msg":{"transfer_nft":fields}})
    );
    let mut init = f.init.clone();
    init.as_object_mut().unwrap().remove("physical");
    f.vault = f
        .app
        .instantiate_contract(f.vault_id, controller(1), &init, &[], "digital-only", None)
        .unwrap();
    assert_eq!(f.read(json!({"config":{}}))["physical"], Value::Null);
    f.refuse(1, action);
}

#[test]
fn reject_unsupported_destinations_and_mutable_or_wrong_collections() {
    let mut f = Fixture::new();
    let mutable = collection(&mut f.app, DIGITAL, Some(controller(1).into()));
    let mut wrong_chain = f.init.clone();
    wrong_chain["expected_chain_id"] = "elsewhere".into();
    let mut wrong_code = f.init.clone();
    wrong_code["digital"] = f.physical.to_string().into();
    let mut wrong_admin = f.init.clone();
    wrong_admin["digital"] = mutable.to_string().into();
    for init in [wrong_chain, wrong_code, wrong_admin] {
        assert!(f
            .app
            .instantiate_contract(f.vault_id, controller(1), &init, &[], "wrong", None)
            .is_err());
    }
    let mut digital_only = f.init.clone();
    digital_only["physical"] = Value::Null;
    let other = f
        .app
        .instantiate_contract(f.vault_id, controller(1), &digital_only, &[], "other", None)
        .unwrap();
    let admin = f
        .app
        .instantiate_contract(
            f.vault_id,
            controller(1),
            &f.init,
            &[],
            "admin",
            Some(controller(1).into()),
        )
        .unwrap();
    let dest = f
        .app
        .instantiate_contract(f.vault_id, controller(1), &f.init, &[], "destination", None)
        .unwrap();
    let send = |address: &Addr| json!({"transfer_nft":{"token_id":"a","recipient":address,"expected_listing_id":"0"}});
    for addr in [
        f.vault.clone(),
        f.digital.clone(),
        f.physical.clone(),
        admin.clone(),
        other,
    ] {
        f.refuse(1, send(&addr));
        f.refuse(1, json!({"transfer":{"recipient":addr,"amount":"1"}}));
    }
    f.refuse(1, json!({"execute":{"contract":f.digital,"msg":"e30="}}));
    f.refuse(
        1,
        json!({"buy":{"contract":f.digital,"token_id":"x","price":"123","listing_id":"1"}}),
    );
    f.call(1, send(&dest));
    assert_eq!(
        f.last(&f.digital)["msg"],
        json!({"transfer_nft":{"token_id":"a","recipient":dest}})
    );
    f.call(1, json!({"transfer":{"recipient":dest,"amount":"1"}}));
    assert_eq!(f.balance(&dest), Uint128::new(1));
    f.vault = admin;
    f.refuse(1, send(&dest));
}

#[test]
fn membership_guard_is_stateless_and_stops_a_removed_card_deposit() {
    use cosmwasm_std::{BankMsg, CosmosMsg, WasmMsg};
    let mut f = Fixture::new();
    let guard = json!({"assert_member":{}});
    let messages: Vec<CosmosMsg> = vec![
        WasmMsg::Execute {
            contract_addr: f.vault.to_string(),
            msg: to_json_binary(&guard).unwrap(),
            funds: vec![],
        }
        .into(),
        BankMsg::Send {
            to_address: f.vault.to_string(),
            amount: coins(99, "aipi"),
        }
        .into(),
    ];
    f.invite(2);
    f.refuse(2, guard.clone());
    f.refuse(1, json!({"assert_member":{"address":controller(1)}}));
    assert!(f
        .app
        .execute_contract(controller(1), f.vault.clone(), &guard, &coins(1, "aipi"))
        .is_err());
    let history = f.history();
    let result = f
        .app
        .execute_multi(controller(1), messages.clone())
        .unwrap();
    assert!(result[0].events.iter().any(|e| e
        .attributes
        .iter()
        .any(|a| a.key == "action" && a.value == "assert_member")));
    assert_eq!(f.history(), history);
    assert_eq!(f.balance(&f.vault), Uint128::new(1099));

    f.call(2, json!({"accept_invitation":{}}));
    f.call(2, json!({"remove_card":{"address":controller(1)}}));
    let before = f.history();
    let card_balance = f.balance(&controller(1));
    assert!(f.app.execute_multi(controller(1), messages).is_err());
    assert_eq!(f.balance(&controller(1)), card_balance);
    assert_eq!(f.balance(&f.vault), Uint128::new(1099));
    assert_eq!(f.history(), before);
    f.call(2, guard);
    assert_eq!(f.history(), before);
}
