use crate::errors::ContractError;
use crate::storage::keys::{DataKey, MatchingKey};
use crate::types::{MatchingAllocation, MatchingContribution, MatchingRound};
use soroban_sdk::{token, Address, Env, Vec};

const PERSISTENT_TTL_THRESHOLD: u32 = 100_000;
const PERSISTENT_TTL_EXTEND_TO: u32 = 1_000_000;

/// Integer square root using Newton's method.
/// Accurate for all i128 values.
pub fn isqrt(n: i128) -> i128 {
    if n < 0 {
        return 0;
    }
    if n == 0 {
        return 0;
    }

    let mut x = n;
    let mut y = (x + 1) / 2;

    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }

    x
}

/// Create a new QF matching round. Admin deposits matching pool upfront.
pub fn create_round(
    env: &Env,
    admin: &Address,
    token: &Address,
    matching_pool: i128,
    duration_ledgers: u32,
    eligible_grant_ids: Vec<u64>,
) -> Result<u32, ContractError> {
    crate::reentrancy::protect(env)?;
    if matching_pool <= 0 {
        return Err(ContractError::InvalidInput);
    }

    if eligible_grant_ids.len() == 0 {
        return Err(ContractError::InvalidInput);
    }

    // Get and increment round counter
    let counter_key = DataKey::Matching(MatchingKey::Counter);
    let mut counter: u32 = env.storage().persistent().get(&counter_key).unwrap_or(0);
    counter = counter.saturating_add(1);
    env.storage().persistent().set(&counter_key, &counter);

    let round_id = counter;
    let start_ledger = env.ledger().sequence();
    let end_ledger = start_ledger.saturating_add(duration_ledgers);

    let round = MatchingRound {
        id: round_id,
        token: token.clone(),
        matching_pool,
        start_ledger,
        end_ledger,
        eligible_grant_ids: eligible_grant_ids.clone(),
        allocations: Vec::new(env),
        finalized: false,
        distributed: false,
        created_by: admin.clone(),
    };

    // Store round
    let round_key = DataKey::Matching(MatchingKey::Round(round_id));
    env.storage().persistent().set(&round_key, &round);
    env.storage().persistent().extend_ttl(
        &round_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );

    // Create pool entry
    let pool_key = DataKey::Matching(MatchingKey::Pool(round_id));
    env.storage().persistent().set(&pool_key, &matching_pool);
    env.storage().persistent().extend_ttl(
        &pool_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );

    // Transfer matching pool from admin to contract
    crate::reentrancy::protect_external_call(env, || {
        token::Client::new(env, token).transfer(
            admin,
            &env.current_contract_address(),
            &matching_pool,
        );
        Ok(())
    })?;

    Ok(round_id)
}

/// Contribute to a grant within an active matching round.
pub fn contribute(
    env: &Env,
    contributor: &Address,
    round_id: u32,
    grant_id: u64,
    amount: i128,
) -> Result<(), ContractError> {
    crate::reentrancy::protect(env)?;
    if amount <= 0 {
        return Err(ContractError::InvalidInput);
    }

    let round_key = DataKey::Matching(MatchingKey::Round(round_id));
    let mut round: MatchingRound = env
        .storage()
        .persistent()
        .get(&round_key)
        .ok_or(ContractError::InvalidInput)?;

    let current_ledger = env.ledger().sequence();
    if current_ledger < round.start_ledger || current_ledger > round.end_ledger {
        return Err(ContractError::InvalidState);
    }

    if round.finalized {
        return Err(ContractError::InvalidState);
    }

    // Check if grant is eligible
    let mut is_eligible = false;
    for i in 0..round.eligible_grant_ids.len() {
        if let Some(gid) = round.eligible_grant_ids.get(i) {
            if gid == grant_id {
                is_eligible = true;
                break;
            }
        }
    }

    if !is_eligible {
        return Err(ContractError::InvalidInput);
    }

    // Get or create contribution
    let contrib_key = DataKey::Matching(MatchingKey::Contribution(
        round_id,
        contributor.clone(),
        grant_id,
    ));
    let mut contribution: MatchingContribution = env
        .storage()
        .persistent()
        .get(&contrib_key)
        .unwrap_or_else(|| MatchingContribution {
            contributor: contributor.clone(),
            grant_id,
            amount: 0,
            contributed_at: 0,
        });

    contribution.amount = contribution.amount.saturating_add(amount);
    contribution.contributed_at = env.ledger().timestamp();

    env.storage().persistent().set(&contrib_key, &contribution);
    env.storage().persistent().extend_ttl(
        &contrib_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );

    // Track contributor for this grant
    let grant_contributors_key =
        DataKey::Matching(MatchingKey::GrantContributors(round_id, grant_id));
    let mut contributors: Vec<Address> = env
        .storage()
        .persistent()
        .get(&grant_contributors_key)
        .unwrap_or_else(|| Vec::new(env));

    let mut is_new_contributor = true;
    for i in 0..contributors.len() {
        if let Some(addr) = contributors.get(i) {
            if addr == *contributor {
                is_new_contributor = false;
                break;
            }
        }
    }

    if is_new_contributor {
        contributors.push_back(contributor.clone());
        env.storage()
            .persistent()
            .set(&grant_contributors_key, &contributors);
        env.storage().persistent().extend_ttl(
            &grant_contributors_key,
            PERSISTENT_TTL_THRESHOLD,
            PERSISTENT_TTL_EXTEND_TO,
        );
    }

    // Transfer from contributor to contract escrow
    crate::reentrancy::protect_external_call(env, || {
        token::Client::new(env, &round.token).transfer(
            contributor,
            &env.current_contract_address(),
            &amount,
        );
        Ok(())
    })?;

    Ok(())
}

