/// Public crowdsourced review module (issue #590).
/// Any registered contributor may submit a non-binding signal (thumbs up/down with comment)
/// on a milestone. Reviews are visible to formal reviewers but do not affect governance votes.
use soroban_sdk::{Address, Env, String, Vec};

use crate::constants::{MAX_PUBLIC_REVIEWS_PER_MILESTONE, MAX_PUBLIC_REVIEW_COMMENT_LEN};
use crate::errors::ContractError;
use crate::events::Events;
use crate::storage::Storage;
use crate::types::{PublicReview, PublicReviewSignal};

/// Submit or update a public review for a milestone.
/// One review per (reviewer, grant_id, milestone_idx). Resubmission updates the existing entry
/// and preserves the accumulated `helpful_votes`.
pub fn submit_review(
    env: &Env,
    reviewer: &Address,
    grant_id: u64,
    milestone_idx: u32,
    signal: PublicReviewSignal,
    comment: String,
) -> Result<(), ContractError> {
    reviewer.require_auth();
    let grant = Storage::get_grant(env, grant_id).ok_or(ContractError::GrantNotFound)?;
    if milestone_idx >= grant.total_milestones {
        return Err(ContractError::MilestoneIndexOutOfBounds);
    }
    if comment.len() > MAX_PUBLIC_REVIEW_COMMENT_LEN {
        return Err(ContractError::CommentTooLong);
    }

    let profile = Storage::get_contributor(env, reviewer.clone());
    let reviewer_reputation = profile.map(|p| p.reputation_score as u32).unwrap_or(0);

    let prior_helpful = Storage::get_public_reviewer_record(env, reviewer, grant_id, milestone_idx)
        .map(|r| r.helpful_votes)
        .unwrap_or(0);

    let review = PublicReview {
        reviewer: reviewer.clone(),
        grant_id,
        milestone_idx,
        signal,
        comment,
        reviewer_reputation,
        submitted_at: env.ledger().timestamp(),
        helpful_votes: prior_helpful,
    };

    let mut reviews = Storage::get_public_reviews(env, grant_id, milestone_idx);
    let mut found_idx: Option<u32> = None;
    for i in 0..reviews.len() {
        let r = reviews.get(i).unwrap();
        if r.reviewer == *reviewer {
            found_idx = Some(i);
            break;
        }
    }
    if let Some(idx) = found_idx {
        reviews.set(idx, review.clone());
    } else {
        if reviews.len() >= MAX_PUBLIC_REVIEWS_PER_MILESTONE {
            return Err(ContractError::TooManyPublicReviews);
        }
        reviews.push_back(review.clone());
    }

    Storage::set_public_reviews(env, grant_id, milestone_idx, &reviews);
    Storage::set_public_reviewer_record(env, reviewer, grant_id, milestone_idx, &review);

    Events::emit_public_review_submitted(env, grant_id, milestone_idx, reviewer.clone());
    Ok(())
}

/// Vote a public review as helpful. Any address may cast a helpful vote; duplicates are allowed
/// (the contract does not enforce unique voters per review to stay gas-light).
pub fn mark_helpful(
    env: &Env,
    voter: &Address,
    grant_id: u64,
    milestone_idx: u32,
    reviewer: &Address,
) -> Result<(), ContractError> {
    voter.require_auth();

    let mut review = Storage::get_public_reviewer_record(env, reviewer, grant_id, milestone_idx)
        .ok_or(ContractError::ReviewNotFound)?;

    review.helpful_votes = review.helpful_votes.saturating_add(1);
    Storage::set_public_reviewer_record(env, reviewer, grant_id, milestone_idx, &review);

    let mut reviews = Storage::get_public_reviews(env, grant_id, milestone_idx);
    for i in 0..reviews.len() {
        let mut r = reviews.get(i).unwrap();
        if r.reviewer == *reviewer {
            r.helpful_votes = review.helpful_votes;
            reviews.set(i, r);
            break;
        }
    }
    Storage::set_public_reviews(env, grant_id, milestone_idx, &reviews);

    Events::emit_review_marked_helpful(
        env,
        grant_id,
        milestone_idx,
        reviewer.clone(),
        voter.clone(),
    );
    Ok(())
}

