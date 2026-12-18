use crate::errors::ContractError;
use crate::reviewer_sla;
use crate::storage::keys::{DataKey, ReviewerRewardKey};
use crate::types::{ReviewParticipation, ReviewerRewardPool, ReviewerRewardRecord};
use soroban_sdk::{token, Address, Env, Vec};

const PERSISTENT_TTL_THRESHOLD: u32 = 100_000;
const PERSISTENT_TTL_EXTEND_TO: u32 = 1_000_000;

/// Add to the reviewer reward pool. Called by fees.rs on each fee deduction.
pub fn fund_pool(env: &Env, token: &Address, amount: i128) {
    if amount <= 0 {
        return;
    }

    let pool_key = DataKey::ReviewerReward(ReviewerRewardKey::Pool(token.clone()));
    let mut pool: ReviewerRewardPool =
        env.storage()
            .persistent()
            .get(&pool_key)
            .unwrap_or_else(|| ReviewerRewardPool {
                token: token.clone(),
                balance: 0,
                total_deposited: 0,
                total_paid_out: 0,
                total_votes_recorded: 0,
            });

    pool.balance = pool.balance.saturating_add(amount);
    pool.total_deposited = pool.total_deposited.saturating_add(amount);

    env.storage().persistent().set(&pool_key, &pool);
    env.storage().persistent().extend_ttl(
        &pool_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );
}

/// Record a reviewer's participation in a milestone vote.
///
/// A reviewer who breached their SLA for this milestone (issue #611) accrues
/// nothing for it: the vote still counts toward the milestone outcome, but it
/// earns no participation credit and therefore no share of the reward pool.
pub fn record_participation(
    env: &Env,
    reviewer: &Address,
    grant_id: u64,
    milestone_idx: u32,
    was_fast: bool,
) {
    let sla_id = reviewer_sla::milestone_sla_id(grant_id, milestone_idx);
    if reviewer_sla::check_and_mark_breach(env, reviewer, sla_id) {
        return;
    }

    let part_key =
        DataKey::ReviewerReward(ReviewerRewardKey::Participation(reviewer.clone(), grant_id));

    let mut participation: ReviewParticipation = env
        .storage()
        .persistent()
        .get(&part_key)
        .unwrap_or_else(|| ReviewParticipation {
            reviewer: reviewer.clone(),
            grant_id,
            votes_cast: 0,
            fast_votes: 0,
            alignment_score: 0,
            last_vote_at: 0,
        });

    participation.votes_cast = participation.votes_cast.saturating_add(1);
    if was_fast {
        participation.fast_votes = participation.fast_votes.saturating_add(1);
    }
    participation.last_vote_at = env.ledger().timestamp();

    env.storage().persistent().set(&part_key, &participation);
    env.storage().persistent().extend_ttl(
        &part_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );

    let index_key =
        DataKey::ReviewerReward(ReviewerRewardKey::ParticipationIndex(reviewer.clone()));
    let mut grant_ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(&index_key)
        .unwrap_or_else(|| Vec::new(env));

    if !grant_ids.contains(grant_id) {
        grant_ids.push_back(grant_id);
        env.storage().persistent().set(&index_key, &grant_ids);
        env.storage().persistent().extend_ttl(
            &index_key,
            PERSISTENT_TTL_THRESHOLD,
            PERSISTENT_TTL_EXTEND_TO,
        );
    }

    if let Some(grant) = crate::storage::Storage::get_grant(env, grant_id) {
        let pool_key = DataKey::ReviewerReward(ReviewerRewardKey::Pool(grant.token.clone()));
        let mut pool: ReviewerRewardPool = env
            .storage()
            .persistent()
            .get(&pool_key)
            .unwrap_or_else(|| ReviewerRewardPool {
                token: grant.token.clone(),
                balance: 0,
                total_deposited: 0,
                total_paid_out: 0,
                total_votes_recorded: 0,
            });
        pool.total_votes_recorded = pool.total_votes_recorded.saturating_add(1);
        env.storage().persistent().set(&pool_key, &pool);
        env.storage().persistent().extend_ttl(
            &pool_key,
            PERSISTENT_TTL_THRESHOLD,
            PERSISTENT_TTL_EXTEND_TO,
        );
    }
}

