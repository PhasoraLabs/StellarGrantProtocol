//! Per-module circuit breakers.
//!
//! A breaker pauses one [`ProtocolModule`] (Grants, Streaming, Bounty, ...)
//! without pausing the whole contract. Entry points of a guarded module call
//! [`require_open`] first and fail with [`ContractError::ModuleTripped`]
//! while its breaker is tripped.
//!
//! # Trip
//!
//! Breakers are tripped explicitly; there is no automatic failure counter
//! or threshold. [`trip`] needs the global admin or an address with
//! `Role::EmergencyPauser`. `emergency::pause` trips every module in
//! [`ALL_MODULES`] at once through [`trip_internal`]. Tripping a module that
//! is already tripped overwrites its [`BreakerState`], including the reason
//! and the auto-reset ledger.
//!
//! # Reset
//!
//! * **Manual**: [`reset`], with the same authority as [`trip`], deletes
//!   the breaker state. `emergency::unpause` resets every module through
//!   [`reset_internal`].
//! * **Automatic expiry**: if the trip set `auto_reset_ledger = Some(n)`, the
//!   breaker counts as expired once the ledger sequence is strictly greater
//!   than `n`. Ledger `n` itself is still tripped. Expiry is applied lazily:
//!   the first [`require_open`], [`is_open`], or [`tripped_modules`] call
//!   that sees an expired breaker deletes its state and publishes
//!   [`BreakerAutoReset`]. [`auto_reset_expired`] applies it to every module
//!   at once. Until one of these runs, [`get_state`] still shows the expired
//!   breaker as tripped.
//!
//! `auto_reset_ledger` is not validated. A ledger already in the past makes
//! the breaker expire on the next check, and `None` means it stays tripped
//! until a manual reset.

use soroban_sdk::{contractevent, Address, Env, String, Vec};

use crate::access_control;
use crate::errors::ContractError;
use crate::storage::Storage;
use crate::types::{BreakerState, ProtocolModule, Role};

/// Published by every trip, including re-trips of a tripped module.
#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreakerTripped {
    pub module: ProtocolModule,
    pub tripped_by: Address,
    pub reason: String,
}

/// Published by a manual reset of a tripped module.
#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreakerReset {
    pub module: ProtocolModule,
    pub reset_by: Address,
}

/// Published when an expired breaker is cleared by its auto-reset ledger.
#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreakerAutoReset {
    pub module: ProtocolModule,
}

/// Every module guarded by a circuit breaker. `emergency::pause` trips all of
/// them and `emergency::unpause` resets all of them, so keep them in sync here.
pub const ALL_MODULES: [ProtocolModule; 12] = [
    ProtocolModule::Grants,
    ProtocolModule::Streaming,
    ProtocolModule::Bounty,
    ProtocolModule::Dao,
    ProtocolModule::Staking,
    ProtocolModule::Vesting,
    ProtocolModule::MatchingPool,
    ProtocolModule::Crowdfund,
    ProtocolModule::Insurance,
    ProtocolModule::Relay,
    ProtocolModule::TokenSwap,
    ProtocolModule::Oracle,
];

fn require_emergency_pauser(env: &Env, caller: &Address) -> Result<(), ContractError> {
    let is_admin = Storage::get_global_admin(env) == Some(caller.clone());
    let has_role = access_control::has_role(env, caller, Role::EmergencyPauser);
    if !is_admin && !has_role {
        return Err(ContractError::Unauthorized);
    }
    Ok(())
}

/// Trip `module` without any auth check. Callers must authorize `caller`
/// themselves (used by `emergency::pause`). See [`trip`] for the effects.
pub fn trip_internal(
    env: &Env,
    caller: &Address,
    module: ProtocolModule,
    reason: String,
    auto_reset_ledger: Option<u32>,
) -> Result<(), ContractError> {
    let state = BreakerState {
        module: module.clone(),
        tripped: true,
        tripped_by: Some(caller.clone()),
        tripped_at: Some(env.ledger().timestamp()),
        reason: Some(reason.clone()),
        auto_reset_ledger,
    };
    Storage::set_breaker_state(env, &state);

    BreakerTripped {
        module,
        tripped_by: caller.clone(),
        reason,
    }
    .publish(env);

    Ok(())
}

