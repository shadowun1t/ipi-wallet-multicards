//! Native conformance vector for independent Wallet and Pokédex clients.
//! Stargate accepts the feegrant messages without emulating fee accounting.
use cosmwasm_schema::cw_serde;
use cosmwasm_std::{
    coins, from_json, testing::MockApi, to_json_binary, to_json_string, Addr, CosmosMsg, Event,
    WasmMsg,
};
use cw_multi_test::{AppBuilder, ContractWrapper, Executor, StargateAccepting};
use ipi_card_vault::{contract as vault, msg as vm};
use ipi_payment_relay::{contract as relay, msg as rm};

#[cw_serde]
struct Trace {
    vault: Addr,
    controller: Addr,
    recipient: Addr,
    payment_id: String,
    amount: String,
    slots: Vec<u8>,
    route: Vec<String>,
    events: Vec<Event>,
}

#[test]
fn vault_payment_matches_client_fixture() {
    let api = MockApi::default().with_prefix("ipi");
    let first = api.addr_make("first");
    let controller = api.addr_make("controller");
    let recipient = api.addr_make("recipient");
    let mut app = AppBuilder::new()
        .with_api(api)
        .with_stargate(StargateAccepting)
        .build(|router, _, store| {
            router
                .bank
                .init_balance(store, &first, coins(100_001, "aipi"))
                .unwrap();
        });
    let vault_id = app.store_code(Box::new(ContractWrapper::new(
        vault::execute,
        vault::instantiate,
        vault::query,
    )));
    let relay_id = app.store_code(Box::new(ContractWrapper::new(
        relay::execute,
        relay::instantiate,
        relay::query,
    )));
    let vault = app
        .instantiate_contract(
            vault_id,
            first.clone(),
            &vm::InstantiateMsg {},
            &coins(100_001, "aipi"),
            "vault",
            None,
        )
        .unwrap();
    app.execute_contract(
        first.clone(),
        vault.clone(),
        &vm::ExecuteMsg::InviteCard {
            address: controller.to_string(),
        },
        &[],
    )
    .unwrap();
    app.execute_contract(
        controller.clone(),
        vault.clone(),
        &vm::ExecuteMsg::AcceptInvitation {},
        &[],
    )
    .unwrap();
    let pool: Vec<_> = (0..5)
        .map(|slot| {
            app.instantiate_contract(
                relay_id,
                controller.clone(),
                &rm::InstantiateMsg {
                    vault: vault.to_string(),
                    slot,
                },
                &[],
                format!("relay-{slot}"),
                None,
            )
            .unwrap()
        })
        .collect();
    let slots = vec![3u8, 1, 0, 4, 2];
    let route: Vec<String> = slots
        .iter()
        .map(|&s| pool[s as usize].to_string())
        .collect();
    let amount = 42_000u128;
    let payment_id = "a".repeat(64);
    let payment = |tail: &[String]| -> Vec<CosmosMsg> {
        vec![
            WasmMsg::Execute {
                contract_addr: vault.to_string(),
                msg: to_json_binary(&vm::ExecuteMsg::Transfer {
                    recipient: controller.to_string(),
                    amount: amount.into(),
                })
                .unwrap(),
                funds: vec![],
            }
            .into(),
            WasmMsg::Execute {
                contract_addr: route[0].clone(),
                msg: to_json_binary(&rm::ExecuteMsg::Forward {
                    controller: controller.to_string(),
                    route: tail.to_vec(),
                    recipient: recipient.to_string(),
                    payment_id: payment_id.clone(),
                })
                .unwrap(),
                funds: coins(amount, "aipi"),
            }
            .into(),
        ]
    };
    // Failure in message two must roll back the debit in message one.
    assert!(app
        .execute_multi(controller.clone(), payment(&route[2..]))
        .is_err());
    assert_eq!(
        app.wrap()
            .query_balance(&vault, "aipi")
            .unwrap()
            .amount
            .u128(),
        100_000
    );
    let response = app
        .execute_multi(controller.clone(), payment(&route[1..]))
        .unwrap();
    for (address, expected) in [(&vault, 58_000), (&controller, 1), (&recipient, amount)] {
        assert_eq!(
            app.wrap()
                .query_balance(address, "aipi")
                .unwrap()
                .amount
                .u128(),
            expected
        );
    }
    for address in pool {
        assert!(app
            .wrap()
            .query_balance(address, "aipi")
            .unwrap()
            .amount
            .is_zero());
    }
    app.execute_contract(
        first,
        vault.clone(),
        &vm::ExecuteMsg::RemoveCard {
            address: controller.to_string(),
        },
        &[],
    )
    .unwrap();
    assert!(app
        .execute_multi(controller.clone(), payment(&route[1..]))
        .is_err());

    let events = response
        .into_iter()
        .flat_map(|r| r.events)
        .filter(|e| e.ty == "wasm-ipi_payment_relay")
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 5);
    let trace = Trace {
        vault,
        controller,
        recipient,
        payment_id,
        amount: amount.to_string(),
        slots,
        route,
        events,
    };
    println!("{}", to_json_string(&trace).unwrap());
    assert_eq!(
        trace,
        from_json::<Trace>(include_bytes!("fixtures/vault-route.json")).unwrap()
    );
}
