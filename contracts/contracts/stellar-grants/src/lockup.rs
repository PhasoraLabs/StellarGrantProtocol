//! Payout lockups: hold a milestone payout in the contract until a fixed time.
//!
//! A lockup is a **single cliff**, not a vesting schedule. There is one
//! `unlocks_at` timestamp per `(grant_id, milestone_idx)`; before it nothing can
//! be released, from it onward the whole amount can be released at once. There is
//! no linear or stepped vesting and no partial release.
//!
//! # Lifecycle
//!
//! ```text
//!   attach_lockup          lock_payout               release
//!   (grant owner)          (global admin)            (holder, at/after unlocks_at)
//!        |                      |                          |
//!        v                      v                          v
//!   Active, amount 0  --->  Active, amount > 0  --->  Released
//!        |                      |
//!        +----------------------+--- revoke (global admin) ---> Revoked
//! ```
//!
//! | Step | Function | Contract entrypoint | Who may call it |
//! |------|----------|---------------------|-----------------|
//! | Create the time lock | [`attach_lockup`] | `lockup_attach` | the grant's owner |
//! | Move funds in | [`lock_payout`] | `lockup_lock_payout` | the global admin |
//! | Pay out | [`release`] | `lockup_release` | the lockup's holder |
//! | Cancel and refund | [`revoke`] | `lockup_revoke` | the global admin |
//! | Is it claimable? | [`is_unlocked`] | `lockup_is_unlocked` | anyone |
//! | Read the record | [`get_lockup`] | `lockup_get` | anyone |
//!
//! # Rules that apply throughout
//!
//! * **Time boundary.** `unlocks_at` is inclusive for [`release`] and
//!   [`is_unlocked`] (they succeed at exactly `unlocks_at`), and it is also the
//!   last moment [`lock_payout`] is accepted.
//! * **One slot per milestone.** A lockup is keyed by `(grant_id, milestone_idx)`
//!   and holds a single payout. A `Released` or `Revoked` lockup keeps its slot,
//!   so a new one cannot be attached for the same milestone.
//! * **Terminal states.** `Released` and `Revoked` are final. The `released_at`
//!   field is set in both cases (it records the revocation time for `Revoked`).
//! * **Circuit breaker.** [`attach_lockup`], [`lock_payout`], [`release`] and
//!   [`revoke`] fail with `ContractError::ModuleTripped` while the `Vesting`
//!   module is tripped. The read functions are not affected.
//! * **Storage.** Records live in persistent storage under
//!   `DataKey::Lockup(grant_id, milestone_idx)`; every write extends the TTL.
//!
//! # Things to know
//!
//! * [`lock_payout`] only accepts the global admin as `holder` and records that
//!   address as the lockup's holder, so the same address is the only one that can
//!   later [`release`] it, and the released funds go to it.
//! * [`revoke`] returns locked funds to the **grant owner**, not to the holder.
//! * A lockup that never received funds can still be released: [`release`] makes
//!   a zero-amount transfer of the grant's token and the lockup ends as
//!   `Released`. That relies on the token accepting a zero transfer.

use soroban_sdk::{token, Address, Env};

use crate::circuit_breaker;
use crate::errors::ContractError;
use crate::events::{LockupAttached, LockupReleased, LockupRevoked};
use crate::storage::helpers::{PERSISTENT_TTL_EXTEND_TO, PERSISTENT_TTL_THRESHOLD};
use crate::storage::{DataKey, Storage};
use crate::types::{LockupRecord, LockupStatus, ProtocolModule};

fn get_lockup_key(grant_id: u64, milestone_idx: u32) -> DataKey {
    DataKey::Lockup(grant_id, milestone_idx)
}

/// Reads the lockup record for a milestone.
///
/// Read-only and requires no authorization. It does not extend the record's TTL;
/// only writes do.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `grant_id` - ID of the grant
/// * `milestone_idx` - Zero-based index of the milestone
///
/// # Returns
/// `Some(LockupRecord)` with the holder, token, amount, `unlocks_at`, status and
/// timestamps; `None` if no lockup was attached for that milestone.
///
/// # Errors
/// None.
pub fn get_lockup(env: &Env, grant_id: u64, milestone_idx: u32) -> Option<LockupRecord> {
    env.storage()
        .persistent()
        .get(&get_lockup_key(grant_id, milestone_idx))
}

/// Persist a lockup and extend its TTL so it is not archived while vesting.
fn save_lockup(env: &Env, record: &LockupRecord) {
    let key = get_lockup_key(record.grant_id, record.milestone_idx);
    env.storage().persistent().set(&key, record);
    env.storage()
        .persistent()
        .extend_ttl(&key, PERSISTENT_TTL_THRESHOLD, PERSISTENT_TTL_EXTEND_TO);
}

/// Attaches an empty time lock to a milestone payout.
///
/// Creates an `Active` lockup that unlocks `lockup_duration_seconds` after the
/// current ledger timestamp. It holds no funds yet (`amount` is `0`): the funds
/// arrive later through [`lock_payout`]. The record starts with the owner as
/// `holder` and the grant's token as `token`; both are overwritten by
/// [`lock_payout`].
///
/// `milestone_idx` is not checked against the grant's milestone count, so a
/// lockup can be attached to an index the grant does not have.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `owner` - Owner of the grant; must authorize the call
/// * `grant_id` - ID of the grant
/// * `milestone_idx` - Zero-based index of the milestone to lock
/// * `lockup_duration_seconds` - Seconds from now until the lockup unlocks; must
///   be greater than `0`
///
/// # Returns
/// `Ok(())` once the lockup is stored. Publishes `LockupAttached` with the
/// computed `unlocks_at`.
///
/// # Errors
/// * `ContractError::ModuleTripped` - if the `Vesting` circuit breaker is tripped
/// * `ContractError::GrantNotFound` - if `grant_id` does not exist
/// * `ContractError::Unauthorized` - if `owner` does not own the grant
/// * `ContractError::LockupAlreadyExists` - if the milestone already has a
///   lockup in any state, including `Released` and `Revoked`
/// * `ContractError::InvalidInput` - if the duration is `0` or the unlock time
///   would overflow
pub fn attach_lockup(
    env: &Env,
    owner: &Address,
    grant_id: u64,
    milestone_idx: u32,
    lockup_duration_seconds: u64,
) -> Result<(), ContractError> {
    owner.require_auth();
    circuit_breaker::require_open(env, ProtocolModule::Vesting)?;

    let grant = Storage::get_grant(env, grant_id).ok_or(ContractError::GrantNotFound)?;
    if grant.owner != *owner {
        return Err(ContractError::Unauthorized);
    }

    if get_lockup(env, grant_id, milestone_idx).is_some() {
        return Err(ContractError::LockupAlreadyExists);
    }

    let now = env.ledger().timestamp();
    let unlocks_at = now
        .checked_add(lockup_duration_seconds)
        .ok_or(ContractError::InvalidInput)?;

    if unlocks_at <= now {
        return Err(ContractError::InvalidInput);
    }

    let record = LockupRecord {
        grant_id,
        milestone_idx,
        holder: owner.clone(),
        token: grant.token.clone(),
        amount: 0,
        unlocks_at,
        unlocks_at_ledger: 0,
        status: LockupStatus::Active,
        locked_at: 0,
        released_at: None,
    };

    save_lockup(env, &record);
    LockupAttached {
        grant_id,
        milestone_idx,
        owner: owner.clone(),
        unlocks_at,
    }
    .publish(env);
    Ok(())
}