/// Trip `module`'s breaker, blocking its guarded entry points.
///
/// Stores a [`BreakerState`] with `tripped_by = caller`, `tripped_at` set to
/// the ledger timestamp, `reason`, and `auto_reset_ledger`, replacing any
/// previous state, and publishes [`BreakerTripped`].
///
/// # Arguments
///
/// * `auto_reset_ledger`: `Some(n)` lets the breaker expire once the ledger
///   sequence is greater than `n`; `None` keeps it tripped until [`reset`].
///
/// # Auth
///
/// `caller` must authorize the call and be the global admin or hold
/// `Role::EmergencyPauser`.
///
/// # Errors
///
/// * [`ContractError::Unauthorized`]: `caller` has neither.
pub fn trip(
    env: &Env,
    caller: &Address,
    module: ProtocolModule,
    reason: String,
    auto_reset_ledger: Option<u32>,
) -> Result<(), ContractError> {
    caller.require_auth();
    require_emergency_pauser(env, caller)?;
    trip_internal(env, caller, module, reason, auto_reset_ledger)
}

/// Manually clear `module`'s breaker.
///
/// Deletes the stored state, so [`get_state`] returns the default
/// untripped state, and publishes [`BreakerReset`]. A breaker that has
/// expired but not been cleared yet is still stored as tripped and can be
/// reset this way.
///
/// # Auth
///
/// Same as [`trip`]: global admin or `Role::EmergencyPauser`.
///
/// # Errors
///
/// * [`ContractError::Unauthorized`]: `caller` has neither.
/// * [`ContractError::BreakerNotTripped`]: the module has no tripped state.
pub fn reset(env: &Env, caller: &Address, module: ProtocolModule) -> Result<(), ContractError> {
    caller.require_auth();
    require_emergency_pauser(env, caller)?;

    let prev = Storage::get_breaker_state(env, &module);
    if prev.as_ref().map(|s| !s.tripped).unwrap_or(true) {
        return Err(ContractError::BreakerNotTripped);
    }

    Storage::remove_breaker(env, &module);

    BreakerReset {
        module,
        reset_by: caller.clone(),
    }
    .publish(env);

    Ok(())
}

/// Clear a module's breaker without auth checks; a no-op if it isn't tripped.
/// Callers must have authorized the caller themselves (used by unpause).
pub fn reset_internal(env: &Env, caller: &Address, module: ProtocolModule) {
    if Storage::get_breaker_state(env, &module)
        .map(|s| s.tripped)
        .unwrap_or(false)
    {
        Storage::remove_breaker(env, &module);
        BreakerReset {
            module,
            reset_by: caller.clone(),
        }
        .publish(env);
    }
}

/// Guard for module entry points: `Ok(())` if `module` is not tripped.
///
/// If the breaker is tripped but expired (ledger sequence greater than its
/// `auto_reset_ledger`), clears it, publishes [`BreakerAutoReset`], and
/// returns `Ok(())`. So this can write storage even though it is a check.
///
/// # Errors
///
/// * [`ContractError::ModuleTripped`]: tripped and not expired.
pub fn require_open(env: &Env, module: ProtocolModule) -> Result<(), ContractError> {
    if let Some(state) = Storage::get_breaker_state(env, &module) {
        if state.tripped {
            if let Some(reset_ledger) = state.auto_reset_ledger {
                if env.ledger().sequence() > reset_ledger {
                    Storage::remove_breaker(env, &module);
                    BreakerAutoReset { module }.publish(env);
                    return Ok(());
                }
            }
            return Err(ContractError::ModuleTripped);
        }
    }
    Ok(())
}

/// `true` if `module` is open. Same as [`require_open`]`.is_ok()`,
/// including clearing an expired breaker as a side effect.
pub fn is_open(env: &Env, module: ProtocolModule) -> bool {
    require_open(env, module).is_ok()
}