/// Return all public reviews for a milestone, sorted by `reviewer_reputation` descending.
pub fn get_reviews(env: &Env, grant_id: u64, milestone_idx: u32) -> Vec<PublicReview> {
    let reviews = Storage::get_public_reviews(env, grant_id, milestone_idx);
    let len = reviews.len();
    if len <= 1 {
        return reviews;
    }
    // Bubble sort (small n ≤ MAX_PAGE_SIZE, no recursion)
    let mut sorted = reviews;
    for i in 0..len {
        for j in 0..(len.saturating_sub(1 + i)) {
            let a = sorted.get(j).unwrap();
            let b = sorted.get(j + 1).unwrap();
            if a.reviewer_reputation < b.reviewer_reputation {
                sorted.set(j, b);
                sorted.set(j + 1, a);
            }
        }
    }
    sorted
}

/// Return aggregated signal counts: (positive, neutral, negative).
pub fn aggregate_signals(env: &Env, grant_id: u64, milestone_idx: u32) -> (u32, u32, u32) {
    let reviews = Storage::get_public_reviews(env, grant_id, milestone_idx);
    let mut positive = 0u32;
    let mut neutral = 0u32;
    let mut negative = 0u32;
    for r in reviews.iter() {
        match r.signal {
            PublicReviewSignal::Positive => positive = positive.saturating_add(1),
            PublicReviewSignal::Neutral => neutral = neutral.saturating_add(1),
            PublicReviewSignal::Negative => negative = negative.saturating_add(1),
        }
    }
    (positive, neutral, negative)
}

/// Return a specific reviewer's public review for a milestone, if any.
pub fn get_review(
    env: &Env,
    reviewer: &Address,
    grant_id: u64,
    milestone_idx: u32,
) -> Option<PublicReview> {
    Storage::get_public_reviewer_record(env, reviewer, grant_id, milestone_idx)
}