/// Moves a payout into an attached lockup.
///
/// Pulls `amount` of `token` from `holder` into the contract and records it on
/// the lockup, together with `holder`, `token`, the lock time, and an estimate of
/// the unlock ledger (`unlocks_at_ledger`, assuming 5 seconds per ledger). A
/// lockup holds one payout: once funded it cannot be funded again.
///
/// `holder` must be the global admin. The function takes no separate caller
/// argument and does not call `require_auth` itself; the funds are authorized by
/// the token transfer out of `holder`. The token and amount are whatever the
/// caller passes: neither is checked against the grant or the milestone here.
///
/// The lockup window must still be open: the call is refused once the ledger
/// timestamp is **past** `unlocks_at` (exactly at `unlocks_at` is still accepted).
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `grant_id` - ID of the grant
/// * `milestone_idx` - Zero-based index of the milestone
/// * `holder` - The global admin; the source of the funds and the address
///   recorded as the lockup's holder
/// * `token` - Token contract of the payout
/// * `amount` - Amount to lock, in the token's smallest unit
///
/// # Returns
/// `Ok(())` once the funds are transferred and the record is saved.
///
/// # Errors
/// * `ContractError::ModuleTripped` - if the `Vesting` circuit breaker is tripped
/// * `ContractError::Unauthorized` - if no global admin is set, or `holder` is
///   not the global admin
/// * `ContractError::LockupNotFound` - if no lockup was attached for the milestone
/// * `ContractError::InvalidState` - if the lockup is not `Active` or already
///   holds funds
/// * `ContractError::NotYetUnlocked` - if the unlock time has already passed.
///   The name is misleading here: the lockup window is over, not still pending.
pub fn lock_payout(
    env: &Env,
    grant_id: u64,
    milestone_idx: u32,
    holder: &Address,
    token: &Address,
    amount: i128,
) -> Result<(), ContractError> {
    circuit_breaker::require_open(env, ProtocolModule::Vesting)?;
    let admin = Storage::get_global_admin(env).ok_or(ContractError::Unauthorized)?;
    if admin != *holder {
        return Err(ContractError::Unauthorized);
    }

    let key = get_lockup_key(grant_id, milestone_idx);
    let mut record: LockupRecord = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(ContractError::LockupNotFound)?;

    // A lockup holds a single payout; locking again would overwrite `amount`
    // and strand the funds already transferred in.
    if record.status != LockupStatus::Active || record.amount != 0 {
        return Err(ContractError::InvalidState);
    }

    let now = env.ledger().timestamp();
    if now > record.unlocks_at {
        return Err(ContractError::NotYetUnlocked);
    }

    token::Client::new(env, token).transfer(holder, &env.current_contract_address(), &amount);

    record.holder = holder.clone();
    record.token = token.clone();
    record.amount = amount;
    record.locked_at = now;

    let ledger_sequence = env.ledger().sequence();
    let remaining_ledgers = record.unlocks_at.saturating_sub(now) / 5;
    let ledger_delta =
        u32::try_from(remaining_ledgers.min(u64::from(u32::MAX))).unwrap_or(u32::MAX);
    record.unlocks_at_ledger = ledger_sequence.saturating_add(ledger_delta);

    save_lockup(env, &record);
    Ok(())
}

/// Pays a lockup out to its holder once it has unlocked.
///
/// Transfers the lockup's `amount` of `token` from the contract to `holder`,
/// marks the lockup `Released` and records `released_at`. The whole amount is paid
/// at once; there is no partial release.
///
/// Works from exactly `unlocks_at` onward. It does not require funds to have been
/// locked: a lockup that never went through [`lock_payout`] has `amount == 0`, so
/// releasing it makes a zero-amount transfer of the grant's token (which the token
/// must accept, or the call fails) and still moves the lockup to the terminal
/// `Released` state, after which it can no longer be funded.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `holder` - The lockup's recorded holder; must authorize the call and receives
///   the funds
/// * `grant_id` - ID of the grant
/// * `milestone_idx` - Zero-based index of the milestone
///
/// # Returns
/// The amount transferred to `holder`. Publishes `LockupReleased`.
///
/// # Errors
/// * `ContractError::ModuleTripped` - if the `Vesting` circuit breaker is tripped
/// * `ContractError::LockupNotFound` - if no lockup exists for the milestone
/// * `ContractError::LockupAlreadyReleased` - if the lockup is no longer
///   `Active`. This is also returned for a `Revoked` lockup.
/// * `ContractError::Unauthorized` - if `holder` is not the recorded holder
/// * `ContractError::NotYetUnlocked` - if the ledger timestamp is before
///   `unlocks_at`
pub fn release(
    env: &Env,
    holder: &Address,
    grant_id: u64,
    milestone_idx: u32,
) -> Result<i128, ContractError> {
    holder.require_auth();
    circuit_breaker::require_open(env, ProtocolModule::Vesting)?;

    let key = get_lockup_key(grant_id, milestone_idx);
    let mut record: LockupRecord = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(ContractError::LockupNotFound)?;

    if record.status != LockupStatus::Active {
        return Err(ContractError::LockupAlreadyReleased);
    }

    if record.holder != *holder {
        return Err(ContractError::Unauthorized);
    }

    let now = env.ledger().timestamp();
    if now < record.unlocks_at {
        return Err(ContractError::NotYetUnlocked);
    }

    let amount = record.amount;
    token::Client::new(env, &record.token).transfer(
        &env.current_contract_address(),
        holder,
        &amount,
    );

    record.status = LockupStatus::Released;
    record.released_at = Some(now);
    save_lockup(env, &record);

    LockupReleased {
        grant_id,
        milestone_idx,
        holder: holder.clone(),
        amount,
    }
    .publish(env);
    Ok(amount)
}