/// The stored breaker state of `module`, or an untripped default when none
/// is stored. Read-only: it does not apply expiry, so an expired but
/// uncleared breaker still reads as tripped.
pub fn get_state(env: &Env, module: ProtocolModule) -> BreakerState {
    Storage::get_breaker_state(env, &module).unwrap_or(BreakerState {
        module: module.clone(),
        tripped: false,
        tripped_by: None,
        tripped_at: None,
        reason: None,
        auto_reset_ledger: None,
    })
}

/// Modules in [`ALL_MODULES`] whose breakers are tripped and not expired.
///
/// Expired breakers it encounters are cleared (with [`BreakerAutoReset`])
/// and left out of the result. Bounded by the 12 modules in [`ALL_MODULES`].
pub fn tripped_modules(env: &Env) -> Vec<ProtocolModule> {
    let all_modules = ALL_MODULES;

    let mut result: Vec<ProtocolModule> = Vec::new(env);
    for m in all_modules.iter() {
        if let Some(state) = Storage::get_breaker_state(env, m) {
            if state.tripped {
                if let Some(reset_ledger) = state.auto_reset_ledger {
                    if env.ledger().sequence() > reset_ledger {
                        Storage::remove_breaker(env, m);
                        BreakerAutoReset { module: m.clone() }.publish(env);
                        continue;
                    }
                }
                result.push_back(m.clone());
            }
        }
    }
    result
}