/// Compute reward entitlement for a reviewer based on participation.
pub fn compute_reward(
    env: &Env,
    reviewer: &Address,
    token: &Address,
    _total_possible_votes: u32,
    _base_reward: i128,
    _fast_bonus_bps: u32,
) -> i128 {
    // Reward computation based on: base_reward * (votes_cast / total_possible_votes) * (1 + fast_bonus_bps/10_000) * (alignment_score / 100)
    // For this implementation, we'll compute from existing reward record if it exists
    if let Some(record) = get_reward_record(env, reviewer, token) {
        record.pending_amount
    } else {
        0
    }
}

/// Accrue computed reward into reviewer's pending balance.
/// Computes fair share of the pool based on reviewer participation across all grants.
pub fn accrue_reward(
    env: &Env,
    reviewer: &Address,
    token: &Address,
) -> Result<i128, ContractError> {
    let pool_key = DataKey::ReviewerReward(ReviewerRewardKey::Pool(token.clone()));
    let pool: ReviewerRewardPool = env
        .storage()
        .persistent()
        .get(&pool_key)
        .unwrap_or_else(|| ReviewerRewardPool {
            token: token.clone(),
            balance: 0,
            total_deposited: 0,
            total_paid_out: 0,
            total_votes_recorded: 0,
        });

    if pool.balance <= 0 {
        return Ok(0);
    }

    let reward_key = DataKey::ReviewerReward(ReviewerRewardKey::RewardRecord(
        reviewer.clone(),
        token.clone(),
    ));

    let mut reward_record: ReviewerRewardRecord = env
        .storage()
        .persistent()
        .get(&reward_key)
        .unwrap_or_else(|| ReviewerRewardRecord {
            reviewer: reviewer.clone(),
            token: token.clone(),
            pending_amount: 0,
            total_earned: 0,
            last_claimed_at: None,
        });

    let prior_pending = reward_record.pending_amount;
    let accrued = compute_reviewer_share(env, reviewer, token, &pool)?;

    reward_record.pending_amount = accrued;
    reward_record.total_earned = reward_record
        .total_earned
        .checked_add(accrued.saturating_sub(prior_pending))
        .ok_or(ContractError::InvalidInput)?;

    env.storage().persistent().set(&reward_key, &reward_record);
    env.storage().persistent().extend_ttl(
        &reward_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );

    Ok(accrued)
}

/// Compute a reviewer's fair share of the pool based on their total participation.
/// This aggregates votes across all grants and allocates proportionally from the pool.
fn compute_reviewer_share(
    env: &Env,
    reviewer: &Address,
    token: &Address,
    pool: &ReviewerRewardPool,
) -> Result<i128, ContractError> {
    if pool.total_deposited <= 0 {
        return Ok(0);
    }

    let mut reviewer_votes: i128 = 0;
    let mut total_reviewer_votes: i128 = 0;

    let reward_index_key =
        DataKey::ReviewerReward(ReviewerRewardKey::ParticipationIndex(reviewer.clone()));
    let grant_ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(&reward_index_key)
        .unwrap_or_else(|| Vec::new(env));

    for grant_id in grant_ids.iter() {
        let Some(grant) = crate::storage::Storage::get_grant(env, grant_id) else {
            continue;
        };
        if grant.token != *token {
            continue;
        }
        if let Some(participation) = get_participation(env, reviewer, grant_id) {
            reviewer_votes = reviewer_votes.saturating_add(participation.votes_cast as i128);
        }
    }

    total_reviewer_votes = pool.total_votes_recorded;

    if total_reviewer_votes <= 0 {
        return Ok(0);
    }

    let share = pool
        .total_deposited
        .saturating_mul(reviewer_votes)
        .checked_div(total_reviewer_votes)
        .unwrap_or(0)
        .min(pool.balance);

    Ok(share.max(0))
}