/// Compute QF allocations after round ends.
/// Uses: match_i = (sum_j sqrt(c_ij))^2 / sum_k (sum_j sqrt(c_kj))^2 * pool
pub fn compute_allocations(
    env: &Env,
    round_id: u32,
) -> Result<Vec<MatchingAllocation>, ContractError> {
    let round_key = DataKey::Matching(MatchingKey::Round(round_id));
    let mut round: MatchingRound = env
        .storage()
        .persistent()
        .get(&round_key)
        .ok_or(ContractError::InvalidInput)?;

    if round.finalized {
        return Err(ContractError::InvalidState);
    }

    let current_ledger = env.ledger().sequence();
    if current_ledger <= round.end_ledger {
        return Err(ContractError::InvalidState);
    }

    let mut allocations: Vec<MatchingAllocation> = Vec::new(env);
    let mut total_qf_score: i128 = 0;

    // Compute QF scores for each eligible grant
    for i in 0..round.eligible_grant_ids.len() {
        if let Some(grant_id) = round.eligible_grant_ids.get(i) {
            let (qf_score, direct_amount, unique_count) =
                compute_grant_qf_score(env, round_id, grant_id);

            total_qf_score = total_qf_score.saturating_add(qf_score);

            allocations.push_back(MatchingAllocation {
                grant_id,
                direct_contributions: direct_amount,
                match_amount: 0, // Will be computed below
                unique_contributors: unique_count,
                qf_score,
            });
        }
    }

    // Distribute matching pool proportionally
    let mut final_allocations = Vec::new(env);
    if total_qf_score > 0 {
        for j in 0..allocations.len() {
            if let Some(allocation) = allocations.get(j) {
                let match_amount = (allocation.qf_score * round.matching_pool)
                    .checked_div(total_qf_score)
                    .unwrap_or(0);
                final_allocations.push_back(MatchingAllocation {
                    grant_id: allocation.grant_id,
                    direct_contributions: allocation.direct_contributions,
                    match_amount,
                    unique_contributors: allocation.unique_contributors,
                    qf_score: allocation.qf_score,
                });
            }
        }
    } else {
        final_allocations = allocations.clone();
    }

    round.allocations = final_allocations.clone();
    round.finalized = true;

    env.storage().persistent().set(&round_key, &round);
    env.storage().persistent().extend_ttl(
        &round_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );

    Ok(allocations)
}

/// Distribute match amounts to each eligible grant's escrow.
pub fn distribute(env: &Env, round_id: u32) -> Result<(), ContractError> {
    crate::reentrancy::protect(env)?;
    let round_key = DataKey::Matching(MatchingKey::Round(round_id));
    let mut round: MatchingRound = env
        .storage()
        .persistent()
        .get(&round_key)
        .ok_or(ContractError::InvalidInput)?;

    if !round.finalized {
        return Err(ContractError::InvalidState);
    }

    if round.distributed {
        return Err(ContractError::InvalidState);
    }

    // Distribute match amounts to each grant's escrow. A credit failure aborts
    // the whole call so the round is never marked distributed with some
    // allocations left unfunded and unrecoverable.
    for i in 0..round.allocations.len() {
        if let Some(allocation) = round.allocations.get(i) {
            if allocation.match_amount > 0 {
                // Pool tokens are already held by this contract. Credit escrow
                // without treating the contract address as a contributor.
                crate::escrow::credit_matching_pool(
                    env,
                    allocation.grant_id,
                    &round.token,
                    allocation.match_amount,
                )?;
            }
        }
    }

    round.distributed = true;

    env.storage().persistent().set(&round_key, &round);
    env.storage().persistent().extend_ttl(
        &round_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );

    Ok(())
}

/// Get a specific round.
pub fn get_round(env: &Env, round_id: u32) -> Result<MatchingRound, ContractError> {
    let round_key = DataKey::Matching(MatchingKey::Round(round_id));
    env.storage()
        .persistent()
        .get(&round_key)
        .ok_or(ContractError::InvalidInput)
}

/// Get a contributor's contribution to a specific grant in a round.
pub fn get_contribution(
    env: &Env,
    round_id: u32,
    contributor: &Address,
    grant_id: u64,
) -> Option<MatchingContribution> {
    let contrib_key = DataKey::Matching(MatchingKey::Contribution(
        round_id,
        contributor.clone(),
        grant_id,
    ));
    env.storage().persistent().get(&contrib_key)
}

/// Return all allocations for a round (post-computation).
pub fn get_allocations(env: &Env, round_id: u32) -> Vec<MatchingAllocation> {
    if let Ok(round) = get_round(env, round_id) {
        round.allocations
    } else {
        Vec::new(env)
    }
}

