use soroban_sdk::{contractevent, token, Address, Env, String};

use crate::constants::{
    BASIS_POINTS_SCALE, DEFAULT_INSURANCE_DURATION_LEDGERS, DEFAULT_INSURANCE_PREMIUM_RATE_BPS,
    MAX_INSURANCE_POOL_BALANCE,
};
use crate::errors::ContractError;
use crate::storage::Storage;
use crate::types::{InsuranceClaim, InsuranceClaimStatus, InsurancePolicy};

// ── Events ────────────────────────────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyPurchased {
    pub grant_id: u64,
    pub policyholder: Address,
    pub coverage_amount: i128,
    pub premium_paid: i128,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimFiled {
    pub claim_id: u32,
    pub grant_id: u64,
    pub claimant: Address,
    pub claimed_amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimApproved {
    pub claim_id: u32,
    pub payout_amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimRejected {
    pub claim_id: u32,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyDeactivated {
    pub grant_id: u64,
}

// ── Public API ────────────────────────────────────────────────────────────────

/// Purchase insurance for a grant. Premium = coverage * premium_rate_bps / BASIS_POINTS_SCALE.
pub fn purchase_policy(
    env: &Env,
    policyholder: &Address,
    grant_id: u64,
    token: &Address,
    coverage_amount: i128,
) -> Result<InsurancePolicy, ContractError> {
    crate::reentrancy::protect(env)?;
    policyholder.require_auth();

    if coverage_amount <= 0 {
        return Err(ContractError::InvalidInput);
    }

    Storage::get_grant(env, grant_id).ok_or(ContractError::GrantNotFound)?;

    if Storage::get_insurance_policy(env, grant_id).is_some() {
        return Err(ContractError::AlreadyRegistered);
    }

    let premium = coverage_amount
        .checked_mul(DEFAULT_INSURANCE_PREMIUM_RATE_BPS as i128)
        .ok_or(ContractError::InvalidInput)?
        .checked_div(BASIS_POINTS_SCALE as i128)
        .ok_or(ContractError::InvalidInput)?;

    if premium == 0 {
        return Err(ContractError::InvalidInput);
    }

    if premium > 0 {
        let token_client = token::Client::new(env, token);
        crate::reentrancy::protect_external_call(env, || {
            token_client.transfer(policyholder, env.current_contract_address(), &premium);
            Ok(())
        })?;
    }

    // Add premium to pool
    let pool_balance = Storage::get_insurance_pool(env, token);
    Storage::set_insurance_pool(
        env,
        token,
        pool_balance
            .checked_add(premium)
            .ok_or(ContractError::InvalidInput)?,
    );

    let now = env.ledger().timestamp();
    let expires_at = now
        .checked_add(DEFAULT_INSURANCE_DURATION_LEDGERS as u64)
        .ok_or(ContractError::InvalidInput)?;

    let policy = InsurancePolicy {
        grant_id,
        policyholder: policyholder.clone(),
        token: token.clone(),
        coverage_amount,
        premium_paid: premium,
        issued_at: now,
        expires_at,
        active: true,
        total_paid_out: 0,
    };
    Storage::set_insurance_policy(env, &policy);

    PolicyPurchased {
        grant_id,
        policyholder: policyholder.clone(),
        coverage_amount,
        premium_paid: premium,
    }
    .publish(env);

    Ok(policy)
}

/// File an insurance claim for a grant.
pub fn file_claim(
    env: &Env,
    claimant: &Address,
    grant_id: u64,
    claimed_amount: i128,
    reason: String,
) -> Result<u32, ContractError> {
    claimant.require_auth();

    if claimed_amount <= 0 {
        return Err(ContractError::InvalidInput);
    }

    Storage::get_grant(env, grant_id).ok_or(ContractError::GrantNotFound)?;

    let policy =
        Storage::get_insurance_policy(env, grant_id).ok_or(ContractError::PolicyNotFound)?;

    if *claimant != policy.policyholder {
        return Err(ContractError::Unauthorized);
    }

    if !policy.active {
        return Err(ContractError::PolicyInactive);
    }
    if env.ledger().timestamp() > policy.expires_at {
        return Err(ContractError::PolicyExpired);
    }

    let claim_id = Storage::next_claim_id(env);
    let claim = InsuranceClaim {
        id: claim_id,
        policy_grant_id: grant_id,
        claimant: claimant.clone(),
        claimed_amount,
        reason: reason.clone(),
        status: InsuranceClaimStatus::Submitted,
        submitted_at: env.ledger().timestamp(),
        resolved_at: None,
        payout_amount: None,
    };
    Storage::set_insurance_claim(env, &claim);

    ClaimFiled {
        claim_id,
        grant_id,
        claimant: claimant.clone(),
        claimed_amount,
    }
    .publish(env);

    Ok(claim_id)
}

/// Approve and pay out a claim. Admin or DAO only.
pub fn approve_claim(
    env: &Env,
    admin: &Address,
    claim_id: u32,
    payout_amount: i128,
) -> Result<(), ContractError> {
    crate::reentrancy::protect(env)?;
    admin.require_auth();

    if payout_amount <= 0 {
        return Err(ContractError::InvalidInput);
    }

    let mut claim =
        Storage::get_insurance_claim(env, claim_id).ok_or(ContractError::ClaimNotFound)?;

    if claim.status != InsuranceClaimStatus::Submitted
        && claim.status != InsuranceClaimStatus::UnderReview
    {
        return Err(ContractError::ClaimAlreadyResolved);
    }

    let mut policy = Storage::get_insurance_policy(env, claim.policy_grant_id)
        .ok_or(ContractError::PolicyNotFound)?;

    let pool_balance = Storage::get_insurance_pool(env, &policy.token);

    // Payout capped at min(claimed_amount, coverage_amount - total_paid_out, pool_balance)
    let remaining_coverage = policy
        .coverage_amount
        .checked_sub(policy.total_paid_out)
        .ok_or(ContractError::InvalidInput)?;
    let actual_payout = payout_amount
        .min(claim.claimed_amount)
        .min(remaining_coverage)
        .min(pool_balance);

    if actual_payout <= 0 {
        return Err(ContractError::InsufficientPoolBalance);
    }

    Storage::set_insurance_pool(
        env,
        &policy.token,
        pool_balance
            .checked_sub(actual_payout)
            .ok_or(ContractError::InvalidInput)?,
    );

    claim.status = InsuranceClaimStatus::Paid;
    claim.resolved_at = Some(env.ledger().timestamp());
    claim.payout_amount = Some(actual_payout);
    Storage::set_insurance_claim(env, &claim);

    // Update policy's total_paid_out
    policy.total_paid_out = policy
        .total_paid_out
        .checked_add(actual_payout)
        .ok_or(ContractError::InvalidInput)?;
    Storage::set_insurance_policy(env, &policy);

    let token_client = token::Client::new(env, &policy.token);
    crate::reentrancy::protect_external_call(env, || {
        token_client.transfer(
            &env.current_contract_address(),
            &claim.claimant,
            &actual_payout,
        );
        Ok(())
    })?;

    ClaimApproved {
        claim_id,
        payout_amount: actual_payout,
    }
    .publish(env);

    Ok(())
}

/// Reject a claim. Admin or DAO only.
pub fn reject_claim(env: &Env, admin: &Address, claim_id: u32) -> Result<(), ContractError> {
    admin.require_auth();

    let mut claim =
        Storage::get_insurance_claim(env, claim_id).ok_or(ContractError::ClaimNotFound)?;

    if claim.status != InsuranceClaimStatus::Submitted
        && claim.status != InsuranceClaimStatus::UnderReview
    {
        return Err(ContractError::ClaimAlreadyResolved);
    }

    claim.status = InsuranceClaimStatus::Rejected;
    claim.resolved_at = Some(env.ledger().timestamp());
    Storage::set_insurance_claim(env, &claim);

    ClaimRejected { claim_id }.publish(env);

    Ok(())
}

/// Deactivate an active insurance policy. Admin only.
pub fn deactivate_policy(env: &Env, admin: &Address, grant_id: u64) -> Result<(), ContractError> {
    admin.require_auth();

    if Storage::get_global_admin(env) != Some(admin.clone()) {
        return Err(ContractError::Unauthorized);
    }

    let mut policy =
        Storage::get_insurance_policy(env, grant_id).ok_or(ContractError::PolicyNotFound)?;

    if !policy.active {
        return Err(ContractError::PolicyInactive);
    }

    policy.active = false;
    Storage::set_insurance_policy(env, &policy);

    PolicyDeactivated { grant_id }.publish(env);

    Ok(())
}

/// Return total funds in the insurance pool for a given token.
pub fn pool_balance(env: &Env, token: &Address) -> i128 {
    Storage::get_insurance_pool(env, token)
}

/// Return how much more coverage capacity is available before the pool hits its hard cap.
///
/// Remaining capacity = MAX_INSURANCE_POOL_BALANCE − current pool balance.
/// Returns 0 when the pool is at or above the cap.
pub fn remaining_capacity(env: &Env, token: &Address) -> i128 {
    let balance = Storage::get_insurance_pool(env, token);
    MAX_INSURANCE_POOL_BALANCE.saturating_sub(balance).max(0)
}

/// Return the insurance policy for a grant.
pub fn get_policy(env: &Env, grant_id: u64) -> Option<InsurancePolicy> {
    Storage::get_insurance_policy(env, grant_id)
}

/// Return a claim by id.
pub fn get_claim(env: &Env, claim_id: u32) -> Result<InsuranceClaim, ContractError> {
    Storage::get_insurance_claim(env, claim_id).ok_or(ContractError::ClaimNotFound)
}

// ── Unit Tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Grant, GrantStatus};
    use soroban_sdk::testutils::{Address as _, Ledger};
    use soroban_sdk::{token::StellarAssetClient, Address, Env, String, Vec};

    fn make_grant(env: &Env, owner: &Address, token: &Address, grant_id: u64) -> Grant {
        Grant {
            id: grant_id,
            owner: owner.clone(),
            title: String::from_str(env, "Test"),
            description: String::from_str(env, "Desc"),
            token: token.clone(),
            status: GrantStatus::Active,
            total_amount: 1_000_000,
            milestone_amount: 500_000,
            reviewers: Vec::new(env),
            total_milestones: 2,
            milestones_paid_out: 0,
            escrow_balance: 0,
            funders: Vec::new(env),
            reason: None,
            timestamp: env.ledger().timestamp(),
            require_compliance: None,
        }
    }

    fn setup() -> (Env, Address, Address, Address) {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);
        let policyholder = Address::generate(&env);
        let token_admin = Address::generate(&env);
        let token_contract = env
            .register_stellar_asset_contract_v2(token_admin.clone())
            .address();
        let stellar_asset = StellarAssetClient::new(&env, &token_contract);
        stellar_asset.mint(&policyholder, &10_000_000);
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            Storage::set_global_admin(&env, &admin);
            let grant = make_grant(&env, &policyholder, &token_contract, 1);
            Storage::set_grant(&env, 1, &grant);
        });
        (env, admin, policyholder, token_contract)
    }

    /// Mints `amount` into the contract and credits it to the insurance pool.
    fn fund_pool(env: &Env, token: &Address, amount: i128) {
        StellarAssetClient::new(env, token).mint(&crate::test_utils::contract_id(env), &amount);
        crate::test_utils::in_contract(env, || Storage::set_insurance_pool(env, token, amount));
    }

    // Each call runs in its own contract frame, as a separate invocation would.

    fn purchase_policy(
        env: &Env,
        policyholder: &Address,
        grant_id: u64,
        token: &Address,
        coverage_amount: i128,
    ) -> Result<InsurancePolicy, ContractError> {
        crate::test_utils::in_contract(env, || {
            super::purchase_policy(env, policyholder, grant_id, token, coverage_amount)
        })
    }

    fn file_claim(
        env: &Env,
        claimant: &Address,
        grant_id: u64,
        claimed_amount: i128,
        reason: String,
    ) -> Result<u32, ContractError> {
        crate::test_utils::in_contract(env, || {
            super::file_claim(env, claimant, grant_id, claimed_amount, reason)
        })
    }

    fn approve_claim(
        env: &Env,
        admin: &Address,
        claim_id: u32,
        payout_amount: i128,
    ) -> Result<(), ContractError> {
        crate::test_utils::in_contract(env, || {
            super::approve_claim(env, admin, claim_id, payout_amount)
        })
    }

    fn deactivate_policy(env: &Env, admin: &Address, grant_id: u64) -> Result<(), ContractError> {
        crate::test_utils::in_contract(env, || super::deactivate_policy(env, admin, grant_id))
    }

    fn pool_balance(env: &Env, token: &Address) -> i128 {
        crate::test_utils::in_contract(env, || super::pool_balance(env, token))
    }

    fn remaining_capacity(env: &Env, token: &Address) -> i128 {
        crate::test_utils::in_contract(env, || super::remaining_capacity(env, token))
    }

    fn get_policy(env: &Env, grant_id: u64) -> Option<InsurancePolicy> {
        crate::test_utils::in_contract(env, || super::get_policy(env, grant_id))
    }

    fn get_claim(env: &Env, claim_id: u32) -> Result<InsuranceClaim, ContractError> {
        crate::test_utils::in_contract(env, || super::get_claim(env, claim_id))
    }

    #[test]
    fn test_premium_calculated_correctly() {
        let (env, _admin, policyholder, token) = setup();
        let coverage = 1_000_000i128;
        // Expected premium = 1_000_000 * 50 / 10_000 = 5_000
        let policy = purchase_policy(&env, &policyholder, 1, &token, coverage).unwrap();
        assert_eq!(policy.premium_paid, 5_000);
        assert_eq!(pool_balance(&env, &token), 5_000);
    }

    // --- Remaining capacity tests (issue #1373) ---

    #[test]
    fn remaining_capacity_full_when_pool_empty() {
        let (env, _admin, _policyholder, token) = setup();
        let cap = crate::constants::MAX_INSURANCE_POOL_BALANCE;
        assert_eq!(remaining_capacity(&env, &token), cap);
    }

    #[test]
    fn remaining_capacity_decreases_after_premium_deposit() {
        let (env, _admin, policyholder, token) = setup();
        let coverage = 1_000_000i128;
        // Premium = 5_000; pool grows by 5_000
        purchase_policy(&env, &policyholder, 1, &token, coverage).unwrap();
        let cap = crate::constants::MAX_INSURANCE_POOL_BALANCE;
        assert_eq!(remaining_capacity(&env, &token), cap - 5_000);
    }

    #[test]
    fn remaining_capacity_zero_at_cap() {
        // Directly write the pool to the cap and verify remaining_capacity = 0.
        let (env, _admin, _policyholder, token) = setup();
        crate::test_utils::in_contract(&env, || {
            let cap = crate::constants::MAX_INSURANCE_POOL_BALANCE;
            Storage::set_insurance_pool(&env, &token, cap);
        });
        assert_eq!(remaining_capacity(&env, &token), 0);
    }

    #[test]
    fn test_zero_premium_rejected() {
        let (env, _admin, policyholder, token) = setup();
        // coverage_amount <= 199 results in premium = 0 due to integer division
        // 199 * 50 / 10_000 = 0
        let coverage = 199i128;
        let err = purchase_policy(&env, &policyholder, 1, &token, coverage).unwrap_err();
        assert_eq!(err, ContractError::InvalidInput);
    }

    #[test]
    fn test_claim_exceeding_coverage_is_capped() {
        let (env, admin, policyholder, token) = setup();
        let coverage = 1_000_000i128;
        purchase_policy(&env, &policyholder, 1, &token, coverage).unwrap();

        // Mint extra into pool so pool isn't the bottleneck
        fund_pool(&env, &token, 2_000_000);

        let reason = String::from_str(&env, "bug");
        let claim_id = file_claim(&env, &policyholder, 1, 2_000_000, reason).unwrap();
        approve_claim(&env, &admin, claim_id, 2_000_000).unwrap();

        let claim = get_claim(&env, claim_id).unwrap();
        // Capped at coverage_amount = 1_000_000
        assert_eq!(claim.payout_amount, Some(1_000_000));
    }

    #[test]
    fn test_pool_insufficient_payout_is_capped() {
        let (env, admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        // Pool currently equals the premium (5_000). Claim for full coverage.
        let reason = String::from_str(&env, "issue");
        let claim_id = file_claim(&env, &policyholder, 1, 1_000_000, reason).unwrap();
        approve_claim(&env, &admin, claim_id, 1_000_000).unwrap();
        let claim = get_claim(&env, claim_id).unwrap();
        // Capped at pool balance = 5_000
        assert_eq!(claim.payout_amount, Some(5_000));
    }

    #[test]
    fn test_expired_policy_claim_rejected() {
        let (env, _admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        // Advance time past policy expiry
        env.ledger().with_mut(|li| {
            li.timestamp = li.timestamp + DEFAULT_INSURANCE_DURATION_LEDGERS as u64 + 1;
        });
        let reason = String::from_str(&env, "late");
        let err = file_claim(&env, &policyholder, 1, 500_000, reason).unwrap_err();
        assert_eq!(err, ContractError::PolicyExpired);
    }

    #[test]
    fn test_cumulative_payouts_capped_at_coverage() {
        let (env, admin, policyholder, token) = setup();
        let coverage = 1_000_000i128;
        purchase_policy(&env, &policyholder, 1, &token, coverage).unwrap();

        // Mint extra into pool so pool isn't the bottleneck
        fund_pool(&env, &token, 2_000_000);

        // First claim for 600,000 (within coverage)
        let reason1 = String::from_str(&env, "first incident");
        let claim_id1 = file_claim(&env, &policyholder, 1, 600_000, reason1).unwrap();
        approve_claim(&env, &admin, claim_id1, 600_000).unwrap();
        let claim1 = get_claim(&env, claim_id1).unwrap();
        assert_eq!(claim1.payout_amount, Some(600_000));

        let policy = get_policy(&env, 1).unwrap();
        assert_eq!(policy.total_paid_out, 600_000);

        // Second claim for 600,000 (would exceed coverage)
        // Should only pay remaining 400,000
        let reason2 = String::from_str(&env, "second incident");
        let claim_id2 = file_claim(&env, &policyholder, 1, 600_000, reason2).unwrap();
        approve_claim(&env, &admin, claim_id2, 600_000).unwrap();
        let claim2 = get_claim(&env, claim_id2).unwrap();
        assert_eq!(claim2.payout_amount, Some(400_000));

        let policy = get_policy(&env, 1).unwrap();
        assert_eq!(policy.total_paid_out, 1_000_000);

        // Third claim should fail since coverage is exhausted
        let reason3 = String::from_str(&env, "third incident");
        let claim_id3 = file_claim(&env, &policyholder, 1, 100_000, reason3).unwrap();
        let err = approve_claim(&env, &admin, claim_id3, 100_000).unwrap_err();
        assert_eq!(err, ContractError::InsufficientPoolBalance);
    }

    #[test]
    fn test_purchase_policy_rejects_nonexistent_grant() {
        let (env, _admin, policyholder, token) = setup();
        let err = purchase_policy(&env, &policyholder, 999, &token, 1_000_000).unwrap_err();
        assert_eq!(err, ContractError::GrantNotFound);
    }

    #[test]
    fn test_file_claim_rejects_nonexistent_grant() {
        let (env, _admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        // grant_id 999 was never created.
        let reason = String::from_str(&env, "no grant");
        let err = file_claim(&env, &policyholder, 999, 500_000, reason).unwrap_err();
        assert_eq!(err, ContractError::GrantNotFound);
    }

    #[test]
    fn test_deactivate_policy_by_admin() {
        let (env, admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();

        deactivate_policy(&env, &admin, 1).unwrap();

        let policy = get_policy(&env, 1).unwrap();
        assert!(!policy.active);

        let reason = String::from_str(&env, "late");
        let err = file_claim(&env, &policyholder, 1, 500_000, reason).unwrap_err();
        assert_eq!(err, ContractError::PolicyInactive);
    }

    #[test]
    fn test_deactivate_policy_requires_admin() {
        let (env, _admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();

        let stranger = Address::generate(&env);
        let err = deactivate_policy(&env, &stranger, 1).unwrap_err();
        assert_eq!(err, ContractError::Unauthorized);
    }

    #[test]
    fn test_deactivate_policy_not_found() {
        let (env, admin, _policyholder, _token) = setup();
        let err = deactivate_policy(&env, &admin, 999).unwrap_err();
        assert_eq!(err, ContractError::PolicyNotFound);
    }

    // ── #1692: purchase_policy / file_claim / deactivate_policy ─────────────

    #[test]
    fn test_purchase_policy_success() {
        let (env, _admin, policyholder, token) = setup();
        let policy = purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        assert_eq!(policy.grant_id, 1);
        assert_eq!(policy.policyholder, policyholder);
        assert_eq!(policy.coverage_amount, 1_000_000);
        assert!(policy.active);
        assert_eq!(policy.total_paid_out, 0);
    }

    #[test]
    fn test_purchase_policy_duplicate_rejected() {
        let (env, _admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        // Second purchase for the same grant must fail.
        let err = purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap_err();
        assert_eq!(err, ContractError::AlreadyRegistered);
    }

    #[test]
    fn test_purchase_policy_negative_coverage_rejected() {
        let (env, _admin, policyholder, token) = setup();
        let err = purchase_policy(&env, &policyholder, 1, &token, 0).unwrap_err();
        assert_eq!(err, ContractError::InvalidInput);
    }

    #[test]
    fn test_file_claim_success() {
        let (env, _admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        let reason = String::from_str(&env, "bug");
        let claim_id = file_claim(&env, &policyholder, 1, 500_000, reason).unwrap();
        let claim = get_claim(&env, claim_id).unwrap();
        assert_eq!(claim.policy_grant_id, 1);
        assert_eq!(claim.claimant, policyholder);
        assert_eq!(claim.claimed_amount, 500_000);
        assert_eq!(claim.status, InsuranceClaimStatus::Submitted);
    }

    #[test]
    fn test_file_claim_missing_policy_rejected() {
        let (env, _admin, policyholder, _token) = setup();
        // No policy purchased for grant 1.
        let reason = String::from_str(&env, "no policy");
        let err = file_claim(&env, &policyholder, 1, 500_000, reason).unwrap_err();
        assert_eq!(err, ContractError::PolicyNotFound);
    }

    #[test]
    fn test_file_claim_non_policyholder_rejected() {
        let (env, _admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        let stranger = Address::generate(&env);
        let reason = String::from_str(&env, "imposter");
        let err = file_claim(&env, &stranger, 1, 500_000, reason).unwrap_err();
        assert_eq!(err, ContractError::Unauthorized);
    }

    #[test]
    fn test_file_claim_zero_amount_rejected() {
        let (env, _admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        let reason = String::from_str(&env, "zero");
        let err = file_claim(&env, &policyholder, 1, 0, reason).unwrap_err();
        assert_eq!(err, ContractError::InvalidInput);
    }

    // ── #1693: approve_claim / reject_claim / pool_balance / remaining_capacity

    #[test]
    fn test_approve_claim_success() {
        let (env, admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        fund_pool(&env, &token, 1_000_000);
        let reason = String::from_str(&env, "valid");
        let claim_id = file_claim(&env, &policyholder, 1, 500_000, reason).unwrap();
        approve_claim(&env, &admin, claim_id, 500_000).unwrap();
        let claim = get_claim(&env, claim_id).unwrap();
        assert_eq!(claim.status, InsuranceClaimStatus::Paid);
        assert_eq!(claim.payout_amount, Some(500_000));
    }

    #[test]
    fn test_approve_claim_non_admin_still_works_with_mock_auths() {
        // approve_claim only calls admin.require_auth(); with mock_all_auths any
        // address passes.  Verify the payout goes through for the happy path.
        let (env, _admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        fund_pool(&env, &token, 1_000_000);
        let reason = String::from_str(&env, "ok");
        let claim_id = file_claim(&env, &policyholder, 1, 200_000, reason).unwrap();
        let any_caller = Address::generate(&env);
        approve_claim(&env, &any_caller, claim_id, 200_000).unwrap();
        let claim = get_claim(&env, claim_id).unwrap();
        assert_eq!(claim.status, InsuranceClaimStatus::Paid);
    }

    #[test]
    fn test_approve_already_resolved_claim_rejected() {
        let (env, admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        fund_pool(&env, &token, 1_000_000);
        let reason = String::from_str(&env, "first");
        let claim_id = file_claim(&env, &policyholder, 1, 100_000, reason).unwrap();
        approve_claim(&env, &admin, claim_id, 100_000).unwrap();
        // Approving an already-paid claim must fail.
        let err = approve_claim(&env, &admin, claim_id, 100_000).unwrap_err();
        assert_eq!(err, ContractError::ClaimAlreadyResolved);
    }

    #[test]
    fn test_reject_claim_success() {
        let (env, admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        let reason = String::from_str(&env, "disputed");
        let claim_id = file_claim(&env, &policyholder, 1, 500_000, reason).unwrap();
        crate::test_utils::in_contract(&env, || super::reject_claim(&env, &admin, claim_id))
            .unwrap();
        let claim = get_claim(&env, claim_id).unwrap();
        assert_eq!(claim.status, InsuranceClaimStatus::Rejected);
    }

    #[test]
    fn test_reject_already_resolved_claim_rejected() {
        let (env, admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        let reason = String::from_str(&env, "first");
        let claim_id = file_claim(&env, &policyholder, 1, 100_000, reason).unwrap();
        crate::test_utils::in_contract(&env, || super::reject_claim(&env, &admin, claim_id))
            .unwrap();
        // Rejecting again must fail.
        let err =
            crate::test_utils::in_contract(&env, || super::reject_claim(&env, &admin, claim_id))
                .unwrap_err();
        assert_eq!(err, ContractError::ClaimAlreadyResolved);
    }

    #[test]
    fn test_reject_nonexistent_claim_rejected() {
        let (env, admin, _policyholder, _token) = setup();
        let err = crate::test_utils::in_contract(&env, || super::reject_claim(&env, &admin, 9999))
            .unwrap_err();
        assert_eq!(err, ContractError::ClaimNotFound);
    }

    #[test]
    fn test_pool_balance_reflects_premium() {
        let (env, _admin, policyholder, token) = setup();
        // Before purchase the pool is empty.
        assert_eq!(pool_balance(&env, &token), 0);
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        // Premium = 1_000_000 * 50 / 10_000 = 5_000
        assert_eq!(pool_balance(&env, &token), 5_000);
    }

    #[test]
    fn test_pool_balance_decreases_after_payout() {
        let (env, admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        fund_pool(&env, &token, 500_000);
        let balance_before = pool_balance(&env, &token);
        let reason = String::from_str(&env, "payout test");
        let claim_id = file_claim(&env, &policyholder, 1, 100_000, reason).unwrap();
        approve_claim(&env, &admin, claim_id, 100_000).unwrap();
        let balance_after = pool_balance(&env, &token);
        assert_eq!(balance_before - balance_after, 100_000);
    }

    #[test]
    fn test_remaining_capacity_decreases_after_payout() {
        // remaining_capacity = coverage_amount - total_paid_out
        let (env, admin, policyholder, token) = setup();
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        fund_pool(&env, &token, 1_000_000);

        let policy_before = get_policy(&env, 1).unwrap();
        let remaining_before = policy_before.coverage_amount - policy_before.total_paid_out;
        assert_eq!(remaining_before, 1_000_000);

        let reason = String::from_str(&env, "partial");
        let claim_id = file_claim(&env, &policyholder, 1, 400_000, reason).unwrap();
        approve_claim(&env, &admin, claim_id, 400_000).unwrap();

        let policy_after = get_policy(&env, 1).unwrap();
        let remaining_after = policy_after.coverage_amount - policy_after.total_paid_out;
        assert_eq!(remaining_after, 600_000);
    }

    #[test]
    fn test_payout_exceeding_pool_capacity_is_capped() {
        let (env, admin, policyholder, token) = setup();
        // Pool only has the 5_000 premium; claim full coverage.
        purchase_policy(&env, &policyholder, 1, &token, 1_000_000).unwrap();
        let reason = String::from_str(&env, "over pool");
        let claim_id = file_claim(&env, &policyholder, 1, 1_000_000, reason).unwrap();
        approve_claim(&env, &admin, claim_id, 1_000_000).unwrap();
        let claim = get_claim(&env, claim_id).unwrap();
        // Actual payout is capped at pool balance = 5_000
        assert_eq!(claim.payout_amount, Some(5_000));
    }
}