/// Reports whether a lockup can be released right now, time-wise.
///
/// `true` only when the lockup exists, is `Active`, and the ledger timestamp is at
/// or after `unlocks_at`. It looks at time and status only, not funds: an
/// unfunded lockup past its unlock time also reports `true`. A missing,
/// `Released` or `Revoked` lockup reports `false`.
///
/// Read-only and requires no authorization.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `grant_id` - ID of the grant
/// * `milestone_idx` - Zero-based index of the milestone
///
/// # Returns
/// `true` if [`release`] would no longer fail on timing, `false` otherwise.
///
/// # Errors
/// None.
pub fn is_unlocked(env: &Env, grant_id: u64, milestone_idx: u32) -> bool {
    match get_lockup(env, grant_id, milestone_idx) {
        Some(record) => {
            record.status == LockupStatus::Active && env.ledger().timestamp() >= record.unlocks_at
        }
        None => false,
    }
}

/// Cancels a lockup and refunds any funds it holds to the grant owner.
///
/// Admin-only escape hatch for fraud or dispute resolution. Moves the lockup to
/// `Revoked`, records the revocation time in `released_at`, and, if funds were
/// locked, transfers them from the contract to the **grant's owner** (not to the
/// holder who funded them). An unfunded lockup is simply marked `Revoked`.
///
/// Allowed at any time while the lockup is `Active`, before or after
/// `unlocks_at`, up until it is released. Once revoked, [`release`] can no longer
/// reach the record.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `admin` - The global admin; must authorize the call
/// * `grant_id` - ID of the grant
/// * `milestone_idx` - Zero-based index of the milestone
///
/// # Returns
/// `Ok(())`. Publishes `LockupRevoked` with the refunded amount (`0` if none).
///
/// # Errors
/// * `ContractError::ModuleTripped` - if the `Vesting` circuit breaker is tripped
/// * `ContractError::LockupRevocationUnauthorized` - if no global admin is set, or
///   `admin` is not the global admin
/// * `ContractError::LockupNotFound` - if no lockup exists for the milestone
/// * `ContractError::LockupAlreadyRevoked` - if the lockup is no longer `Active`.
///   This is also returned for a lockup that was already `Released`.
/// * `ContractError::GrantNotFound` - if the grant no longer exists
pub fn revoke(
    env: &Env,
    admin: &Address,
    grant_id: u64,
    milestone_idx: u32,
) -> Result<(), ContractError> {
    circuit_breaker::require_open(env, ProtocolModule::Vesting)?;
    admin.require_auth();

    if Storage::get_global_admin(env) != Some(admin.clone()) {
        return Err(ContractError::LockupRevocationUnauthorized);
    }

    let key = get_lockup_key(grant_id, milestone_idx);
    let mut record: LockupRecord = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(ContractError::LockupNotFound)?;

    if record.status != LockupStatus::Active {
        return Err(ContractError::LockupAlreadyRevoked);
    }

    // Once revoked, `release` can no longer reach the record, so any funds
    // already pulled in by `lock_payout` must go back to the grant owner here
    // or they are stranded in the contract.
    let grant = Storage::get_grant(env, grant_id).ok_or(ContractError::GrantNotFound)?;

    record.status = LockupStatus::Revoked;
    record.released_at = Some(env.ledger().timestamp());
    save_lockup(env, &record);

    if record.amount > 0 {
        token::Client::new(env, &record.token).transfer(
            &env.current_contract_address(),
            &grant.owner,
            &record.amount,
        );
    }

    LockupRevoked {
        grant_id,
        milestone_idx,
        admin: admin.clone(),
        returned_amount: record.amount,
    }
    .publish(env);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::testutils::{Address as _, Events as _, Ledger};
    use soroban_sdk::{Address, Env};

    fn make_grant(env: &Env, owner: &Address) -> crate::types::Grant {
        crate::types::Grant {
            id: 1,
            owner: owner.clone(),
            title: soroban_sdk::String::from_str(env, "Test Grant"),
            description: soroban_sdk::String::from_str(env, "Desc"),
            token: Address::generate(env),
            status: crate::types::GrantStatus::Active,
            total_amount: 10_000,
            milestone_amount: 5_000,
            reviewers: soroban_sdk::Vec::new(env),
            total_milestones: 3,
            milestones_paid_out: 0,
            escrow_balance: 0,
            funders: soroban_sdk::Vec::new(env),
            reason: None,
            timestamp: env.ledger().timestamp(),
            require_compliance: None,
        }
    }

    fn set_ledger(env: &Env, timestamp: u64, sequence: u32) {
        env.ledger().set(soroban_sdk::testutils::LedgerInfo {
            timestamp,
            protocol_version: 25,
            sequence_number: sequence,
            base_reserve: 10,
            network_id: Default::default(),
            min_temp_entry_ttl: 100_000,
            min_persistent_entry_ttl: 100_000,
            max_entry_ttl: 1_000_000,
        });
    }

    /// Registers a Stellar asset and mints `holder` enough to cover any payout
    /// the tests lock.
    fn funded_token(env: &Env, holder: &Address) -> Address {
        let token = env
            .register_stellar_asset_contract_v2(Address::generate(env))
            .address();
        soroban_sdk::token::StellarAssetClient::new(env, &token).mint(holder, &100_000);
        token
    }

    fn setup() -> (Env, Address, Address) {
        let env = Env::default();
        // lock_payout pulls funds from the holder through the token contract,
        // which requires the holder's auth below the test's contract frame.
        env.mock_all_auths_allowing_non_root_auth();
        let admin = Address::generate(&env);
        let owner = Address::generate(&env);
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            Storage::set_global_admin(&env, &admin);
            let grant = make_grant(&env, &owner);
            Storage::set_grant(&env, 1, &grant);
        });
        set_ledger(&env, 1000, 100);
        (env, admin, owner)
    }

    // The functions under test read storage and call `require_auth`, so each
    // call runs in its own contract frame, as a separate invocation would.

    fn attach_lockup(
        env: &Env,
        owner: &Address,
        grant_id: u64,
        milestone_idx: u32,
        lockup_duration_seconds: u64,
    ) -> Result<(), ContractError> {
        crate::test_utils::in_contract(env, || {
            super::attach_lockup(env, owner, grant_id, milestone_idx, lockup_duration_seconds)
        })
    }

    fn lock_payout(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        holder: &Address,
        token: &Address,
        amount: i128,
    ) -> Result<(), ContractError> {
        crate::test_utils::in_contract(env, || {
            super::lock_payout(env, grant_id, milestone_idx, holder, token, amount)
        })
    }

    fn release(
        env: &Env,
        holder: &Address,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Result<i128, ContractError> {
        crate::test_utils::in_contract(env, || super::release(env, holder, grant_id, milestone_idx))
    }

    fn revoke(
        env: &Env,
        admin: &Address,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Result<(), ContractError> {
        crate::test_utils::in_contract(env, || super::revoke(env, admin, grant_id, milestone_idx))
    }

    fn get_lockup(env: &Env, grant_id: u64, milestone_idx: u32) -> Option<LockupRecord> {
        crate::test_utils::in_contract(env, || super::get_lockup(env, grant_id, milestone_idx))
    }

    fn is_unlocked(env: &Env, grant_id: u64, milestone_idx: u32) -> bool {
        crate::test_utils::in_contract(env, || super::is_unlocked(env, grant_id, milestone_idx))
    }

    fn trip_vesting(env: &Env, admin: &Address) {
        crate::test_utils::in_contract(env, || {
            crate::circuit_breaker::trip(
                env,
                admin,
                crate::types::ProtocolModule::Vesting,
                soroban_sdk::String::from_str(env, "test"),
                None,
            )
            .unwrap();
        });
    }

    // ── attach_lockup ─────────────────────────────────────────────────────

    #[test]
    fn attach_lockup_happy_path() {
        let (env, _admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let record = get_lockup(&env, 1, 0).unwrap();
        assert_eq!(record.status, LockupStatus::Active);
        assert_eq!(record.holder, owner);
        assert_eq!(record.grant_id, 1);
        assert_eq!(record.milestone_idx, 0);
        assert_eq!(record.unlocks_at, 1000 + 604_800);
        assert_eq!(record.amount, 0);
    }

    #[test]
    fn attach_lockup_duplicate_rejected() {
        let (env, _admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let err = attach_lockup(&env, &owner, 1, 0, 300_000);
        assert_eq!(err, Err(ContractError::LockupAlreadyExists));
    }

    #[test]
    fn attach_lockup_different_milestones_allowed() {
        let (env, _admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        attach_lockup(&env, &owner, 1, 1, 604_800).unwrap();
        assert!(get_lockup(&env, 1, 0).is_some());
        assert!(get_lockup(&env, 1, 1).is_some());
    }

    #[test]
    fn attach_lockup_grant_not_found() {
        let env = Env::default();
        env.mock_all_auths();
        crate::test_utils::register_contract(&env);
        let owner = Address::generate(&env);
        set_ledger(&env, 1000, 100);
        let err = attach_lockup(&env, &owner, 999, 0, 604_800);
        assert_eq!(err, Err(ContractError::GrantNotFound));
    }

    #[test]
    fn attach_lockup_wrong_owner_unauthorized() {
        let (env, _admin, owner) = setup();
        let stranger = Address::generate(&env);
        let err = attach_lockup(&env, &stranger, 1, 0, 604_800);
        assert_eq!(err, Err(ContractError::Unauthorized));
    }

    #[test]
    fn attach_lockup_records_unlocks_at() {
        let (env, _admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 500).unwrap();
        let record = get_lockup(&env, 1, 0).unwrap();
        assert_eq!(record.unlocks_at, 1500);
        let grant = crate::test_utils::in_contract(&env, || Storage::get_grant(&env, 1).unwrap());
        assert_eq!(record.token, grant.token);
    }

    #[test]
    fn attach_lockup_sets_active_status() {
        let (env, _admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 2, 1_000).unwrap();
        let record = get_lockup(&env, 1, 2).unwrap();
        assert_eq!(record.status, LockupStatus::Active);
        assert_eq!(record.released_at, None);
    }

    // ── lock_payout ───────────────────────────────────────────────────────

    #[test]
    fn lock_payout_happy_path() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 5_000).unwrap();
        let record = get_lockup(&env, 1, 0).unwrap();
        assert_eq!(record.amount, 5_000);
        assert_eq!(record.holder, admin);
        assert_eq!(record.token, payout_token);
        assert_eq!(record.locked_at, 1000);
    }

    #[test]
    fn lock_payout_unauthorized_non_admin() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let stranger = Address::generate(&env);
        let payout_token = funded_token(&env, &admin);
        let err = lock_payout(&env, 1, 0, &stranger, &payout_token, 5_000);
        assert_eq!(err, Err(ContractError::Unauthorized));
    }

    #[test]
    fn lock_payout_lockup_not_found() {
        let (env, admin, _owner) = setup();
        let payout_token = funded_token(&env, &admin);
        let err = lock_payout(&env, 1, 0, &admin, &payout_token, 5_000);
        assert_eq!(err, Err(ContractError::LockupNotFound));
    }

    #[test]
    fn lock_payout_already_locked() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 5_000).unwrap();
        let err = lock_payout(&env, 1, 0, &admin, &payout_token, 3_000);
        assert_eq!(err, Err(ContractError::InvalidState));
    }

    #[test]
    fn lock_payout_after_unlocks_at_rejected() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        set_ledger(&env, 1200, 140);
        let payout_token = funded_token(&env, &admin);
        let err = lock_payout(&env, 1, 0, &admin, &payout_token, 5_000);
        assert_eq!(err, Err(ContractError::NotYetUnlocked));

        let record = get_lockup(&env, 1, 0).unwrap();
        assert_eq!(record.amount, 0);
        assert_eq!(record.unlocks_at_ledger, 0);
    }

    // ── release ───────────────────────────────────────────────────────────

    #[test]
    fn release_before_unlocks_at_rejected() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 5_000).unwrap();
        // Still within lockup period (1000 + 604800 = 605800, current is 1000)
        let err = release(&env, &admin, 1, 0);
        assert_eq!(err, Err(ContractError::NotYetUnlocked));
    }

    #[test]
    fn release_after_unlocks_at_succeeds() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 5_000).unwrap();
        // Advance past unlock time
        set_ledger(&env, 1200, 140);
        let amount = release(&env, &admin, 1, 0).unwrap();
        assert_eq!(amount, 5_000);
        let record = get_lockup(&env, 1, 0).unwrap();
        assert_eq!(record.status, LockupStatus::Released);
        assert_eq!(record.released_at, Some(1200));
    }

    #[test]
    fn release_exactly_at_unlocks_at_succeeds() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 2_500).unwrap();
        // Advance to exactly unlock time
        set_ledger(&env, 1100, 120);
        let amount = release(&env, &admin, 1, 0).unwrap();
        assert_eq!(amount, 2_500);
    }

    #[test]
    fn release_wrong_holder_unauthorized() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 5_000).unwrap();
        set_ledger(&env, 1200, 140);
        let stranger = Address::generate(&env);
        let err = release(&env, &stranger, 1, 0);
        assert_eq!(err, Err(ContractError::Unauthorized));
    }

    #[test]
    fn release_double_release_rejected() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 5_000).unwrap();
        set_ledger(&env, 1200, 140);
        release(&env, &admin, 1, 0).unwrap();
        let err = release(&env, &admin, 1, 0);
        assert_eq!(err, Err(ContractError::LockupAlreadyReleased));
    }

    #[test]
    fn release_lockup_not_found() {
        let (env, admin, _owner) = setup();
        set_ledger(&env, 1200, 140);
        let err = release(&env, &admin, 1, 0);
        assert_eq!(err, Err(ContractError::LockupNotFound));
    }

    #[test]
    fn release_returns_correct_amount() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 9_999).unwrap();
        set_ledger(&env, 1200, 140);
        let amount = release(&env, &admin, 1, 0).unwrap();
        assert_eq!(amount, 9_999);
    }

    // ── revoke ────────────────────────────────────────────────────────────

    #[test]
    fn revoke_happy_path() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        revoke(&env, &admin, 1, 0).unwrap();
        let record = get_lockup(&env, 1, 0).unwrap();
        assert_eq!(record.status, LockupStatus::Revoked);
        assert_eq!(record.released_at, Some(1000));
    }

    #[test]
    fn revoke_wrong_admin_unauthorized() {
        let (env, _admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let stranger = Address::generate(&env);
        let err = revoke(&env, &stranger, 1, 0);
        assert_eq!(err, Err(ContractError::LockupRevocationUnauthorized));
    }

    #[test]
    fn revoke_double_revoke_rejected() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        revoke(&env, &admin, 1, 0).unwrap();
        let err = revoke(&env, &admin, 1, 0);
        assert_eq!(err, Err(ContractError::LockupAlreadyRevoked));
    }

    #[test]
    fn revoke_lockup_not_found() {
        let (env, admin, _owner) = setup();
        let err = revoke(&env, &admin, 1, 0);
        assert_eq!(err, Err(ContractError::LockupNotFound));
    }

    #[test]
    fn revoke_then_release_rejected() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        revoke(&env, &admin, 1, 0).unwrap();
        set_ledger(&env, 2_000_000, 400_000);
        let err = release(&env, &admin, 1, 0);
        assert_eq!(err, Err(ContractError::LockupAlreadyReleased));
    }

    #[test]
    fn revoke_after_lock_payout() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 5_000).unwrap();
        revoke(&env, &admin, 1, 0).unwrap();
        let record = get_lockup(&env, 1, 0).unwrap();
        assert_eq!(record.status, LockupStatus::Revoked);
        assert_eq!(record.amount, 5_000);
    }

    #[test]
    fn revoke_returns_locked_funds_to_grant_owner() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 5_000).unwrap();

        let token_client = soroban_sdk::token::Client::new(&env, &payout_token);
        let contract = crate::test_utils::in_contract(&env, || env.current_contract_address());
        assert_eq!(token_client.balance(&contract), 5_000);
        assert_eq!(token_client.balance(&owner), 0);

        revoke(&env, &admin, 1, 0).unwrap();

        assert_eq!(token_client.balance(&contract), 0);
        assert_eq!(token_client.balance(&owner), 5_000);
    }

    // ── is_unlocked ───────────────────────────────────────────────────────

    #[test]
    fn is_unlocked_false_before_time() {
        let (env, _admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        assert!(!is_unlocked(&env, 1, 0));
    }

    #[test]
    fn is_unlocked_true_after_time() {
        let (env, _admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        set_ledger(&env, 1000 + 200, 120);
        assert!(is_unlocked(&env, 1, 0));
    }

    #[test]
    fn is_unlocked_false_for_nonexistent() {
        let (env, _admin, _owner) = setup();
        assert!(!is_unlocked(&env, 999, 0));
    }

    #[test]
    fn is_unlocked_false_after_release() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 5_000).unwrap();
        set_ledger(&env, 1200, 140);
        release(&env, &admin, 1, 0).unwrap();
        assert!(!is_unlocked(&env, 1, 0));
    }

    #[test]
    fn is_unlocked_false_after_revoke() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        revoke(&env, &admin, 1, 0).unwrap();
        set_ledger(&env, 2_000_000, 400_000);
        assert!(!is_unlocked(&env, 1, 0));
    }

    // ── get_lockup ────────────────────────────────────────────────────────

    #[test]
    fn get_lockup_none_for_nonexistent() {
        let (env, _admin, _owner) = setup();
        assert_eq!(get_lockup(&env, 999, 0), None);
    }

    #[test]
    fn get_lockup_returns_record() {
        let (env, _admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let record = get_lockup(&env, 1, 0).unwrap();
        assert_eq!(record.holder, owner);
        assert_eq!(record.grant_id, 1);
    }

    // ── authorization checks ──────────────────────────────────────────────

    #[test]
    #[should_panic(expected = "Error(Auth, InvalidAction)")]
    fn attach_lockup_auth_check() {
        let env = Env::default();
        // Do NOT mock auths to verify require_auth is called
        crate::test_utils::register_contract(&env);
        let owner = Address::generate(&env);
        let grant = make_grant(&env, &owner);
        crate::test_utils::in_contract(&env, || Storage::set_grant(&env, 1, &grant));
        set_ledger(&env, 1000, 100);
        // Without mock_all_auths, require_auth traps for the owner
        let _ = attach_lockup(&env, &owner, 1, 0, 604_800);
    }

    #[test]
    fn release_auth_check() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 5_000).unwrap();
        set_ledger(&env, 2_000_000, 400_000);

        // A fresh env doesn't have the lockup
        let env2 = Env::default();
        env2.mock_all_auths();
        crate::test_utils::register_contract(&env2);
        let admin2 = Address::generate(&env2);
        let err = release(&env2, &admin2, 1, 0);
        assert_eq!(err, Err(ContractError::LockupNotFound));
    }

    #[test]
    fn revoke_auth_check() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let stranger = Address::generate(&env);
        // stranger is not admin, so revoke should fail even with mock_all_auths
        // because it checks Storage::get_global_admin != Some(stranger)
        let err = revoke(&env, &stranger, 1, 0);
        assert_eq!(err, Err(ContractError::LockupRevocationUnauthorized));
    }

    // ── edge cases ────────────────────────────────────────────────────────

    #[test]
    fn attach_lockup_rejects_expiry_at_or_before_current_timestamp() {
        let (env, _admin, owner) = setup();
        // Current ledger timestamp is 1000.
        // A duration of 0 sets unlocks_at == now (1000), which is rejected.
        let err = attach_lockup(&env, &owner, 1, 0, 0);
        assert_eq!(err, Err(ContractError::InvalidInput));
        assert!(get_lockup(&env, 1, 0).is_none());
    }

    #[test]
    fn release_when_unlocked_after_ledger_advance() {
        let (env, admin, owner) = setup();
        // Create lockup with positive duration (future expiry).
        attach_lockup(&env, &owner, 1, 0, 10).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 1_000).unwrap();
        // Advance ledger to unlocks_at (1000 + 10 = 1010)
        set_ledger(&env, 1010, 102);
        let amount = release(&env, &admin, 1, 0).unwrap();
        assert_eq!(amount, 1_000);
    }

    #[test]
    fn multiple_grants_independent_lockups() {
        let (env, admin, owner) = setup();
        let grant2 = {
            let mut g = make_grant(&env, &owner);
            g.id = 2;
            g
        };
        crate::test_utils::in_contract(&env, || Storage::set_grant(&env, 2, &grant2));
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        attach_lockup(&env, &owner, 2, 0, 200).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 1_000).unwrap();
        lock_payout(&env, 2, 0, &admin, &payout_token, 2_000).unwrap();
        // Release grant 1 at t=1100 (past 1000+100)
        set_ledger(&env, 1100, 120);
        let a1 = release(&env, &admin, 1, 0).unwrap();
        assert_eq!(a1, 1_000);
        // Grant 2 not yet unlocked (unlocks at 1200)
        let err = release(&env, &admin, 2, 0);
        assert_eq!(err, Err(ContractError::NotYetUnlocked));
    }

    // ── circuit breaker integration ─────────────────────────────────────────

    #[test]
    fn vesting_circuit_breaker_blocks_attach_lockup() {
        let (env, admin, owner) = setup();

        // Trip the Vesting circuit breaker
        trip_vesting(&env, &admin);

        // attach_lockup should fail with ModuleTripped
        let err = attach_lockup(&env, &owner, 1, 0, 604_800);
        assert_eq!(err, Err(ContractError::ModuleTripped));
    }

    #[test]
    fn vesting_circuit_breaker_blocks_lock_payout() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();

        // Trip the Vesting circuit breaker
        trip_vesting(&env, &admin);

        let payout_token = funded_token(&env, &admin);
        let err = lock_payout(&env, 1, 0, &admin, &payout_token, 5_000);
        assert_eq!(err, Err(ContractError::ModuleTripped));
    }

    #[test]
    fn vesting_circuit_breaker_blocks_release() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        let payout_token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &payout_token, 5_000).unwrap();
        set_ledger(&env, 1200, 140);

        // Trip the Vesting circuit breaker
        trip_vesting(&env, &admin);

        let err = release(&env, &admin, 1, 0);
        assert_eq!(err, Err(ContractError::ModuleTripped));
    }

    #[test]
    fn vesting_circuit_breaker_blocks_revoke() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();

        // Trip the Vesting circuit breaker
        trip_vesting(&env, &admin);

        let err = revoke(&env, &admin, 1, 0);
        assert_eq!(err, Err(ContractError::ModuleTripped));
    }

    #[test]
    fn vesting_circuit_breaker_reset_allows_operations() {
        let (env, admin, owner) = setup();

        // Trip the Vesting circuit breaker
        trip_vesting(&env, &admin);

        // Verify attach_lockup is blocked
        let err = attach_lockup(&env, &owner, 1, 0, 604_800);
        assert_eq!(err, Err(ContractError::ModuleTripped));

        // Reset the breaker
        crate::test_utils::in_contract(&env, || {
            crate::circuit_breaker::reset(&env, &admin, crate::types::ProtocolModule::Vesting)
                .unwrap();
        });

        // attach_lockup should now succeed
        attach_lockup(&env, &owner, 1, 0, 604_800).unwrap();
        let record = get_lockup(&env, 1, 0).unwrap();
        assert_eq!(record.status, LockupStatus::Active);
    }

    // ── storage TTL (#1573) ───────────────────────────────────────────────

    fn lockup_ttl(env: &Env) -> u32 {
        use soroban_sdk::testutils::storage::Persistent as _;
        crate::test_utils::in_contract(env, || {
            env.storage().persistent().get_ttl(&get_lockup_key(1, 0))
        })
    }

    /// Advances the ledger until the lockup TTL is below the bump threshold.
    fn decay_ttl(env: &Env) {
        env.ledger().with_mut(|li| {
            li.sequence_number += PERSISTENT_TTL_EXTEND_TO - PERSISTENT_TTL_THRESHOLD / 2;
        });
        assert!(lockup_ttl(env) < PERSISTENT_TTL_THRESHOLD);
    }

    fn setup_ttl() -> (Env, Address, Address) {
        let (env, admin, owner) = setup();
        env.ledger()
            .with_mut(|li| li.max_entry_ttl = PERSISTENT_TTL_EXTEND_TO * 2);
        attach_lockup(&env, &owner, 1, 0, 500).unwrap();
        (env, admin, owner)
    }

    #[test]
    fn attach_lock_and_release_extend_lockup_ttl() {
        let (env, admin, _owner) = setup_ttl();
        assert_eq!(lockup_ttl(&env), PERSISTENT_TTL_EXTEND_TO);

        decay_ttl(&env);
        let token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &token, 5_000).unwrap();
        assert_eq!(lockup_ttl(&env), PERSISTENT_TTL_EXTEND_TO);

        decay_ttl(&env);
        env.ledger().with_mut(|li| li.timestamp = 1_500);
        assert_eq!(release(&env, &admin, 1, 0), Ok(5_000));
        assert_eq!(lockup_ttl(&env), PERSISTENT_TTL_EXTEND_TO);
    }

    #[test]
    fn revoke_extends_lockup_ttl() {
        let (env, admin, _owner) = setup_ttl();
        decay_ttl(&env);
        revoke(&env, &admin, 1, 0).unwrap();
        assert_eq!(lockup_ttl(&env), PERSISTENT_TTL_EXTEND_TO);
    }

    // ── documented behaviour (#1545) ──────────────────────────────────────
    //
    // Each test pins a claim made in the rustdoc above, so the docs cannot drift
    // from the code.

    fn token_balance(env: &Env, token: &Address, who: &Address) -> i128 {
        soroban_sdk::token::Client::new(env, token).balance(who)
    }

    fn contract_address(env: &Env) -> Address {
        crate::test_utils::in_contract(env, || env.current_contract_address())
    }

    #[test]
    fn attach_lockup_does_not_check_the_milestone_index_against_the_grant() {
        // The grant has 3 milestones (indexes 0..=2).
        let (env, _admin, owner) = setup();
        assert_eq!(attach_lockup(&env, &owner, 1, 99, 100), Ok(()));
        assert!(get_lockup(&env, 1, 99).is_some());
    }

    #[test]
    fn attach_lockup_starts_with_the_owner_as_holder_and_the_grant_token() {
        let (env, _admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        let record = get_lockup(&env, 1, 0).unwrap();
        let grant_token =
            crate::test_utils::in_contract(&env, || Storage::get_grant(&env, 1).unwrap().token);
        assert_eq!(record.holder, owner);
        assert_eq!(record.token, grant_token);
        assert_eq!(record.amount, 0);
        assert_eq!(record.unlocks_at_ledger, 0);
        assert_eq!(record.locked_at, 0);
    }

    #[test]
    fn attach_lockup_rejects_a_zero_duration_and_an_overflowing_one() {
        let (env, _admin, owner) = setup();
        assert_eq!(
            attach_lockup(&env, &owner, 1, 0, 0),
            Err(ContractError::InvalidInput)
        );
        assert_eq!(
            attach_lockup(&env, &owner, 1, 0, u64::MAX),
            Err(ContractError::InvalidInput)
        );
        assert!(get_lockup(&env, 1, 0).is_none());
    }

    #[test]
    fn a_released_or_revoked_lockup_keeps_its_slot() {
        let (env, admin, owner) = setup();
        let token = funded_token(&env, &admin);

        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        lock_payout(&env, 1, 0, &admin, &token, 1_000).unwrap();
        set_ledger(&env, 1_200, 140);
        release(&env, &admin, 1, 0).unwrap();
        assert_eq!(
            attach_lockup(&env, &owner, 1, 0, 100),
            Err(ContractError::LockupAlreadyExists)
        );

        attach_lockup(&env, &owner, 1, 1, 100).unwrap();
        revoke(&env, &admin, 1, 1).unwrap();
        assert_eq!(
            attach_lockup(&env, &owner, 1, 1, 100),
            Err(ContractError::LockupAlreadyExists)
        );
    }

    #[test]
    fn lock_payout_is_still_accepted_at_exactly_unlocks_at() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap(); // unlocks_at = 1100
        set_ledger(&env, 1_100, 120);
        let token = funded_token(&env, &admin);
        assert_eq!(lock_payout(&env, 1, 0, &admin, &token, 1_000), Ok(()));
    }

    #[test]
    fn lock_payout_records_the_unlock_ledger_estimate_at_five_seconds_per_ledger() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap(); // now 1000, unlocks_at 1100
        let token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &token, 1_000).unwrap();
        // 100 s remaining / 5 = 20 ledgers after the current sequence (100).
        assert_eq!(get_lockup(&env, 1, 0).unwrap().unlocks_at_ledger, 120);
    }

    #[test]
    fn lock_payout_without_a_global_admin_is_unauthorized() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        let token = funded_token(&env, &admin);
        crate::test_utils::in_contract(&env, || {
            env.storage().persistent().remove(&DataKey::GlobalAdmin);
        });
        assert_eq!(
            lock_payout(&env, 1, 0, &admin, &token, 1_000),
            Err(ContractError::Unauthorized)
        );
    }

    #[test]
    fn lock_payout_moves_funds_from_the_admin_into_the_contract_and_records_the_admin_as_holder() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        let token = funded_token(&env, &admin); // admin starts with 100_000
        let contract = contract_address(&env);

        lock_payout(&env, 1, 0, &admin, &token, 5_000).unwrap();

        assert_eq!(token_balance(&env, &token, &admin), 95_000);
        assert_eq!(token_balance(&env, &token, &contract), 5_000);
        let record = get_lockup(&env, 1, 0).unwrap();
        assert_eq!(record.holder, admin);
        assert_eq!(record.token, token);
    }

    #[test]
    fn release_pays_the_recorded_holder_and_empties_the_contract() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        let token = funded_token(&env, &admin);
        let contract = contract_address(&env);
        lock_payout(&env, 1, 0, &admin, &token, 5_000).unwrap();
        set_ledger(&env, 1_100, 120);

        assert_eq!(release(&env, &admin, 1, 0), Ok(5_000));

        assert_eq!(token_balance(&env, &token, &admin), 100_000);
        assert_eq!(token_balance(&env, &token, &contract), 0);
        // The grant owner is not paid by a release.
        assert_eq!(token_balance(&env, &token, &owner), 0);
    }

    #[test]
    fn release_of_an_unfunded_lockup_transfers_nothing_and_ends_released() {
        let (env, admin, owner) = setup();
        // The unfunded lockup carries the grant's token, so it must be a real one.
        let grant_token = funded_token(&env, &admin);
        crate::test_utils::in_contract(&env, || {
            let mut grant = Storage::get_grant(&env, 1).unwrap();
            grant.token = grant_token.clone();
            Storage::set_grant(&env, 1, &grant);
        });
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        set_ledger(&env, 1_100, 120);

        // The attached holder is the grant owner until funds arrive.
        assert_eq!(release(&env, &owner, 1, 0), Ok(0));
        assert_eq!(token_balance(&env, &grant_token, &owner), 0);
        let record = get_lockup(&env, 1, 0).unwrap();
        assert_eq!(record.status, LockupStatus::Released);
        assert_eq!(record.released_at, Some(1_100));

        // Terminal: it can no longer be funded or released again.
        let token = funded_token(&env, &admin);
        assert_eq!(
            lock_payout(&env, 1, 0, &admin, &token, 1_000),
            Err(ContractError::InvalidState)
        );
        assert_eq!(
            release(&env, &owner, 1, 0),
            Err(ContractError::LockupAlreadyReleased)
        );
    }

    #[test]
    fn is_unlocked_ignores_whether_funds_were_locked() {
        let (env, _admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        assert!(!is_unlocked(&env, 1, 0));
        set_ledger(&env, 1_100, 120); // exactly unlocks_at
        assert!(is_unlocked(&env, 1, 0));
        assert_eq!(get_lockup(&env, 1, 0).unwrap().amount, 0);
    }

    #[test]
    fn revoke_is_allowed_before_and_after_the_unlock_time_until_released() {
        let (env, admin, owner) = setup();
        let token = funded_token(&env, &admin);

        // Before unlocks_at.
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        lock_payout(&env, 1, 0, &admin, &token, 1_000).unwrap();
        assert_eq!(revoke(&env, &admin, 1, 0), Ok(()));

        // After unlocks_at, while still unreleased.
        attach_lockup(&env, &owner, 1, 1, 100).unwrap();
        lock_payout(&env, 1, 1, &admin, &token, 2_000).unwrap();
        set_ledger(&env, 5_000, 300);
        assert!(is_unlocked(&env, 1, 1));
        assert_eq!(revoke(&env, &admin, 1, 1), Ok(()));
        assert_eq!(token_balance(&env, &token, &owner), 3_000);
    }

    #[test]
    fn revoke_of_an_unfunded_lockup_refunds_nothing() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        assert_eq!(revoke(&env, &admin, 1, 0), Ok(()));
        let record = get_lockup(&env, 1, 0).unwrap();
        assert_eq!(record.status, LockupStatus::Revoked);
        assert_eq!(record.amount, 0);
    }

    #[test]
    fn revoke_after_release_reports_already_revoked() {
        // The error name is misleading: the lockup was released, not revoked.
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        let token = funded_token(&env, &admin);
        lock_payout(&env, 1, 0, &admin, &token, 1_000).unwrap();
        set_ledger(&env, 1_200, 140);
        release(&env, &admin, 1, 0).unwrap();

        assert_eq!(
            revoke(&env, &admin, 1, 0),
            Err(ContractError::LockupAlreadyRevoked)
        );
        assert_eq!(
            get_lockup(&env, 1, 0).unwrap().status,
            LockupStatus::Released
        );
    }

    #[test]
    fn release_of_a_revoked_lockup_reports_already_released() {
        // The error name is misleading: the lockup was revoked, not released.
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        revoke(&env, &admin, 1, 0).unwrap();
        set_ledger(&env, 1_200, 140);
        assert_eq!(
            release(&env, &owner, 1, 0),
            Err(ContractError::LockupAlreadyReleased)
        );
    }

    #[test]
    fn revoke_without_a_global_admin_is_unauthorized() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        crate::test_utils::in_contract(&env, || {
            env.storage().persistent().remove(&DataKey::GlobalAdmin);
        });
        assert_eq!(
            revoke(&env, &admin, 1, 0),
            Err(ContractError::LockupRevocationUnauthorized)
        );
        assert_eq!(get_lockup(&env, 1, 0).unwrap().status, LockupStatus::Active);
    }

    #[test]
    fn revoke_fails_when_the_grant_no_longer_exists_and_leaves_the_lockup_active() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        crate::test_utils::in_contract(&env, || {
            env.storage()
                .persistent()
                .remove(&DataKey::Grant(crate::storage::GrantKey::Data(1)));
        });
        assert_eq!(
            revoke(&env, &admin, 1, 0),
            Err(ContractError::GrantNotFound)
        );
        assert_eq!(get_lockup(&env, 1, 0).unwrap().status, LockupStatus::Active);
    }

    #[test]
    fn read_functions_work_while_the_vesting_breaker_is_tripped() {
        let (env, admin, owner) = setup();
        attach_lockup(&env, &owner, 1, 0, 100).unwrap();
        trip_vesting(&env, &admin);
        assert!(get_lockup(&env, 1, 0).is_some());
        assert!(!is_unlocked(&env, 1, 0));
    }
}
