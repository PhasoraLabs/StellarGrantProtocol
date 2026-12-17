use soroban_sdk::{Address, Env, Symbol, Val, Vec};

use crate::errors::ContractError;
use crate::interfaces::{HookReceiverClient, OracleClient};

/// Call a hook receiver contract's `on_hook` function using the typed interface.
/// Returns false if the call fails (non-fatal).
pub fn call_hook_receiver(
    env: &Env,
    contract: &Address,
    event_type: u32,
    payload: soroban_sdk::Bytes,
) -> bool {
    let client = HookReceiverClient::new(env, contract);
    client.try_on_hook(&event_type, &payload).is_ok()
}

/// Read a price from an oracle contract using the typed interface.
pub fn read_oracle_price(
    env: &Env,
    oracle_contract: &Address,
    token: &Address,
) -> Result<(i128, u64), ContractError> {
    let client = OracleClient::new(env, oracle_contract);
    client
        .try_price(token)
        .map_err(|_| ContractError::InvalidInput)?
        .map_err(|_| ContractError::InvalidInput)
}

/// Safely invoke a contract method by symbol, returning `Err` on trap/wrong
/// type/missing contract instead of aborting the whole transaction.
///
/// Restored from the pre-merge branch — used by `relay::dispatch_action`
/// to invoke `contributor_register` / `milestone_submit` on the same
/// contract as `RelayableAction::ContributorRegister` / `MilestoneSubmit`.
pub fn safe_call(
    env: &Env,
    contract: &Address,
    symbol: &Symbol,
    args: Vec<Val>,
) -> Result<(), ContractError> {
    env.try_invoke_contract::<soroban_sdk::Error, Val>(contract, symbol, args)
        .map(|_| ())
        .map_err(|_| ContractError::InvalidInput)
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::{
        contract, contractimpl, contracttype,
        testutils::{Address as _, Events as _},
        Bytes, IntoVal,
    };

    fn main_contract(env: &Env) -> Address {
        env.register(crate::StellarGrantsContract, ())
    }

    #[contracttype]
    #[derive(Clone)]
    enum HookStore {
        LastHook,
    }

    /// Mock hook receiver that records the forwarded event type and payload
    /// so tests can assert invocation forwarding (#1560).
    #[contract]
    struct MockHookReceiver;

    #[contractimpl]
    impl MockHookReceiver {
        pub fn on_hook(env: Env, event: u32, payload: Bytes) {
            env.storage()
                .instance()
                .set(&HookStore::LastHook, &(event, payload));
        }
    }

    /// Mock oracle whose `price` returns a fixed quote.
    #[contract]
    struct MockOracle;

    #[contractimpl]
    impl MockOracle {
        pub fn price(_env: Env, _token: Address) -> (i128, u64) {
            (12_345, 678)
        }
    }

    /// Mock oracle whose `price` traps, for error propagation coverage.
    #[contract]
    struct PanickingOracle;

    #[contractimpl]
    impl PanickingOracle {
        pub fn price(_env: Env, _token: Address) -> (i128, u64) {
            panic!("deliberately broken oracle")
        }
    }

    #[test]
    fn test_call_hook_receiver_failure_returns_false() {
        let env = Env::default();
        let contract = Address::generate(&env);
        let payload = Bytes::new(&env);
        assert!(!call_hook_receiver(&env, &contract, 1, payload));
    }

    #[test]
    fn test_call_hook_receiver_forwards_event_and_payload() {
        let env = Env::default();
        let main = main_contract(&env);
        let hook = env.register(MockHookReceiver, ());

        let mut payload = Bytes::new(&env);
        payload.push_back(7);
        payload.push_back(9);

        env.as_contract(&main, || {
            assert!(call_hook_receiver(&env, &hook, 42, payload.clone()));
        });

        env.as_contract(&hook, || {
            let (event, stored): (u32, Bytes) = env
                .storage()
                .instance()
                .get(&HookStore::LastHook)
                .unwrap();
            assert_eq!(event, 42);
            assert_eq!(stored.len(), 2);
            assert_eq!(stored.get(0).unwrap(), 7);
            assert_eq!(stored.get(1).unwrap(), 9);
        });
    }

    #[test]
    fn test_read_oracle_price_decodes_returned_quote() {
        let env = Env::default();
        let main = main_contract(&env);
        let oracle = env.register(MockOracle, ());
        let token = Address::generate(&env);

        env.as_contract(&main, || {
            assert_eq!(
                read_oracle_price(&env, &oracle, &token),
                Ok((12_345, 678))
            );
        });
    }

    #[test]
    fn test_read_oracle_price_propagates_trap_as_error() {
        let env = Env::default();
        let main = main_contract(&env);
        let oracle = env.register(PanickingOracle, ());
        let token = Address::generate(&env);

        env.as_contract(&main, || {
            assert_eq!(
                read_oracle_price(&env, &oracle, &token),
                Err(ContractError::InvalidInput)
            );
        });
    }

    #[test]
    fn test_safe_call_forwards_arguments_and_reports_failure() {
        let env = Env::default();
        let main = main_contract(&env);
        let hook = env.register(MockHookReceiver, ());

        let mut payload = Bytes::new(&env);
        payload.push_back(3);

        let mut args: Vec<Val> = Vec::new(&env);
        args.push_back(11u32.to_val());
        args.push_back(payload.clone().to_val());

        env.as_contract(&main, || {
            // Forwarding a real invocation succeeds.
            assert_eq!(
                safe_call(&env, &hook, &Symbol::new(&env, "on_hook"), args),
                Ok(())
            );
            // A missing function surfaces as a clean error, not a panic.
            let empty: Vec<Val> = Vec::new(&env);
            assert_eq!(
                safe_call(&env, &hook, &Symbol::new(&env, "nope"), empty),
                Err(ContractError::InvalidInput)
            );
        });

        env.as_contract(&hook, || {
            let (event, stored): (u32, Bytes) = env
                .storage()
                .instance()
                .get(&HookStore::LastHook)
                .unwrap();
            assert_eq!(event, 11);
            assert_eq!(stored.len(), 1);
            assert_eq!(stored.get(0).unwrap(), 3);
        });
    }
}