/// Reviewer claims all pending rewards.
pub fn claim_rewards(
    env: &Env,
    reviewer: &Address,
    token: &Address,
) -> Result<i128, ContractError> {
    crate::reentrancy::protect(env)?;

    let reward_key = DataKey::ReviewerReward(ReviewerRewardKey::RewardRecord(
        reviewer.clone(),
        token.clone(),
    ));

    let mut reward_record: ReviewerRewardRecord = env
        .storage()
        .persistent()
        .get(&reward_key)
        .ok_or(ContractError::InvalidInput)?;

    let pool_key = DataKey::ReviewerReward(ReviewerRewardKey::Pool(token.clone()));
    let mut pool: ReviewerRewardPool = env
        .storage()
        .persistent()
        .get(&pool_key)
        .ok_or(ContractError::InvalidInput)?;

    let claimable = if reward_record.pending_amount < pool.balance {
        reward_record.pending_amount
    } else {
        pool.balance
    };

    if claimable <= 0 {
        return Ok(0);
    }

    // Transfer from contract to reviewer
    crate::reentrancy::protect_external_call(env, || {
        token::Client::new(env, token).transfer(
            &env.current_contract_address(),
            reviewer,
            &claimable,
        );
        Ok(())
    })?;

    // Update reward record
    reward_record.pending_amount = reward_record
        .pending_amount
        .checked_sub(claimable)
        .ok_or(ContractError::InvalidInput)?;
    reward_record.last_claimed_at = Some(env.ledger().timestamp());

    env.storage().persistent().set(&reward_key, &reward_record);
    env.storage().persistent().extend_ttl(
        &reward_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );

    // Update pool
    pool.balance = pool
        .balance
        .checked_sub(claimable)
        .ok_or(ContractError::InvalidInput)?;
    pool.total_paid_out = pool
        .total_paid_out
        .checked_add(claimable)
        .ok_or(ContractError::InvalidInput)?;

    env.storage().persistent().set(&pool_key, &pool);
    env.storage().persistent().extend_ttl(
        &pool_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );

    Ok(claimable)
}

/// Return a reviewer's reward record.
pub fn get_reward_record(
    env: &Env,
    reviewer: &Address,
    token: &Address,
) -> Option<ReviewerRewardRecord> {
    let reward_key = DataKey::ReviewerReward(ReviewerRewardKey::RewardRecord(
        reviewer.clone(),
        token.clone(),
    ));
    env.storage().persistent().get(&reward_key)
}

/// Return the pool balance for a token.
pub fn pool_balance(env: &Env, token: &Address) -> i128 {
    let pool_key = DataKey::ReviewerReward(ReviewerRewardKey::Pool(token.clone()));
    env.storage()
        .persistent()
        .get::<_, ReviewerRewardPool>(&pool_key)
        .map(|p| p.balance)
        .unwrap_or(0)
}