/// Clear every expired breaker in [`ALL_MODULES`], publishing
/// [`BreakerAutoReset`] for each, and return how many were cleared.
///
/// Expired means tripped with `auto_reset_ledger = Some(n)` and a current
/// ledger sequence greater than `n`. Breakers without an auto-reset ledger
/// are never touched. Needs no auth: it only applies expiries that the
/// tripping caller already scheduled. Bounded by the 12 modules.
pub fn auto_reset_expired(env: &Env) -> u32 {
    let all_modules = ALL_MODULES;

    let mut count = 0;
    let current_ledger = env.ledger().sequence();
    for m in all_modules.iter() {
        if let Some(state) = Storage::get_breaker_state(env, m) {
            if state.tripped {
                if let Some(reset_ledger) = state.auto_reset_ledger {
                    if current_ledger > reset_ledger {
                        Storage::remove_breaker(env, m);
                        BreakerAutoReset { module: m.clone() }.publish(env);
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StellarGrantsContract;
    use crate::StellarGrantsContractClient;
    use soroban_sdk::testutils::{Address as _, Ledger};
    use soroban_sdk::Env;

    fn setup(env: &Env) -> (soroban_sdk::Address, Address) {
        let contract_id = env.register(StellarGrantsContract, ());
        let admin = Address::generate(env);
        let client = StellarGrantsContractClient::new(env, &contract_id);
        client.set_global_admin(&admin, &admin);
        env.as_contract(&contract_id, || {
            crate::access_control::bootstrap_super_admin(env, &admin).unwrap();
        });
        (contract_id, admin)
    }

    #[test]
    fn test_trip_and_require_open_fails() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);

        env.as_contract(&contract_id, || {
            trip(
                &env,
                &admin,
                ProtocolModule::Streaming,
                String::from_str(&env, "bug found"),
                None,
            )
            .unwrap();
        });

        let result = env.as_contract(&contract_id, || {
            require_open(&env, ProtocolModule::Streaming)
        });
        assert_eq!(result, Err(ContractError::ModuleTripped));

        assert!(
            env.as_contract(&contract_id, || require_open(&env, ProtocolModule::Grants)
                .is_ok())
        );
    }

    #[test]
    fn test_reset_restores_operation() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);

        env.as_contract(&contract_id, || {
            trip(
                &env,
                &admin,
                ProtocolModule::Grants,
                String::from_str(&env, "maintenance"),
                None,
            )
            .unwrap();
        });

        assert!(!env.as_contract(&contract_id, || is_open(&env, ProtocolModule::Grants)));

        env.as_contract(&contract_id, || {
            reset(&env, &admin, ProtocolModule::Grants).unwrap();
        });
        assert!(env.as_contract(&contract_id, || is_open(&env, ProtocolModule::Grants)));
    }

    #[test]
    fn test_auto_reset_after_ledger() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);

        let reset_ledger = env.ledger().sequence() + 10;
        env.as_contract(&contract_id, || {
            trip(
                &env,
                &admin,
                ProtocolModule::Insurance,
                String::from_str(&env, "auto"),
                Some(reset_ledger),
            )
            .unwrap();
        });

        assert!(!env.as_contract(&contract_id, || is_open(&env, ProtocolModule::Insurance)));

        env.ledger().with_mut(|li| li.sequence_number += 20);

        assert!(env.as_contract(&contract_id, || is_open(&env, ProtocolModule::Insurance)));
    }

    #[test]
    fn test_tripped_modules_list() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);

        env.as_contract(&contract_id, || {
            trip(
                &env,
                &admin,
                ProtocolModule::Streaming,
                String::from_str(&env, "test"),
                None,
            )
            .unwrap();
        });
        env.as_contract(&contract_id, || {
            trip(
                &env,
                &admin,
                ProtocolModule::Oracle,
                String::from_str(&env, "test2"),
                None,
            )
            .unwrap();
        });

        let tripped = env.as_contract(&contract_id, || tripped_modules(&env));
        assert!(tripped.contains(ProtocolModule::Streaming));
        assert!(tripped.contains(ProtocolModule::Oracle));
        assert!(!tripped.contains(ProtocolModule::Grants));
    }

    #[test]
    fn test_get_state_default() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, _) = setup(&env);

        env.as_contract(&contract_id, || {
            let state = get_state(&env, ProtocolModule::Grants);
            assert!(!state.tripped);
            assert_eq!(state.module, ProtocolModule::Grants);
        });
    }

    #[test]
    fn test_reset_not_tripped_fails() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);

        let result = env.as_contract(&contract_id, || reset(&env, &admin, ProtocolModule::Grants));
        assert_eq!(result, Err(ContractError::BreakerNotTripped));
    }

    #[test]
    fn test_auto_reset_expired() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);

        let reset_ledger = env.ledger().sequence() + 5;
        env.as_contract(&contract_id, || {
            trip(
                &env,
                &admin,
                ProtocolModule::Relay,
                String::from_str(&env, "auto"),
                Some(reset_ledger),
            )
            .unwrap();
        });

        env.ledger().with_mut(|li| li.sequence_number += 10);
        let count = env.as_contract(&contract_id, || auto_reset_expired(&env));
        assert_eq!(count, 1);
        assert!(env.as_contract(&contract_id, || is_open(&env, ProtocolModule::Relay)));
    }

    /// #950: EmergencyPauser role (non-admin) can trip and reset circuit breakers.
    #[test]
    fn test_emergency_pauser_role_can_trip_and_reset() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);
        let emergency_pauser = Address::generate(&env);

        // Grant EmergencyPauser role to non-admin
        env.as_contract(&contract_id, || {
            crate::access_control::grant_role(
                &env,
                &admin,
                &emergency_pauser,
                Role::EmergencyPauser,
                None,
            )
            .unwrap();
        });

        // Non-admin with EmergencyPauser role can trip
        env.as_contract(&contract_id, || {
            trip(
                &env,
                &emergency_pauser,
                ProtocolModule::Streaming,
                String::from_str(&env, "emergency"),
                None,
            )
            .unwrap();
        });

        assert!(!env.as_contract(&contract_id, || is_open(&env, ProtocolModule::Streaming)));

        // Non-admin with EmergencyPauser role can reset
        env.as_contract(&contract_id, || {
            reset(&env, &emergency_pauser, ProtocolModule::Streaming).unwrap();
        });

        assert!(env.as_contract(&contract_id, || is_open(&env, ProtocolModule::Streaming)));
    }

    /// #950: Address without EmergencyPauser role or admin cannot trip.
    #[test]
    fn test_unauthorized_cannot_trip() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);
        let unauthorized = Address::generate(&env);

        let result = env.as_contract(&contract_id, || {
            trip(
                &env,
                &unauthorized,
                ProtocolModule::Streaming,
                String::from_str(&env, "test"),
                None,
            )
        });
        assert_eq!(result, Err(ContractError::Unauthorized));
    }

    /// #950: Global admin retains ability to trip and reset.
    #[test]
    fn test_global_admin_can_trip_and_reset() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);

        env.as_contract(&contract_id, || {
            trip(
                &env,
                &admin,
                ProtocolModule::Grants,
                String::from_str(&env, "admin trip"),
                None,
            )
            .unwrap();
        });

        assert!(!env.as_contract(&contract_id, || is_open(&env, ProtocolModule::Grants)));

        env.as_contract(&contract_id, || {
            reset(&env, &admin, ProtocolModule::Grants).unwrap();
        });

        assert!(env.as_contract(&contract_id, || is_open(&env, ProtocolModule::Grants)));
    }

    // ── Documented behaviour (Issue #1537) ─────────────────────────────────

    fn trip_with(env: &Env, contract_id: &Address, admin: &Address, auto: Option<u32>) {
        env.as_contract(contract_id, || {
            trip(
                env,
                admin,
                ProtocolModule::Bounty,
                String::from_str(env, "r"),
                auto,
            )
            .unwrap();
        });
    }

    #[test]
    fn test_expiry_is_strictly_after_auto_reset_ledger_and_lazy() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);
        let n = env.ledger().sequence() + 5;
        trip_with(&env, &contract_id, &admin, Some(n));

        env.ledger().with_mut(|li| li.sequence_number = n);
        assert_eq!(
            env.as_contract(&contract_id, || require_open(&env, ProtocolModule::Bounty)),
            Err(ContractError::ModuleTripped)
        );

        env.ledger().with_mut(|li| li.sequence_number = n + 1);
        // Not cleared until something checks it.
        assert!(
            env.as_contract(&contract_id, || get_state(&env, ProtocolModule::Bounty)
                .tripped)
        );
        assert!(env.as_contract(&contract_id, || is_open(&env, ProtocolModule::Bounty)));
        assert!(
            !env.as_contract(&contract_id, || get_state(&env, ProtocolModule::Bounty)
                .tripped)
        );
    }

    #[test]
    fn test_retrip_overwrites_auto_reset_ledger() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);
        trip_with(
            &env,
            &contract_id,
            &admin,
            Some(env.ledger().sequence() + 1),
        );
        trip_with(&env, &contract_id, &admin, None);

        env.ledger().with_mut(|li| li.sequence_number += 100);
        assert!(!env.as_contract(&contract_id, || is_open(&env, ProtocolModule::Bounty)));
        assert_eq!(
            env.as_contract(&contract_id, || get_state(&env, ProtocolModule::Bounty))
                .auto_reset_ledger,
            None
        );
    }

    #[test]
    fn test_auto_reset_expired_skips_breakers_without_expiry() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);
        trip_with(&env, &contract_id, &admin, Some(env.ledger().sequence()));
        env.as_contract(&contract_id, || {
            trip(
                &env,
                &admin,
                ProtocolModule::Dao,
                String::from_str(&env, "manual"),
                None,
            )
            .unwrap();
        });
        env.ledger().with_mut(|li| li.sequence_number += 1);

        assert_eq!(
            env.as_contract(&contract_id, || auto_reset_expired(&env)),
            1
        );
        assert_eq!(
            env.as_contract(&contract_id, || auto_reset_expired(&env)),
            0
        );
        let tripped = env.as_contract(&contract_id, || tripped_modules(&env));
        assert_eq!(tripped.len(), 1);
        assert_eq!(tripped.get(0).unwrap(), ProtocolModule::Dao);
    }

    #[test]
    fn test_expired_but_uncleared_breaker_can_be_reset_manually() {
        let env = Env::default();
        env.mock_all_auths();
        let (contract_id, admin) = setup(&env);
        trip_with(&env, &contract_id, &admin, Some(env.ledger().sequence()));
        env.ledger().with_mut(|li| li.sequence_number += 1);

        env.as_contract(&contract_id, || {
            reset(&env, &admin, ProtocolModule::Bounty).unwrap();
        });
        let r = env.as_contract(&contract_id, || reset(&env, &admin, ProtocolModule::Bounty));
        assert_eq!(r, Err(ContractError::BreakerNotTripped));
    }
}