/// Return true if the given address has already submitted a public review for this milestone.
pub fn has_reviewed(env: &Env, reviewer: &Address, grant_id: u64, milestone_idx: u32) -> bool {
    Storage::get_public_reviewer_record(env, reviewer, grant_id, milestone_idx).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::{testutils::Address as _, Env, String};

    fn make_grant(env: &Env, id: u64, total_milestones: u32) -> crate::types::Grant {
        crate::types::Grant {
            id,
            owner: Address::generate(env),
            title: String::from_str(env, "G"),
            description: String::from_str(env, "D"),
            token: Address::generate(env),
            status: crate::types::GrantStatus::Active,
            total_amount: 0,
            milestone_amount: 0,
            reviewers: Vec::new(env),
            total_milestones,
            milestones_paid_out: 0,
            escrow_balance: 0,
            funders: Vec::new(env),
            reason: None,
            timestamp: 0,
            require_compliance: None,
        }
    }

    /// Registers the contract and seeds grants 1 and 2, which the tests review.
    fn setup() -> Env {
        let env = Env::default();
        env.mock_all_auths();
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            for id in [1, 2] {
                Storage::set_grant(&env, id, &make_grant(&env, id, 3));
            }
        });
        env
    }

    // Each call runs in its own contract frame, as a separate invocation would.

    fn submit_review(
        env: &Env,
        reviewer: &Address,
        grant_id: u64,
        milestone_idx: u32,
        signal: PublicReviewSignal,
        comment: String,
    ) -> Result<(), ContractError> {
        crate::test_utils::in_contract(env, || {
            super::submit_review(env, reviewer, grant_id, milestone_idx, signal, comment)
        })
    }

    fn mark_helpful(
        env: &Env,
        voter: &Address,
        grant_id: u64,
        milestone_idx: u32,
        reviewer: &Address,
    ) -> Result<(), ContractError> {
        crate::test_utils::in_contract(env, || {
            super::mark_helpful(env, voter, grant_id, milestone_idx, reviewer)
        })
    }

    fn aggregate_signals(env: &Env, grant_id: u64, milestone_idx: u32) -> (u32, u32, u32) {
        crate::test_utils::in_contract(env, || {
            super::aggregate_signals(env, grant_id, milestone_idx)
        })
    }

    fn get_review(
        env: &Env,
        reviewer: &Address,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Option<PublicReview> {
        crate::test_utils::in_contract(env, || {
            super::get_review(env, reviewer, grant_id, milestone_idx)
        })
    }

    fn has_reviewed(env: &Env, reviewer: &Address, grant_id: u64, milestone_idx: u32) -> bool {
        crate::test_utils::in_contract(env, || {
            super::has_reviewed(env, reviewer, grant_id, milestone_idx)
        })
    }

    #[test]
    fn submit_updates_aggregate_signals() {
        let env = setup();

        let reviewer = Address::generate(&env);
        let grant_id = 1u64;
        let milestone_idx = 0u32;

        submit_review(
            &env,
            &reviewer,
            grant_id,
            milestone_idx,
            PublicReviewSignal::Positive,
            String::from_str(&env, "Great work!"),
        )
        .unwrap();

        let (pos, neu, neg) = aggregate_signals(&env, grant_id, milestone_idx);
        assert_eq!(pos, 1);
        assert_eq!(neu, 0);
        assert_eq!(neg, 0);
    }

    #[test]
    fn mark_helpful_increments_count() {
        let env = setup();

        let reviewer = Address::generate(&env);
        let voter = Address::generate(&env);

        submit_review(
            &env,
            &reviewer,
            1,
            0,
            PublicReviewSignal::Neutral,
            String::from_str(&env, "OK"),
        )
        .unwrap();

        mark_helpful(&env, &voter, 1, 0, &reviewer).unwrap();

        let review = get_review(&env, &reviewer, 1, 0).unwrap();
        assert_eq!(review.helpful_votes, 1);
    }

    #[test]
    fn has_reviewed_returns_true_after_submission() {
        let env = setup();

        let reviewer = Address::generate(&env);
        assert!(!has_reviewed(&env, &reviewer, 1, 0));

        submit_review(
            &env,
            &reviewer,
            1,
            0,
            PublicReviewSignal::Negative,
            String::from_str(&env, "Needs work"),
        )
        .unwrap();

        assert!(has_reviewed(&env, &reviewer, 1, 0));
    }

    #[test]
    fn three_reviews_aggregate_reflects_counts() {
        let env = setup();

        for signal in [
            PublicReviewSignal::Positive,
            PublicReviewSignal::Positive,
            PublicReviewSignal::Negative,
        ] {
            let reviewer = Address::generate(&env);
            submit_review(
                &env,
                &reviewer,
                2,
                1,
                signal,
                String::from_str(&env, "comment"),
            )
            .unwrap();
        }

        let (pos, neu, neg) = aggregate_signals(&env, 2, 1);
        assert_eq!(pos, 2);
        assert_eq!(neu, 0);
        assert_eq!(neg, 1);
    }

    #[test]
    fn comment_exceeding_max_length_rejected() {
        let env = setup();

        let reviewer = Address::generate(&env);
        // One character over the limit
        let s = String::from_bytes(&env, &[b'a'; MAX_PUBLIC_REVIEW_COMMENT_LEN as usize + 1]);

        let result = submit_review(&env, &reviewer, 1, 0, PublicReviewSignal::Positive, s);
        assert_eq!(result, Err(ContractError::CommentTooLong));
    }

    #[test]
    fn submit_review_rejects_when_cap_reached() {
        let env = setup();

        let grant_id = 1u64;
        let milestone_idx = 0u32;
        let mut first_reviewer: Option<Address> = None;

        for _ in 0..MAX_PUBLIC_REVIEWS_PER_MILESTONE {
            let reviewer = Address::generate(&env);
            if first_reviewer.is_none() {
                first_reviewer = Some(reviewer.clone());
            }
            submit_review(
                &env,
                &reviewer,
                grant_id,
                milestone_idx,
                PublicReviewSignal::Positive,
                String::from_str(&env, "Good"),
            )
            .unwrap();
        }

        // 51st reviewer should be rejected
        let extra_reviewer = Address::generate(&env);
        let result = submit_review(
            &env,
            &extra_reviewer,
            grant_id,
            milestone_idx,
            PublicReviewSignal::Positive,
            String::from_str(&env, "Extra"),
        );
        assert_eq!(result, Err(ContractError::TooManyPublicReviews));

        // Existing reviewer can still update their review
        let update_result = submit_review(
            &env,
            &first_reviewer.unwrap(),
            grant_id,
            milestone_idx,
            PublicReviewSignal::Neutral,
            String::from_str(&env, "Updated comment"),
        );
        assert!(update_result.is_ok());
    }

    #[test]
    fn submit_review_rejects_nonexistent_grant() {
        let env = setup();
        let reviewer = Address::generate(&env);
        let result = submit_review(
            &env,
            &reviewer,
            999_999u64,
            0u32,
            PublicReviewSignal::Positive,
            String::from_str(&env, "Hi"),
        );
        assert_eq!(result, Err(ContractError::GrantNotFound));
    }

    #[test]
    fn submit_review_rejects_milestone_out_of_bounds() {
        let env = setup();
        let reviewer = Address::generate(&env);

        // create a grant with only 1 milestone
        let owner = Address::generate(&env);
        let grant = crate::types::Grant {
            id: 1234,
            owner: owner.clone(),
            title: String::from_str(&env, "G"),
            description: String::from_str(&env, "D"),
            token: Address::generate(&env),
            status: crate::types::GrantStatus::Active,
            total_amount: 0,
            milestone_amount: 0,
            reviewers: Vec::new(&env),
            total_milestones: 1,
            milestones_paid_out: 0,
            escrow_balance: 0,
            funders: Vec::new(&env),
            reason: None,
            timestamp: 0,
            require_compliance: None,
        };
        crate::test_utils::in_contract(&env, || Storage::set_grant(&env, 1234, &grant));

        let result = submit_review(
            &env,
            &reviewer,
            1234,
            1u32,
            PublicReviewSignal::Neutral,
            String::from_str(&env, "oob"),
        );
        assert_eq!(result, Err(ContractError::MilestoneIndexOutOfBounds));
    }

    // ── #1695: submit_review / mark_helpful / aggregate_signals / has_reviewed ──

    #[test]
    fn submit_review_success_stores_review() {
        let env = setup();
        let reviewer = Address::generate(&env);

        submit_review(
            &env,
            &reviewer,
            1,
            0,
            PublicReviewSignal::Positive,
            String::from_str(&env, "Looks good"),
        )
        .unwrap();

        let review = get_review(&env, &reviewer, 1, 0).unwrap();
        assert_eq!(review.reviewer, reviewer);
        assert_eq!(review.signal, PublicReviewSignal::Positive);
        assert_eq!(review.helpful_votes, 0);
    }

    #[test]
    fn submit_review_resubmission_updates_signal_preserves_helpful_votes() {
        let env = setup();
        let reviewer = Address::generate(&env);
        let voter = Address::generate(&env);

        // First submission
        submit_review(
            &env,
            &reviewer,
            1,
            0,
            PublicReviewSignal::Positive,
            String::from_str(&env, "First"),
        )
        .unwrap();

        // Someone marks it helpful
        mark_helpful(&env, &voter, 1, 0, &reviewer).unwrap();

        // Resubmit with different signal
        submit_review(
            &env,
            &reviewer,
            1,
            0,
            PublicReviewSignal::Negative,
            String::from_str(&env, "Changed mind"),
        )
        .unwrap();

        let review = get_review(&env, &reviewer, 1, 0).unwrap();
        // Signal updated but helpful_votes preserved
        assert_eq!(review.signal, PublicReviewSignal::Negative);
        assert_eq!(review.helpful_votes, 1);
    }

    #[test]
    fn mark_helpful_multiple_times_accumulates() {
        let env = setup();
        let reviewer = Address::generate(&env);
        let voter1 = Address::generate(&env);
        let voter2 = Address::generate(&env);

        submit_review(
            &env,
            &reviewer,
            1,
            0,
            PublicReviewSignal::Neutral,
            String::from_str(&env, "Neutral take"),
        )
        .unwrap();

        mark_helpful(&env, &voter1, 1, 0, &reviewer).unwrap();
        mark_helpful(&env, &voter2, 1, 0, &reviewer).unwrap();

        let review = get_review(&env, &reviewer, 1, 0).unwrap();
        assert_eq!(review.helpful_votes, 2);
    }

    #[test]
    fn mark_helpful_same_voter_twice_accumulates() {
        // The contract explicitly allows duplicate helpful votes (gas-light design).
        let env = setup();
        let reviewer = Address::generate(&env);
        let voter = Address::generate(&env);

        submit_review(
            &env,
            &reviewer,
            1,
            0,
            PublicReviewSignal::Positive,
            String::from_str(&env, "Good"),
        )
        .unwrap();

        mark_helpful(&env, &voter, 1, 0, &reviewer).unwrap();
        mark_helpful(&env, &voter, 1, 0, &reviewer).unwrap();

        let review = get_review(&env, &reviewer, 1, 0).unwrap();
        assert_eq!(review.helpful_votes, 2);
    }

    #[test]
    fn mark_helpful_missing_review_returns_error() {
        let env = setup();
        let voter = Address::generate(&env);
        let nonexistent_reviewer = Address::generate(&env);

        let err = mark_helpful(&env, &voter, 1, 0, &nonexistent_reviewer).unwrap_err();
        assert_eq!(err, ContractError::ReviewNotFound);
    }

    #[test]
    fn aggregate_signals_all_signal_types() {
        let env = setup();

        for signal in [
            PublicReviewSignal::Positive,
            PublicReviewSignal::Neutral,
            PublicReviewSignal::Negative,
            PublicReviewSignal::Negative,
        ] {
            let reviewer = Address::generate(&env);
            submit_review(&env, &reviewer, 1, 2, signal, String::from_str(&env, "c")).unwrap();
        }

        let (pos, neu, neg) = aggregate_signals(&env, 1, 2);
        assert_eq!(pos, 1);
        assert_eq!(neu, 1);
        assert_eq!(neg, 2);
    }

    #[test]
    fn aggregate_signals_empty_milestone_returns_zeros() {
        let env = setup();
        let (pos, neu, neg) = aggregate_signals(&env, 1, 0);
        assert_eq!((pos, neu, neg), (0, 0, 0));
    }

    #[test]
    fn has_reviewed_false_before_true_after() {
        let env = setup();
        let reviewer = Address::generate(&env);

        assert!(!has_reviewed(&env, &reviewer, 1, 0));

        submit_review(
            &env,
            &reviewer,
            1,
            0,
            PublicReviewSignal::Positive,
            String::from_str(&env, "hi"),
        )
        .unwrap();

        assert!(has_reviewed(&env, &reviewer, 1, 0));
    }

    #[test]
    fn has_reviewed_independent_per_milestone() {
        let env = setup();
        let reviewer = Address::generate(&env);

        submit_review(
            &env,
            &reviewer,
            1,
            0,
            PublicReviewSignal::Positive,
            String::from_str(&env, "ms0"),
        )
        .unwrap();

        // Reviewed milestone 0 but not milestone 1
        assert!(has_reviewed(&env, &reviewer, 1, 0));
        assert!(!has_reviewed(&env, &reviewer, 1, 1));
    }
}