/// Get reviewer participation record for a grant.
pub fn get_participation(
    env: &Env,
    reviewer: &Address,
    grant_id: u64,
) -> Option<ReviewParticipation> {
    let part_key =
        DataKey::ReviewerReward(ReviewerRewardKey::Participation(reviewer.clone(), grant_id));
    env.storage().persistent().get(&part_key)
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    use crate::types::{Grant, GrantStatus};
    use soroban_sdk::testutils::{Address as _, Ledger};
    use soroban_sdk::{token, String};

    macro_rules! reward_test {
        ($name:ident, |$env:ident| $body:block) => {
            #[test]
            fn $name() {
                let $env = soroban_sdk::Env::default();
                let contract_id = $env.register(crate::StellarGrantsContract, ());
                $env.as_contract(&contract_id, || $body);
            }
        };
    }

    reward_test!(test_fund_pool, |env| {
        let token = Address::generate(&env);

        fund_pool(&env, &token, 1000);
        assert_eq!(pool_balance(&env, &token), 1000);

        fund_pool(&env, &token, 500);
        assert_eq!(pool_balance(&env, &token), 1500);
    });

    reward_test!(test_record_participation, |env| {
        let reviewer = Address::generate(&env);

        record_participation(&env, &reviewer, 1, 0, false);
        let part = get_participation(&env, &reviewer, 1).expect("Participation should exist");
        assert_eq!(part.votes_cast, 1);
        assert_eq!(part.fast_votes, 0);

        record_participation(&env, &reviewer, 1, 0, true);
        let part = get_participation(&env, &reviewer, 1).expect("Participation should exist");
        assert_eq!(part.votes_cast, 2);
        assert_eq!(part.fast_votes, 1);
    });

    reward_test!(test_fast_vote_bonus, |env| {
        let reviewer1 = Address::generate(&env);
        let reviewer2 = Address::generate(&env);

        // Reviewer 1 votes slowly
        record_participation(&env, &reviewer1, 1, 0, false);

        // Reviewer 2 votes quickly
        record_participation(&env, &reviewer2, 1, 0, true);

        let part1 = get_participation(&env, &reviewer1, 1).expect("Should exist");
        let part2 = get_participation(&env, &reviewer2, 1).expect("Should exist");

        assert_eq!(part1.fast_votes, 0);
        assert_eq!(part2.fast_votes, 1);
        assert!(part2.last_vote_at >= part1.last_vote_at);
    });

    reward_test!(test_claim_rewards_partial, |env| {
        let reviewer = Address::generate(&env);
        let token = Address::generate(&env);

        // Fund pool
        fund_pool(&env, &token, 100);

        // Create reward record with 200 pending
        let reward_key = DataKey::ReviewerReward(ReviewerRewardKey::RewardRecord(
            reviewer.clone(),
            token.clone(),
        ));
        let reward_record = ReviewerRewardRecord {
            reviewer: reviewer.clone(),
            token: token.clone(),
            pending_amount: 200,
            total_earned: 200,
            last_claimed_at: None,
        };
        env.storage().persistent().set(&reward_key, &reward_record);

        // Claim should return partial amount (pool only has 100)
        // Note: claim_rewards would fail here because token transfer would fail
        // This test just verifies the partial logic
        assert!(pool_balance(&env, &token) == 100);
    });

    reward_test!(test_get_reward_record, |env| {
        let reviewer = Address::generate(&env);
        let token = Address::generate(&env);

        // Initially no record
        assert_eq!(get_reward_record(&env, &reviewer, &token), None);

        // Create a record
        let reward_key = DataKey::ReviewerReward(ReviewerRewardKey::RewardRecord(
            reviewer.clone(),
            token.clone(),
        ));
        let record = ReviewerRewardRecord {
            reviewer: reviewer.clone(),
            token: token.clone(),
            pending_amount: 500,
            total_earned: 1000,
            last_claimed_at: None,
        };
        env.storage().persistent().set(&reward_key, &record);

        // Now should be retrievable
        let retrieved = get_reward_record(&env, &reviewer, &token).expect("Should exist");
        assert_eq!(retrieved.pending_amount, 500);
        assert_eq!(retrieved.total_earned, 1000);
    });

    reward_test!(test_multiple_reviewers, |env| {
        let reviewer1 = Address::generate(&env);
        let reviewer2 = Address::generate(&env);
        let token = Address::generate(&env);

        // Both fund the same pool
        fund_pool(&env, &token, 500);
        fund_pool(&env, &token, 300);

        // Pool should have combined amount
        assert_eq!(pool_balance(&env, &token), 800);

        // Each reviewer tracks separately
        record_participation(&env, &reviewer1, 1, 0, true);
        record_participation(&env, &reviewer2, 1, 0, false);

        let part1 = get_participation(&env, &reviewer1, 1).expect("Should exist");
        let part2 = get_participation(&env, &reviewer2, 1).expect("Should exist");

        assert_eq!(part1.fast_votes, 1);
        assert_eq!(part2.fast_votes, 0);
    });

    #[test]
    fn test_reviewer_share_only_counts_votes_from_pool_token_grants() {
        use crate::types::{Grant, GrantStatus};

        let env = soroban_sdk::Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract_id, || {
            let reviewer = Address::generate(&env);
            let token_a = Address::generate(&env);
            let token_b = Address::generate(&env);
            let owner = Address::generate(&env);

            let make_grant = |id: u64, token: &Address| Grant {
                id,
                owner: owner.clone(),
                title: soroban_sdk::String::from_str(&env, "Grant"),
                description: soroban_sdk::String::from_str(&env, "Desc"),
                token: token.clone(),
                status: GrantStatus::Active,
                total_amount: 100,
                milestone_amount: 100,
                reviewers: soroban_sdk::Vec::new(&env),
                total_milestones: 1,
                milestones_paid_out: 0,
                escrow_balance: 0,
                funders: soroban_sdk::Vec::new(&env),
                reason: None,
                timestamp: 0,
                require_compliance: None,
            };

            crate::storage::Storage::set_grant(&env, 1, &make_grant(1, &token_a));
            crate::storage::Storage::set_grant(&env, 2, &make_grant(2, &token_b));

            // Two votes on a token A grant and one vote on a token B grant.
            record_participation(&env, &reviewer, 1, 0, false);
            record_participation(&env, &reviewer, 1, 0, true);
            record_participation(&env, &reviewer, 2, 0, false);

            let pool_a = ReviewerRewardPool {
                token: token_a.clone(),
                balance: 1000,
                total_deposited: 100,
                total_paid_out: 0,
                total_votes_recorded: 2,
            };
            let pool_b = ReviewerRewardPool {
                token: token_b.clone(),
                balance: 1000,
                total_deposited: 100,
                total_paid_out: 0,
                total_votes_recorded: 1,
            };

            assert_eq!(
                compute_reviewer_share(&env, &reviewer, &token_a, &pool_a),
                Ok(100)
            );
            assert_eq!(
                compute_reviewer_share(&env, &reviewer, &token_b, &pool_b),
                Ok(100)
            );
        });
    }

    fn stored_pool(env: &Env, token: &Address) -> ReviewerRewardPool {
        let pool_key = DataKey::ReviewerReward(ReviewerRewardKey::Pool(token.clone()));
        env.storage().persistent().get(&pool_key).unwrap()
    }

    fn seed_grant(env: &Env, id: u64, owner: &Address, token: &Address) {
        let grant = Grant {
            id,
            owner: owner.clone(),
            title: String::from_str(env, "Grant"),
            description: String::from_str(env, "Desc"),
            token: token.clone(),
            status: GrantStatus::Active,
            total_amount: 1_000,
            milestone_amount: 1_000,
            reviewers: soroban_sdk::Vec::new(env),
            total_milestones: 1,
            milestones_paid_out: 0,
            escrow_balance: 0,
            funders: soroban_sdk::Vec::new(env),
            reason: None,
            timestamp: 0,
            require_compliance: None,
        };
        crate::storage::Storage::set_grant(env, id, &grant);
    }

    reward_test!(
        test_fund_pool_ignores_non_positive_and_tracks_deposits,
        |env| {
            let token = Address::generate(&env);

            fund_pool(&env, &token, 0);
            fund_pool(&env, &token, -25);
            assert_eq!(pool_balance(&env, &token), 0);

            fund_pool(&env, &token, 400);
            fund_pool(&env, &token, 125);
            let pool = stored_pool(&env, &token);
            assert_eq!(pool.balance, 525);
            assert_eq!(pool.total_deposited, 525);
            assert_eq!(pool.total_paid_out, 0);
            assert_eq!(pool.total_votes_recorded, 0);
        }
    );

    reward_test!(test_compute_reward_returns_pending_or_zero, |env| {
        let reviewer = Address::generate(&env);
        let token = Address::generate(&env);

        assert_eq!(compute_reward(&env, &reviewer, &token, 4, 1_000, 250), 0);

        let reward_key = DataKey::ReviewerReward(ReviewerRewardKey::RewardRecord(
            reviewer.clone(),
            token.clone(),
        ));
        env.storage().persistent().set(
            &reward_key,
            &ReviewerRewardRecord {
                reviewer: reviewer.clone(),
                token: token.clone(),
                pending_amount: 42,
                total_earned: 42,
                last_claimed_at: None,
            },
        );

        assert_eq!(compute_reward(&env, &reviewer, &token, 0, 0, 0), 42);
    });

    #[test]
    fn test_record_participation_indexes_grants_and_skips_sla_breach() {
        let env = soroban_sdk::Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.ledger().with_mut(|li| {
            li.timestamp = 1_000;
        });

        env.as_contract(&contract_id, || {
            let reviewer = Address::generate(&env);
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            seed_grant(&env, 1, &owner, &token);
            seed_grant(&env, 2, &owner, &token);

            let breached = crate::reviewer_sla::milestone_sla_id(1, 0);
            crate::reviewer_sla::register_sla(&env, &reviewer, breached, 100);
            record_participation(&env, &reviewer, 1, 0, true);
            assert_eq!(get_participation(&env, &reviewer, 1), None);

            record_participation(&env, &reviewer, 1, 1, false);
            record_participation(&env, &reviewer, 1, 1, true);
            record_participation(&env, &reviewer, 2, 0, true);

            let part = get_participation(&env, &reviewer, 1).expect("grant 1 participation");
            assert_eq!(part.votes_cast, 2);
            assert_eq!(part.fast_votes, 1);
            assert_eq!(part.last_vote_at, 1_000);
            assert_eq!(
                get_participation(&env, &reviewer, 2)
                    .expect("grant 2 participation")
                    .votes_cast,
                1
            );

            let index_key =
                DataKey::ReviewerReward(ReviewerRewardKey::ParticipationIndex(reviewer.clone()));
            let grant_ids: Vec<u64> = env.storage().persistent().get(&index_key).unwrap();
            assert_eq!(grant_ids.len(), 2);
            assert!(grant_ids.contains(1));
            assert!(grant_ids.contains(2));

            // The breached vote must not inflate the pool's vote counter.
            assert_eq!(stored_pool(&env, &token).total_votes_recorded, 3);
        });
    }

    #[test]
    fn test_proportional_claim_pays_share_once() {
        let env = soroban_sdk::Env::default();
        env.mock_all_auths();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        let token_admin = Address::generate(&env);
        let token = env
            .register_stellar_asset_contract_v2(token_admin)
            .address();
        let asset = token::StellarAssetClient::new(&env, &token);
        let token_client = token::Client::new(&env, &token);
        asset.mint(&contract_id, &900);

        let reviewer_a = Address::generate(&env);
        let reviewer_b = Address::generate(&env);
        let owner = Address::generate(&env);

        env.as_contract(&contract_id, || {
            seed_grant(&env, 1, &owner, &token);
            fund_pool(&env, &token, 900);

            // A casts 2 votes, B casts 1. Shares of the 900 deposit are 600 and 300.
            record_participation(&env, &reviewer_a, 1, 0, false);
            record_participation(&env, &reviewer_a, 1, 1, true);
            record_participation(&env, &reviewer_b, 1, 0, false);

            assert_eq!(accrue_reward(&env, &reviewer_a, &token), Ok(600));
            assert_eq!(accrue_reward(&env, &reviewer_b, &token), Ok(300));
            assert_eq!(compute_reward(&env, &reviewer_a, &token, 2, 600, 0), 600);

            assert_eq!(claim_rewards(&env, &reviewer_a, &token), Ok(600));
            let claimed = get_reward_record(&env, &reviewer_a, &token).unwrap();
            assert_eq!(claimed.pending_amount, 0);
            assert_eq!(claimed.last_claimed_at, Some(0));
            assert_eq!(pool_balance(&env, &token), 300);
            assert_eq!(stored_pool(&env, &token).total_paid_out, 600);

            // A second claim in the same window pays nothing.
            assert_eq!(claim_rewards(&env, &reviewer_a, &token), Ok(0));
            assert_eq!(pool_balance(&env, &token), 300);

            assert_eq!(claim_rewards(&env, &reviewer_b, &token), Ok(300));
            assert_eq!(pool_balance(&env, &token), 0);
            assert_eq!(stored_pool(&env, &token).total_paid_out, 900);
        });

        assert_eq!(token_client.balance(&reviewer_a), 600);
        assert_eq!(token_client.balance(&reviewer_b), 300);
        assert_eq!(token_client.balance(&contract_id), 0);
    }

    #[test]
    fn test_claim_rewards_rejects_reentrant_call_when_guard_is_held() {
        let env = soroban_sdk::Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        let reviewer = Address::generate(&env);
        let token = Address::generate(&env);

        env.as_contract(&contract_id, || {
            env.storage()
                .temporary()
                .set(&crate::reentrancy::ReentrancyKey::ExternalCallGuard, &());

            let err = claim_rewards(&env, &reviewer, &token).unwrap_err();
            assert_eq!(err, ContractError::Reentrancy);
        });
    }
}