// ── Helper Functions ─────────────────────────────────────────────────────────

/// Compute QF score for a grant by summing square roots of all contributions.
/// Returns (qf_score, total_direct_contributions, unique_contributor_count)
fn compute_grant_qf_score(env: &Env, round_id: u32, grant_id: u64) -> (i128, i128, u32) {
    let grant_contributors_key =
        DataKey::Matching(MatchingKey::GrantContributors(round_id, grant_id));
    let contributors: Vec<Address> = env
        .storage()
        .persistent()
        .get(&grant_contributors_key)
        .unwrap_or_else(|| Vec::new(env));

    let unique_contributors = contributors.len() as u32;
    let mut total_direct: i128 = 0;
    let mut sqrt_sum: i128 = 0;

    // Sum sqrt of each contribution
    for i in 0..contributors.len() {
        if let Some(contributor) = contributors.get(i) {
            let contrib_key = DataKey::Matching(MatchingKey::Contribution(
                round_id,
                contributor.clone(),
                grant_id,
            ));
            if let Some(contribution) = get_contribution(env, round_id, &contributor, grant_id) {
                total_direct = total_direct.saturating_add(contribution.amount);
                let sqrt_amount = isqrt(contribution.amount);
                sqrt_sum = sqrt_sum.saturating_add(sqrt_amount);
            }
        }
    }

    // QF score is the square of the sum of square roots
    let qf_score = sqrt_sum.checked_mul(sqrt_sum).unwrap_or(0);

    (qf_score, total_direct, unique_contributors)
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    extern crate std;

    use super::*;
    use soroban_sdk::testutils::Address as _;

    fn setup_funded_round() -> (Env, Address, Address, Address) {
        use crate::storage::Storage;
        use crate::types::{Grant, GrantStatus};
        use soroban_sdk::String;

        let env = Env::default();
        env.mock_all_auths();
        let contract_id = crate::test_utils::register_contract(&env);
        let (token, funder) = env.as_contract(&contract_id, || {
            let owner = Address::generate(&env);
            let funder = Address::generate(&env);
            let token = env
                .register_stellar_asset_contract_v2(owner.clone())
                .address();
            let asset = token::StellarAssetClient::new(&env, &token);
            asset.mint(&funder, &100);
            asset.mint(&contract_id, &500);
            assert_eq!(Storage::increment_grant_counter(&env), 1);
            Storage::set_grant(
                &env,
                1,
                &Grant {
                    id: 1,
                    owner: owner.clone(),
                    title: String::from_str(&env, "Matched grant"),
                    description: String::from_str(&env, ""),
                    token: token.clone(),
                    status: GrantStatus::Active,
                    total_amount: 600,
                    milestone_amount: 600,
                    reviewers: Vec::new(&env),
                    total_milestones: 1,
                    milestones_paid_out: 0,
                    escrow_balance: 0,
                    funders: Vec::new(&env),
                    reason: None,
                    timestamp: 0,
                    require_compliance: None,
                },
            );
            crate::escrow::open(&env, 1, &owner, &token).unwrap();
            crate::escrow::deposit(&env, 1, &funder, 100).unwrap();
            env.storage().persistent().set(
                &DataKey::Matching(MatchingKey::Round(1)),
                &MatchingRound {
                    id: 1,
                    token: token.clone(),
                    matching_pool: 500,
                    start_ledger: 0,
                    end_ledger: 1,
                    eligible_grant_ids: Vec::from_array(&env, [1]),
                    allocations: Vec::from_array(
                        &env,
                        [MatchingAllocation {
                            grant_id: 1,
                            direct_contributions: 100,
                            match_amount: 500,
                            unique_contributors: 1,
                            qf_score: 100,
                        }],
                    ),
                    finalized: true,
                    distributed: false,
                    created_by: owner,
                },
            );
            (token, funder)
        });
        (env, contract_id, token, funder)
    }

    #[test]
    fn test_matching_credit_preserves_real_funders_and_token_balance() {
        use crate::storage::Storage;

        let (env, contract_id, token, funder) = setup_funded_round();
        env.as_contract(&contract_id, || {
            let grant_before = Storage::get_grant(&env, 1).unwrap();
            let ledger_before = Storage::get_funder_ledger(&env, 1, &funder).unwrap();
            let token_balance = token::Client::new(&env, &token).balance(&contract_id);
            distribute(&env, 1).unwrap();

            let account = crate::escrow::get_account(&env, 1).unwrap();
            assert_eq!(account.balance, 600);
            assert_eq!(account.total_deposited, 600);
            let grant = Storage::get_grant(&env, 1).unwrap();
            assert_eq!(grant.escrow_balance, 600);
            assert_eq!(grant.funders, grant_before.funders);
            assert_eq!(
                Storage::get_funder_ledger(&env, 1, &funder),
                Some(ledger_before)
            );
            assert!(Storage::get_funder_ledger(&env, 1, &contract_id).is_none());
            assert_eq!(
                Storage::get_escrow_funders_list(&env, 1),
                Vec::from_array(&env, [funder])
            );
            assert!(Storage::get_funder_grant_index(&env, &contract_id).is_empty());
            assert_eq!(
                crate::funder_report::get_report(&env, &contract_id)
                    .unwrap()
                    .total_grants_funded,
                0
            );
            assert_eq!(
                token::Client::new(&env, &token).balance(&contract_id),
                token_balance
            );
            assert!(get_round(&env, 1).unwrap().distributed);
            assert_eq!(distribute(&env, 1), Err(ContractError::InvalidState));
            assert_eq!(crate::escrow::get_account(&env, 1).unwrap().balance, 600);
        });
    }

    #[test]
    fn test_matching_credit_rejects_invalid_amount_token_and_overflow() {
        use crate::storage::Storage;

        let (env, contract_id, token, _) = setup_funded_round();
        env.as_contract(&contract_id, || {
            let before = crate::escrow::get_account(&env, 1).unwrap();
            let wrong_token = Address::generate(&env);
            for amount in [0, -1] {
                assert_eq!(
                    crate::escrow::credit_matching_pool(&env, 1, &token, amount),
                    Err(ContractError::ZeroAmount)
                );
            }
            assert_eq!(
                crate::escrow::credit_matching_pool(&env, 1, &wrong_token, 500),
                Err(ContractError::InvalidInput)
            );
            assert_eq!(
                crate::escrow::credit_matching_pool(&env, 999, &token, 500),
                Err(ContractError::EscrowNotFound)
            );
            assert_eq!(crate::escrow::get_account(&env, 1).unwrap(), before);
            for overflow_balance in [true, false] {
                let mut account = before.clone();
                if overflow_balance {
                    account.balance = i128::MAX;
                } else {
                    account.total_deposited = i128::MAX;
                }
                Storage::set_escrow_account(&env, 1, &account);
                assert_eq!(
                    crate::escrow::credit_matching_pool(&env, 1, &token, 1),
                    Err(ContractError::InvalidInput)
                );
                assert_eq!(crate::escrow::get_account(&env, 1).unwrap(), account);
                assert_eq!(Storage::get_grant(&env, 1).unwrap().escrow_balance, 100);
            }
        });
    }

    #[test]
    fn test_isqrt_zero() {
        assert_eq!(isqrt(0), 0);
    }

    #[test]
    fn test_isqrt_one() {
        assert_eq!(isqrt(1), 1);
    }

    #[test]
    fn test_isqrt_four() {
        assert_eq!(isqrt(4), 2);
    }

    #[test]
    fn test_isqrt_nine() {
        assert_eq!(isqrt(9), 3);
    }

    #[test]
    fn test_isqrt_sixteen() {
        assert_eq!(isqrt(16), 4);
    }

    #[test]
    fn test_isqrt_hundred() {
        assert_eq!(isqrt(100), 10);
    }

    #[test]
    fn test_isqrt_perfect_squares() {
        for i in 0..100 {
            let square = i * i;
            assert_eq!(isqrt(square), i);
        }
    }

    // Regression test for issue #888: the `env.storage().persistent().get(...)`
    // call inside `compute_grant_qf_score` had no way to infer its value
    // type from `contribution.amount` alone, which failed to compile with
    // E0282. Seeds contributions directly (perfect-square amounts so the
    // sqrt-sum-squared result is exact) and asserts the full
    // (qf_score, total_direct, unique_contributors) tuple.
    #[test]
    fn test_compute_grant_qf_score_matches_hand_computed_example() {
        let env = Env::default();
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            let round_id: u32 = 1;
            let grant_id: u64 = 1;
            let contributor_a = Address::generate(&env);
            let contributor_b = Address::generate(&env);

            let mut contributors = Vec::new(&env);
            contributors.push_back(contributor_a.clone());
            contributors.push_back(contributor_b.clone());
            env.storage().persistent().set(
                &DataKey::Matching(MatchingKey::GrantContributors(round_id, grant_id)),
                &contributors,
            );

            env.storage().persistent().set(
                &DataKey::Matching(MatchingKey::Contribution(
                    round_id,
                    contributor_a.clone(),
                    grant_id,
                )),
                &MatchingContribution {
                    contributor: contributor_a.clone(),
                    grant_id,
                    amount: 100,
                    contributed_at: 0,
                },
            );
            env.storage().persistent().set(
                &DataKey::Matching(MatchingKey::Contribution(
                    round_id,
                    contributor_b.clone(),
                    grant_id,
                )),
                &MatchingContribution {
                    contributor: contributor_b.clone(),
                    grant_id,
                    amount: 400,
                    contributed_at: 0,
                },
            );

            let (qf_score, total_direct, unique_contributors) =
                compute_grant_qf_score(&env, round_id, grant_id);

            // sqrt(100) + sqrt(400) = 10 + 20 = 30; qf_score = 30^2 = 900.
            assert_eq!(qf_score, 900);
            assert_eq!(total_direct, 500);
            assert_eq!(unique_contributors, 2);
        });
    }

    #[test]
    fn test_isqrt_non_perfect_squares() {
        assert_eq!(isqrt(2), 1);
        assert_eq!(isqrt(3), 1);
        assert_eq!(isqrt(5), 2);
        assert_eq!(isqrt(8), 2);
        assert_eq!(isqrt(15), 3);
        assert_eq!(isqrt(26), 5);
    }

    #[test]
    fn test_isqrt_negative() {
        assert_eq!(isqrt(-1), 0);
        assert_eq!(isqrt(-100), 0);
    }

    #[test]
    fn test_isqrt_large() {
        assert_eq!(isqrt(1_000_000), 1_000);
        assert_eq!(isqrt(1_000_000_000_000), 1_000_000);
    }

    #[test]
    fn test_matching_allocation_structure() {
        let env = soroban_sdk::Env::default();
        let allocation = MatchingAllocation {
            grant_id: 1,
            direct_contributions: 1000,
            match_amount: 500,
            unique_contributors: 5,
            qf_score: 250,
        };

        assert_eq!(allocation.grant_id, 1);
        assert_eq!(allocation.direct_contributions, 1000);
        assert_eq!(allocation.match_amount, 500);
        assert_eq!(allocation.unique_contributors, 5);
        assert_eq!(allocation.qf_score, 250);
    }

    #[test]
    fn test_matching_contribution_structure() {
        let env = soroban_sdk::Env::default();
        let contributor = Address::generate(&env);

        let contribution = MatchingContribution {
            contributor: contributor.clone(),
            grant_id: 1,
            amount: 500,
            contributed_at: 1000,
        };

        assert_eq!(contribution.grant_id, 1);
        assert_eq!(contribution.amount, 500);
        assert_eq!(contribution.contributed_at, 1000);
    }

    #[test]
    fn test_matching_round_structure() {
        let env = soroban_sdk::Env::default();
        let admin = Address::generate(&env);
        let token = Address::generate(&env);
        let grant_ids = Vec::from_array(&env, [1u64, 2u64, 3u64]);

        let round = MatchingRound {
            id: 1,
            token: token.clone(),
            matching_pool: 10_000,
            start_ledger: 100,
            end_ledger: 1000,
            eligible_grant_ids: grant_ids,
            allocations: Vec::new(&env),
            finalized: false,
            distributed: false,
            created_by: admin.clone(),
        };

        assert_eq!(round.id, 1);
        assert_eq!(round.matching_pool, 10_000);
        assert!(!round.finalized);
        assert!(!round.distributed);
    }

    #[test]
    fn test_distribute_fails_and_leaves_round_undistributed_on_deposit_failure() {
        use soroban_sdk::testutils::Ledger;
        use soroban_sdk::token::StellarAssetClient;

        let env = soroban_sdk::Env::default();
        env.mock_all_auths();

        crate::test_utils::register_contract(&env);

        crate::test_utils::in_contract(&env, || {
            let admin = Address::generate(&env);
            let token_admin = Address::generate(&env);
            let token_contract = env
                .register_stellar_asset_contract_v2(token_admin.clone())
                .address();
            let stellar_asset = StellarAssetClient::new(&env, &token_contract);
            stellar_asset.mint(&admin, &1_000_000);

            let grant_with_escrow: u64 = 1;
            let grant_without_escrow: u64 = 2;

            // Only grant_with_escrow has an escrow account opened, simulating an
            // eligible grant whose escrow doesn't exist yet.
            let owner = Address::generate(&env);
            crate::storage::Storage::set_grant(
                &env,
                grant_with_escrow,
                &crate::types::Grant {
                    id: grant_with_escrow,
                    owner: owner.clone(),
                    title: soroban_sdk::String::from_str(&env, "G"),
                    description: soroban_sdk::String::from_str(&env, "D"),
                    token: token_contract.clone(),
                    status: crate::types::GrantStatus::Active,
                    total_amount: 1_000,
                    milestone_amount: 1_000,
                    reviewers: Vec::new(&env),
                    total_milestones: 1,
                    milestones_paid_out: 0,
                    escrow_balance: 0,
                    funders: Vec::new(&env),
                    reason: None,
                    timestamp: 0,
                    require_compliance: None,
                },
            );
            crate::escrow::open(&env, grant_with_escrow, &owner, &token_contract).unwrap();

            let eligible = Vec::from_array(&env, [grant_with_escrow, grant_without_escrow]);
            let round_id = create_round(&env, &admin, &token_contract, 1_000, 1, eligible).unwrap();

            let contributor = Address::generate(&env);
            stellar_asset.mint(&contributor, &1_000_000);
            contribute(&env, &contributor, round_id, grant_with_escrow, 400).unwrap();
            contribute(&env, &contributor, round_id, grant_without_escrow, 100).unwrap();

            env.ledger().with_mut(|li| {
                li.sequence_number += 2;
            });
            compute_allocations(&env, round_id).unwrap();

            let err = distribute(&env, round_id).unwrap_err();
            assert_eq!(err, ContractError::EscrowNotFound);

            // The round must not be marked distributed when a deposit failed,
            // so the failure isn't silently discarded and funds aren't stranded.
            let round = get_round(&env, round_id).unwrap();
            assert!(!round.distributed);
        });
    }

    // ── Issue #1549: round lifecycle, QF allocation rounding, distribution ──

    struct QfFixture {
        env: Env,
        token: Address,
        admin: Address,
    }

    /// Registers the contract, a SAC token and an admin holding 1_000_000
    /// tokens. Grants 1..=`grant_count` are stored as active with an open
    /// escrow so `distribute` can credit them.
    fn setup_qf(grant_count: u64) -> QfFixture {
        use crate::storage::Storage;
        use crate::types::{Grant, GrantStatus};
        use soroban_sdk::String;

        let env = Env::default();
        // Token transfers are authorized from inside the contract frame, so
        // they are not root invocations.
        env.mock_all_auths_allowing_non_root_auth();
        crate::test_utils::register_contract(&env);
        let (token, admin) = crate::test_utils::in_contract(&env, || {
            let token_admin = Address::generate(&env);
            let token = env
                .register_stellar_asset_contract_v2(token_admin)
                .address();
            let admin = Address::generate(&env);
            token::StellarAssetClient::new(&env, &token).mint(&admin, &1_000_000);

            for id in 1..=grant_count {
                let owner = Address::generate(&env);
                Storage::set_grant(
                    &env,
                    id,
                    &Grant {
                        id,
                        owner: owner.clone(),
                        title: String::from_str(&env, "QF grant"),
                        description: String::from_str(&env, ""),
                        token: token.clone(),
                        status: GrantStatus::Active,
                        total_amount: 10_000,
                        milestone_amount: 10_000,
                        reviewers: Vec::new(&env),
                        total_milestones: 1,
                        milestones_paid_out: 0,
                        escrow_balance: 0,
                        funders: Vec::new(&env),
                        reason: None,
                        timestamp: 0,
                        require_compliance: None,
                    },
                );
                crate::escrow::open(&env, id, &owner, &token).unwrap();
            }
            (token, admin)
        });
        QfFixture { env, token, admin }
    }

    fn funded_contributor(f: &QfFixture) -> Address {
        let who = Address::generate(&f.env);
        token::StellarAssetClient::new(&f.env, &f.token).mint(&who, &10_000);
        who
    }

    fn advance_ledgers(env: &Env, by: u32) {
        use soroban_sdk::testutils::Ledger;
        env.ledger().with_mut(|li| li.sequence_number += by);
    }

    fn grant_ids(env: &Env, ids: &[u64]) -> Vec<u64> {
        let mut v = Vec::new(env);
        for id in ids {
            v.push_back(*id);
        }
        v
    }

    #[test]
    fn test_create_round_stores_round_and_escrows_pool() {
        let f = setup_qf(2);
        let env = &f.env;
        advance_ledgers(env, 10);
        crate::test_utils::in_contract(env, || {
            let tc = token::Client::new(env, &f.token);
            let contract = env.current_contract_address();

            let r1 =
                create_round(env, &f.admin, &f.token, 5_000, 100, grant_ids(env, &[1, 2])).unwrap();
            assert_eq!(r1, 1);
            assert_eq!(tc.balance(&f.admin), 995_000);
            assert_eq!(tc.balance(&contract), 5_000);

            let round = get_round(env, r1).unwrap();
            assert_eq!(round.id, 1);
            assert_eq!(round.token, f.token);
            assert_eq!(round.matching_pool, 5_000);
            assert_eq!(round.start_ledger, 10);
            assert_eq!(round.end_ledger, 110);
            assert_eq!(round.eligible_grant_ids, grant_ids(env, &[1, 2]));
            assert!(round.allocations.is_empty());
            assert!(!round.finalized);
            assert!(!round.distributed);
            assert_eq!(round.created_by, f.admin);
            assert_eq!(
                env.storage()
                    .persistent()
                    .get::<_, i128>(&DataKey::Matching(MatchingKey::Pool(r1))),
                Some(5_000)
            );

            let r2 = create_round(env, &f.admin, &f.token, 1, 1, grant_ids(env, &[2])).unwrap();
            assert_eq!(r2, 2);
            assert_eq!(tc.balance(&contract), 5_001);
            assert!(get_allocations(env, r2).is_empty());
            assert_eq!(get_round(env, 3), Err(ContractError::InvalidInput));
        });
    }

    #[test]
    fn test_create_round_rejects_invalid_pool_and_empty_grant_list() {
        let f = setup_qf(1);
        let env = &f.env;
        crate::test_utils::in_contract(env, || {
            for pool in [0, -1] {
                assert_eq!(
                    create_round(env, &f.admin, &f.token, pool, 10, grant_ids(env, &[1])),
                    Err(ContractError::InvalidInput)
                );
            }
            assert_eq!(
                create_round(env, &f.admin, &f.token, 100, 10, Vec::new(env)),
                Err(ContractError::InvalidInput)
            );
            // Rejected calls neither consume a round id nor move funds.
            assert_eq!(
                token::Client::new(env, &f.token).balance(&f.admin),
                1_000_000
            );
            assert_eq!(
                create_round(env, &f.admin, &f.token, 100, 10, grant_ids(env, &[1])),
                Ok(1)
            );
        });
    }

    #[test]
    fn test_contribute_accumulates_and_tracks_unique_contributors() {
        let f = setup_qf(1);
        let env = &f.env;
        let alice = funded_contributor(&f);
        let bob = funded_contributor(&f);
        crate::test_utils::in_contract(env, || {
            let round =
                create_round(env, &f.admin, &f.token, 100, 10, grant_ids(env, &[1])).unwrap();

            contribute(env, &alice, round, 1, 36).unwrap();
            contribute(env, &alice, round, 1, 64).unwrap();
            contribute(env, &bob, round, 1, 25).unwrap();

            let a = get_contribution(env, round, &alice, 1).unwrap();
            assert_eq!(a.contributor, alice);
            assert_eq!(a.grant_id, 1);
            assert_eq!(a.amount, 100);
            assert_eq!(get_contribution(env, round, &bob, 1).unwrap().amount, 25);
            assert!(get_contribution(env, round + 1, &alice, 1).is_none());

            let contributors: Vec<Address> = env
                .storage()
                .persistent()
                .get(&DataKey::Matching(MatchingKey::GrantContributors(round, 1)))
                .unwrap();
            assert_eq!(
                contributors,
                Vec::from_array(env, [alice.clone(), bob.clone()])
            );

            let tc = token::Client::new(env, &f.token);
            assert_eq!(tc.balance(&alice), 10_000 - 100);
            assert_eq!(tc.balance(&bob), 10_000 - 25);
            assert_eq!(tc.balance(&env.current_contract_address()), 100 + 125);

            // Repeat contributions are summed before the square root, so the
            // per-contributor sqrt uses 100, not 36 and 64 separately:
            // (sqrt(100) + sqrt(25))^2 = (10 + 5)^2 = 225.
            assert_eq!(compute_grant_qf_score(env, round, 1), (225, 125, 2));
        });
    }

    #[test]
    fn test_contribute_rejects_bad_amount_grant_round_and_window() {
        let f = setup_qf(2);
        let env = &f.env;
        let alice = funded_contributor(&f);
        crate::test_utils::in_contract(env, || {
            let round =
                create_round(env, &f.admin, &f.token, 100, 5, grant_ids(env, &[1])).unwrap();

            for amount in [0, -10] {
                assert_eq!(
                    contribute(env, &alice, round, 1, amount),
                    Err(ContractError::InvalidInput)
                );
            }
            // Grant 2 exists but is not eligible for this round.
            assert_eq!(
                contribute(env, &alice, round, 2, 10),
                Err(ContractError::InvalidInput)
            );
            assert_eq!(
                contribute(env, &alice, 99, 1, 10),
                Err(ContractError::InvalidInput)
            );
            assert!(get_contribution(env, round, &alice, 1).is_none());
        });

        // end_ledger is inclusive: ledger 5 is still open, ledger 6 is closed.
        advance_ledgers(env, 5);
        crate::test_utils::in_contract(env, || {
            contribute(env, &alice, 1, 1, 10).unwrap();
        });
        advance_ledgers(env, 1);
        crate::test_utils::in_contract(env, || {
            assert_eq!(
                contribute(env, &alice, 1, 1, 10),
                Err(ContractError::InvalidState)
            );
            assert_eq!(get_contribution(env, 1, &alice, 1).unwrap().amount, 10);
        });
    }

    /// Three grants, uneven contributions, non-perfect-square amounts and a
    /// pool that does not divide evenly.
    ///
    ///   grant 1: alice 36 + 64 (=100), bob 100  -> (10 + 10)^2 = 400
    ///   grant 2: carol 400                      -> (20)^2      = 400
    ///   grant 3: dave 2, erin 3                 -> (1 + 1)^2   = 4
    ///                                   total QF score         = 804
    ///
    /// With a pool of 1_000:
    ///   grant 1: 400 * 1000 / 804 = 497 (497.51 floored)
    ///   grant 2: 400 * 1000 / 804 = 497
    ///   grant 3:   4 * 1000 / 804 =   4 (4.975 floored)
    ///   allocated 998, dust 2 stays in the contract.
    #[test]
    fn test_compute_allocations_quadratic_with_uneven_contributions_and_dust() {
        let f = setup_qf(3);
        let env = &f.env;
        let alice = funded_contributor(&f);
        let bob = funded_contributor(&f);
        let carol = funded_contributor(&f);
        let dave = funded_contributor(&f);
        let erin = funded_contributor(&f);

        crate::test_utils::in_contract(env, || {
            let round = create_round(
                env,
                &f.admin,
                &f.token,
                1_000,
                10,
                grant_ids(env, &[1, 2, 3]),
            )
            .unwrap();
            contribute(env, &alice, round, 1, 36).unwrap();
            contribute(env, &alice, round, 1, 64).unwrap();
            contribute(env, &bob, round, 1, 100).unwrap();
            contribute(env, &carol, round, 2, 400).unwrap();
            contribute(env, &dave, round, 3, 2).unwrap();
            contribute(env, &erin, round, 3, 3).unwrap();

            // Round is still open.
            assert_eq!(
                compute_allocations(env, round),
                Err(ContractError::InvalidState)
            );
            assert!(!get_round(env, round).unwrap().finalized);
        });

        advance_ledgers(env, 11);
        crate::test_utils::in_contract(env, || {
            let returned = compute_allocations(env, 1).unwrap();
            assert_eq!(returned.len(), 3);
            for (i, (gid, direct, unique, score)) in [
                (1u64, 200i128, 2u32, 400i128),
                (2, 400, 1, 400),
                (3, 5, 2, 4),
            ]
            .into_iter()
            .enumerate()
            {
                let a = returned.get(i as u32).unwrap();
                assert_eq!(a.grant_id, gid);
                assert_eq!(a.direct_contributions, direct);
                assert_eq!(a.unique_contributors, unique);
                assert_eq!(a.qf_score, score);
            }

            let stored = get_allocations(env, 1);
            let matches: std::vec::Vec<(u64, i128)> = stored
                .iter()
                .map(|a| (a.grant_id, a.match_amount))
                .collect();
            assert_eq!(matches, [(1, 497), (2, 497), (3, 4)]);

            // Breadth beats depth: grant 1 raised half of grant 2's direct
            // amount from two donors and earns the same match.
            let total_matched: i128 = stored.iter().map(|a| a.match_amount).sum();
            assert_eq!(total_matched, 998);
            assert_eq!(1_000 - total_matched, 2);

            let round = get_round(env, 1).unwrap();
            assert!(round.finalized);
            assert!(!round.distributed);
            assert_eq!(
                compute_allocations(env, 1),
                Err(ContractError::InvalidState)
            );
            assert_eq!(
                compute_allocations(env, 2),
                Err(ContractError::InvalidInput)
            );
        });
    }

    #[test]
    fn test_distribute_credits_each_grant_escrow_with_its_match() {
        let f = setup_qf(3);
        let env = &f.env;
        let alice = funded_contributor(&f);
        let bob = funded_contributor(&f);
        let carol = funded_contributor(&f);
        let dave = funded_contributor(&f);
        let erin = funded_contributor(&f);

        crate::test_utils::in_contract(env, || {
            create_round(
                env,
                &f.admin,
                &f.token,
                1_000,
                10,
                grant_ids(env, &[1, 2, 3]),
            )
            .unwrap();
            contribute(env, &alice, 1, 1, 100).unwrap();
            contribute(env, &bob, 1, 1, 100).unwrap();
            contribute(env, &carol, 1, 2, 400).unwrap();
            contribute(env, &dave, 1, 3, 2).unwrap();
            contribute(env, &erin, 1, 3, 3).unwrap();
            assert_eq!(distribute(env, 1), Err(ContractError::InvalidState));
        });

        advance_ledgers(env, 11);
        crate::test_utils::in_contract(env, || {
            compute_allocations(env, 1).unwrap();
            let tc = token::Client::new(env, &f.token);
            let contract = env.current_contract_address();
            let held_before = tc.balance(&contract);
            assert_eq!(held_before, 1_000 + 605);

            distribute(env, 1).unwrap();

            for (gid, expected) in [(1u64, 497i128), (2, 497), (3, 4)] {
                let account = crate::escrow::get_account(env, gid).unwrap();
                assert_eq!(account.balance, expected);
                assert_eq!(account.total_deposited, expected);
                assert_eq!(
                    crate::storage::Storage::get_grant(env, gid)
                        .unwrap()
                        .escrow_balance,
                    expected
                );
            }
            // Distribution is a ledger credit; no tokens leave the contract.
            assert_eq!(tc.balance(&contract), held_before);
            assert!(get_round(env, 1).unwrap().distributed);
            assert_eq!(distribute(env, 1), Err(ContractError::InvalidState));
            assert_eq!(distribute(env, 2), Err(ContractError::InvalidInput));
        });
    }

    #[test]
    fn test_round_without_contributions_finalizes_with_zero_matches() {
        let f = setup_qf(2);
        let env = &f.env;
        crate::test_utils::in_contract(env, || {
            create_round(env, &f.admin, &f.token, 1_000, 0, grant_ids(env, &[1, 2])).unwrap();
        });
        advance_ledgers(env, 1);
        crate::test_utils::in_contract(env, || {
            compute_allocations(env, 1).unwrap();
            let stored = get_allocations(env, 1);
            assert_eq!(stored.len(), 2);
            for a in stored.iter() {
                assert_eq!(a.qf_score, 0);
                assert_eq!(a.match_amount, 0);
                assert_eq!(a.direct_contributions, 0);
                assert_eq!(a.unique_contributors, 0);
            }

            // Zero matches are skipped, so distribute succeeds without
            // touching any escrow.
            distribute(env, 1).unwrap();
            assert!(get_round(env, 1).unwrap().distributed);
            for gid in [1u64, 2] {
                assert_eq!(crate::escrow::get_account(env, gid).unwrap().balance, 0);
            }
        });
    }

    #[test]
    fn test_single_grant_round_receives_entire_pool() {
        let f = setup_qf(1);
        let env = &f.env;
        let alice = funded_contributor(&f);
        crate::test_utils::in_contract(env, || {
            create_round(env, &f.admin, &f.token, 777, 1, grant_ids(env, &[1])).unwrap();
            // isqrt(10) = 3 -> score 9; 9 * 777 / 9 = 777, no dust.
            contribute(env, &alice, 1, 1, 10).unwrap();
        });
        advance_ledgers(env, 2);
        crate::test_utils::in_contract(env, || {
            compute_allocations(env, 1).unwrap();
            let a = get_allocations(env, 1).get(0).unwrap();
            assert_eq!(a.qf_score, 9);
            assert_eq!(a.match_amount, 777);
            distribute(env, 1).unwrap();
            assert_eq!(crate::escrow::get_account(env, 1).unwrap().balance, 777);
        });
    }
}
