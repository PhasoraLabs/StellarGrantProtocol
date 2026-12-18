use soroban_sdk::{Address, Env, Vec};

use crate::errors::ContractError;
use crate::grant_index;
use crate::storage::Storage;
use crate::types::{
    DashboardView, GrantCard, GrantDetailView, Milestone, MilestoneState, ProtocolMetrics,
    ReviewerProfile, ReviewerView,
};

const MAX_MULTI_GRANT_BATCH: u32 = 10;

fn build_export_grant(grant: &crate::types::Grant) -> GrantCard {
    GrantCard {
        id: grant.id,
        owner: grant.owner.clone(),
        title: grant.title.clone(),
        description: grant.description.clone(),
        token: grant.token.clone(),
        status: grant.status,
        total_amount: grant.total_amount,
        milestone_amount: grant.milestone_amount,
        total_milestones: grant.total_milestones,
        milestones_paid_out: grant.milestones_paid_out,
        escrow_balance: grant.escrow_balance,
        timestamp: grant.timestamp,
    }
}

fn compute_completion_pct(approved: u32, total: u32) -> u32 {
    if total == 0 {
        return 0;
    }
    (approved * 100) / total
}

/// Return all data needed for the grant detail page. Single RPC call.
pub fn grant_detail(env: &Env, grant_id: u64) -> Result<GrantDetailView, ContractError> {
    let grant = Storage::get_grant(env, grant_id).ok_or(ContractError::GrantNotFound)?;

    let mut milestones = Vec::new(env);
    let mut approved_count: u32 = 0;
    let mut current_milestone_idx: u32 = 0;

    for idx in 0..grant.total_milestones {
        if let Some(ms) = Storage::get_milestone(env, grant_id, idx) {
            if ms.state == MilestoneState::Approved {
                approved_count += 1;
            }
            if ms.state == MilestoneState::Submitted {
                current_milestone_idx = idx;
            }
            milestones.push_back(ms);
        } else {
            milestones.push_back(Milestone {
                idx,
                description: soroban_sdk::String::from_str(env, ""),
                amount: grant.milestone_amount,
                state: MilestoneState::Pending,
                votes: soroban_sdk::Map::new(env),
                approvals: 0,
                rejections: 0,
                reasons: soroban_sdk::Map::new(env),
                status_updated_at: 0,
                proof_url: None,
                submission_timestamp: 0,
                deadline: None,
                reviewer_count_snapshot: 0,
                reviewer_list_snapshot: soroban_sdk::Vec::new(env),
            });
        }
    }

    let completion_pct = compute_completion_pct(approved_count, grant.total_milestones);

    let funder_count = grant.funders.len();
    let reviewer_count = grant.reviewers.len();
    let escrow_balance = grant.escrow_balance;

    let mut reputation_scores = Vec::new(env);
    for reviewer in grant.reviewers.iter() {
        let rep = Storage::get_reviewer_reputation(env, reviewer.clone());
        reputation_scores.push_back((reviewer, rep));
    }

    Ok(GrantDetailView {
        grant,
        milestones,
        escrow_balance,
        funder_count,
        reviewer_count,
        current_milestone_idx,
        completion_pct,
        reputation_scores,
    })
}

/// Return all data needed for the protocol dashboard. Single RPC call.
pub fn dashboard(env: &Env) -> DashboardView {
    let active_grant_ids = grant_index::by_status(env, crate::types::GrantStatus::Active, 0, 1001);
    let truncated = active_grant_ids.len() > 1000;
    let active_grants = if truncated {
        1000
    } else {
        active_grant_ids.len() as u32
    };

    let protocol_metrics = get_or_default_metrics(env);

    let recent_grant_ids = grant_index::recent(env, 0, 10);

    let mut total_funded_usd: i128 = 0;
    let mut total_paid_out_usd: i128 = 0;

    for (i, grant_id) in active_grant_ids.iter().enumerate() {
        if i >= 1000 {
            break;
        }
        if let Some(grant) = Storage::get_grant(env, grant_id) {
            total_funded_usd += grant.escrow_balance;
            total_paid_out_usd += grant.milestone_amount * grant.milestones_paid_out as i128;
        }
    }

    let contributor_count = protocol_metrics.total_contributors_registered;
    let reviewer_count = Storage::get_reviewer_allowlist(env).len();

    DashboardView {
        active_grants,
        total_funded_usd,
        total_paid_out_usd,
        total_contributors: contributor_count,
        total_reviewers: reviewer_count,
        recent_grant_ids,
        protocol_metrics,
        truncated,
    }
}

/// Return all data needed for a reviewer's personal dashboard.
pub fn reviewer_dashboard(env: &Env, reviewer: &Address) -> ReviewerView {
    let profile = Storage::get_reviewer_profile(env, reviewer).unwrap_or(ReviewerProfile {
        reviewer: reviewer.clone(),
        display_name: soroban_sdk::String::from_str(env, ""),
        expertise_tags: soroban_sdk::Vec::new(env),
        hourly_rate: None,
        reviews_completed: 0,
        average_turnaround_ledgers: 0,
        availability: crate::types::ReviewerAvailability::Available,
        registered_at: 0,
        reputation_score: 0,
    });

    let reputation = Storage::get_reviewer_reputation(env, reviewer.clone());

    let mut pending_votes = soroban_sdk::Vec::new(env);
    let mut sla_breach_count: u32 = 0;

    let active_grants = grant_index::by_status(env, crate::types::GrantStatus::Active, 0, 101);
    let mut truncated = false;
    for (i, grant_id) in active_grants.iter().enumerate() {
        if i >= 100 {
            truncated = true;
            break;
        }
        if let Some(grant) = Storage::get_grant(env, grant_id) {
            if !grant.reviewers.contains(reviewer.clone()) {
                continue;
            }
            for idx in 0..grant.total_milestones {
                // Issue #611: surface SLA breaches this reviewer has accrued.
                let sla_id = crate::reviewer_sla::milestone_sla_id(grant_id, idx);
                if let Some(sla) = crate::reviewer_sla::get_sla(env, reviewer, sla_id) {
                    if sla.breached {
                        sla_breach_count = sla_breach_count.saturating_add(1);
                    }
                }
                if let Some(ms) = Storage::get_milestone(env, grant_id, idx) {
                    if ms.state == MilestoneState::Submitted
                        && !ms.votes.contains_key(reviewer.clone())
                    {
                        pending_votes.push_back((grant_id, idx));
                    }
                }
            }
        }
    }

    ReviewerView {
        reviewer: reviewer.clone(),
        profile,
        reputation,
        pending_votes,
        sla_breach_count,
        pending_rewards: 0,
        truncated,
    }
}

/// Return detail views for multiple grants at once (max 10).
pub fn multi_grant_detail(
    env: &Env,
    grant_ids: Vec<u64>,
) -> Result<Vec<GrantDetailView>, ContractError> {
    if grant_ids.len() > MAX_MULTI_GRANT_BATCH {
        return Err(ContractError::BatchSizeExceeded);
    }

    let mut views = Vec::new(env);
    for grant_id in grant_ids.iter() {
        views.push_back(grant_detail(env, grant_id)?);
    }
    Ok(views)
}

/// Return minimal grant cards for a list of grant IDs (cheaper than full detail).
pub fn grant_cards(env: &Env, grant_ids: Vec<u64>) -> Vec<GrantCard> {
    let mut cards = Vec::new(env);
    for grant_id in grant_ids.iter() {
        if let Some(grant) = Storage::get_grant(env, grant_id) {
            cards.push_back(build_export_grant(&grant));
        }
    }
    cards
}

fn get_or_default_metrics(env: &Env) -> ProtocolMetrics {
    Storage::get_protocol_metrics(env).unwrap_or(ProtocolMetrics {
        total_grants_created: 0,
        total_grants_active: 0,
        total_grants_completed: 0,
        total_grants_cancelled: 0,
        total_milestones_approved: 0,
        total_milestones_rejected: 0,
        total_milestones_paid: 0,
        total_contributors_registered: 0,
        total_disputes_raised: 0,
        total_disputes_resolved: 0,
        total_bounties_created: 0,
        total_bounties_awarded: 0,
        last_updated: 0,
    })
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    extern crate std;

    use super::*;
    use crate::types::{Grant, GrantFund, GrantStatus};
    use soroban_sdk::testutils::Address as _;
    use soroban_sdk::{Map, String};

    fn setup() -> Env {
        let env = Env::default();
        crate::test_utils::register_contract(&env);
        env
    }

    struct GrantSpec {
        id: u64,
        status: GrantStatus,
        reviewers: std::vec::Vec<Address>,
        total_milestones: u32,
        milestone_amount: i128,
        milestones_paid_out: u32,
        escrow_balance: i128,
        funders: u32,
    }

    impl GrantSpec {
        fn active(id: u64) -> Self {
            GrantSpec {
                id,
                status: GrantStatus::Active,
                reviewers: std::vec::Vec::new(),
                total_milestones: 1,
                milestone_amount: 100,
                milestones_paid_out: 0,
                escrow_balance: 0,
                funders: 0,
            }
        }
    }

    /// Store a grant and register it in the owner/status/token/global
    /// indexes, mirroring what `grant_create` does.
    fn put_grant(env: &Env, spec: GrantSpec) -> Grant {
        let owner = Address::generate(env);
        let token = Address::generate(env);
        let mut reviewers = Vec::new(env);
        for r in spec.reviewers {
            reviewers.push_back(r);
        }
        let mut funders = Vec::new(env);
        for _ in 0..spec.funders {
            funders.push_back(GrantFund {
                funder: Address::generate(env),
                amount: 1,
            });
        }
        let grant = Grant {
            id: spec.id,
            owner: owner.clone(),
            title: String::from_str(env, "Grant"),
            description: String::from_str(env, "Description"),
            token: token.clone(),
            status: spec.status,
            total_amount: spec.milestone_amount * spec.total_milestones as i128,
            milestone_amount: spec.milestone_amount,
            reviewers,
            total_milestones: spec.total_milestones,
            milestones_paid_out: spec.milestones_paid_out,
            escrow_balance: spec.escrow_balance,
            funders,
            reason: None,
            timestamp: 1_000 + spec.id,
            require_compliance: None,
        };
        Storage::set_grant(env, spec.id, &grant);
        grant_index::on_grant_created(env, spec.id, &owner, &token, spec.status);
        grant
    }

    fn put_milestone(
        env: &Env,
        grant_id: u64,
        idx: u32,
        state: MilestoneState,
        voters: &[&Address],
    ) -> Milestone {
        let mut votes = Map::new(env);
        for v in voters {
            votes.set((*v).clone(), true);
        }
        let ms = Milestone {
            idx,
            description: String::from_str(env, "work"),
            amount: 100,
            state,
            votes,
            approvals: voters.len() as u32,
            rejections: 0,
            reasons: Map::new(env),
            status_updated_at: 0,
            proof_url: None,
            submission_timestamp: 0,
            deadline: None,
            reviewer_count_snapshot: 0,
            reviewer_list_snapshot: Vec::new(env),
        };
        Storage::set_milestone(env, grant_id, idx, &ms);
        ms
    }

    fn detail_ids(views: &Vec<GrantDetailView>) -> std::vec::Vec<u64> {
        views.iter().map(|v| v.grant.id).collect()
    }

    // ── Issue #1547: grant_detail, dashboard, multi_grant_detail ────────────

    #[test]
    fn test_grant_detail_missing_grant_returns_not_found() {
        let env = setup();
        crate::test_utils::in_contract(&env, || {
            assert_eq!(grant_detail(&env, 1), Err(ContractError::GrantNotFound));
        });
    }

    #[test]
    fn test_grant_detail_aggregates_milestones_funders_and_reputation() {
        let env = setup();
        let rev_a = Address::generate(&env);
        let rev_b = Address::generate(&env);
        crate::test_utils::in_contract(&env, || {
            let grant = put_grant(
                &env,
                GrantSpec {
                    reviewers: std::vec![rev_a.clone(), rev_b.clone()],
                    total_milestones: 4,
                    milestone_amount: 250,
                    escrow_balance: 640,
                    funders: 3,
                    ..GrantSpec::active(1)
                },
            );
            let m0 = put_milestone(&env, 1, 0, MilestoneState::Approved, &[&rev_a]);
            let m1 = put_milestone(&env, 1, 1, MilestoneState::Approved, &[&rev_b]);
            let m2 = put_milestone(&env, 1, 2, MilestoneState::Submitted, &[]);
            // Milestone 3 is never stored.
            Storage::set_reviewer_reputation(&env, rev_a.clone(), 7);

            let view = grant_detail(&env, 1).unwrap();
            assert_eq!(view.grant, grant);
            assert_eq!(view.escrow_balance, 640);
            assert_eq!(view.funder_count, 3);
            assert_eq!(view.reviewer_count, 2);
            assert_eq!(view.current_milestone_idx, 2);
            // 2 of 4 approved.
            assert_eq!(view.completion_pct, 50);

            assert_eq!(view.milestones.len(), 4);
            assert_eq!(view.milestones.get(0).unwrap(), m0);
            assert_eq!(view.milestones.get(1).unwrap(), m1);
            assert_eq!(view.milestones.get(2).unwrap(), m2);
            // Missing milestones are filled with a Pending placeholder.
            let placeholder = view.milestones.get(3).unwrap();
            assert_eq!(placeholder.idx, 3);
            assert_eq!(placeholder.state, MilestoneState::Pending);
            assert_eq!(placeholder.amount, 250);
            assert_eq!(placeholder.description, String::from_str(&env, ""));
            assert!(placeholder.votes.is_empty());

            // Reputation is reported per reviewer in grant order; rev_b has
            // no stored score and gets the storage default of 1.
            assert_eq!(
                view.reputation_scores,
                Vec::from_array(&env, [(rev_a.clone(), 7u32), (rev_b.clone(), 1u32)])
            );
        });
    }

    #[test]
    fn test_grant_detail_completion_pct_floors_and_handles_zero_milestones() {
        let env = setup();
        crate::test_utils::in_contract(&env, || {
            put_grant(
                &env,
                GrantSpec {
                    total_milestones: 3,
                    ..GrantSpec::active(1)
                },
            );
            put_milestone(&env, 1, 0, MilestoneState::Approved, &[]);
            put_milestone(&env, 1, 1, MilestoneState::Paid, &[]);
            put_milestone(&env, 1, 2, MilestoneState::Rejected, &[]);
            // Only Approved counts (Paid does not): 1 * 100 / 3 = 33.
            let view = grant_detail(&env, 1).unwrap();
            assert_eq!(view.completion_pct, 33);
            assert_eq!(view.current_milestone_idx, 0);

            put_grant(
                &env,
                GrantSpec {
                    total_milestones: 0,
                    ..GrantSpec::active(2)
                },
            );
            let empty = grant_detail(&env, 2).unwrap();
            assert_eq!(empty.completion_pct, 0);
            assert!(empty.milestones.is_empty());
            assert!(empty.reputation_scores.is_empty());
        });
    }

    #[test]
    fn test_dashboard_empty_protocol_returns_zeroed_view() {
        let env = setup();
        crate::test_utils::in_contract(&env, || {
            let view = dashboard(&env);
            assert_eq!(view.active_grants, 0);
            assert_eq!(view.total_funded_usd, 0);
            assert_eq!(view.total_paid_out_usd, 0);
            assert_eq!(view.total_contributors, 0);
            assert_eq!(view.total_reviewers, 0);
            assert!(view.recent_grant_ids.is_empty());
            assert_eq!(view.protocol_metrics, get_or_default_metrics(&env));
            assert_eq!(view.protocol_metrics.total_grants_created, 0);
            assert!(!view.truncated);
        });
    }

    #[test]
    fn test_dashboard_aggregates_only_active_grants() {
        let env = setup();
        crate::test_utils::in_contract(&env, || {
            put_grant(
                &env,
                GrantSpec {
                    milestone_amount: 100,
                    milestones_paid_out: 2,
                    escrow_balance: 500,
                    total_milestones: 4,
                    ..GrantSpec::active(1)
                },
            );
            put_grant(
                &env,
                GrantSpec {
                    milestone_amount: 50,
                    milestones_paid_out: 1,
                    escrow_balance: 300,
                    total_milestones: 2,
                    ..GrantSpec::active(2)
                },
            );
            put_grant(
                &env,
                GrantSpec {
                    status: GrantStatus::Cancelled,
                    milestone_amount: 1_000,
                    milestones_paid_out: 5,
                    escrow_balance: 9_999,
                    total_milestones: 5,
                    ..GrantSpec::active(3)
                },
            );
            // Grant 4 starts active and is later completed.
            put_grant(
                &env,
                GrantSpec {
                    escrow_balance: 77,
                    milestones_paid_out: 1,
                    ..GrantSpec::active(4)
                },
            );
            grant_index::on_status_changed(&env, 4, GrantStatus::Active, GrantStatus::Completed);

            let mut metrics = get_or_default_metrics(&env);
            metrics.total_contributors_registered = 12;
            metrics.total_grants_created = 4;
            Storage::set_protocol_metrics(&env, &metrics);
            Storage::set_reviewer_allowlist(
                &env,
                &Vec::from_array(
                    &env,
                    [
                        Address::generate(&env),
                        Address::generate(&env),
                        Address::generate(&env),
                    ],
                ),
            );

            let view = dashboard(&env);
            assert_eq!(view.active_grants, 2);
            // 500 + 300 escrowed across active grants only.
            assert_eq!(view.total_funded_usd, 800);
            // 100 * 2 + 50 * 1.
            assert_eq!(view.total_paid_out_usd, 250);
            assert_eq!(view.total_contributors, 12);
            assert_eq!(view.total_reviewers, 3);
            // Recent ids cover every grant regardless of status.
            assert_eq!(
                view.recent_grant_ids,
                Vec::from_array(&env, [1u64, 2, 3, 4])
            );
            assert_eq!(view.protocol_metrics, metrics);
            assert!(!view.truncated);
        });
    }

    #[test]
    fn test_dashboard_recent_grant_ids_capped_at_ten_oldest_first() {
        let env = setup();
        crate::test_utils::in_contract(&env, || {
            for id in 1..=12u64 {
                put_grant(&env, GrantSpec::active(id));
            }
            let view = dashboard(&env);
            assert_eq!(view.active_grants, 12);
            let recent: std::vec::Vec<u64> = view.recent_grant_ids.iter().collect();
            assert_eq!(recent, (1..=10u64).collect::<std::vec::Vec<_>>());
        });
    }

    #[test]
    fn test_multi_grant_detail_preserves_request_order() {
        let env = setup();
        crate::test_utils::in_contract(&env, || {
            for id in 1..=3u64 {
                put_grant(&env, GrantSpec::active(id));
            }
            let views = multi_grant_detail(&env, Vec::from_array(&env, [3u64, 1, 2])).unwrap();
            assert_eq!(detail_ids(&views), [3, 1, 2]);
            assert_eq!(views.get(0).unwrap(), grant_detail(&env, 3).unwrap());

            // Duplicates are returned as requested.
            let dupes = multi_grant_detail(&env, Vec::from_array(&env, [2u64, 2])).unwrap();
            assert_eq!(detail_ids(&dupes), [2, 2]);

            assert!(multi_grant_detail(&env, Vec::new(&env)).unwrap().is_empty());
        });
    }

    #[test]
    fn test_multi_grant_detail_fails_on_any_missing_grant() {
        let env = setup();
        crate::test_utils::in_contract(&env, || {
            put_grant(&env, GrantSpec::active(1));
            put_grant(&env, GrantSpec::active(2));
            assert_eq!(
                multi_grant_detail(&env, Vec::from_array(&env, [1u64, 42, 2])),
                Err(ContractError::GrantNotFound)
            );
        });
    }

    #[test]
    fn test_multi_grant_detail_enforces_batch_limit() {
        let env = setup();
        crate::test_utils::in_contract(&env, || {
            for id in 1..=(MAX_MULTI_GRANT_BATCH as u64 + 1) {
                put_grant(&env, GrantSpec::active(id));
            }
            let mut ids = Vec::new(&env);
            for id in 1..=MAX_MULTI_GRANT_BATCH as u64 {
                ids.push_back(id);
            }
            assert_eq!(
                multi_grant_detail(&env, ids.clone()).unwrap().len(),
                MAX_MULTI_GRANT_BATCH
            );

            ids.push_back(MAX_MULTI_GRANT_BATCH as u64 + 1);
            assert_eq!(
                multi_grant_detail(&env, ids),
                Err(ContractError::BatchSizeExceeded)
            );
        });
    }

    // ── Issue #1548: reviewer_dashboard and grant_cards ─────────────────────

    #[test]
    fn test_reviewer_dashboard_unknown_reviewer_with_empty_queue() {
        let env = setup();
        let reviewer = Address::generate(&env);
        crate::test_utils::in_contract(&env, || {
            // An active grant the reviewer is not assigned to.
            put_grant(&env, GrantSpec::active(1));
            put_milestone(&env, 1, 0, MilestoneState::Submitted, &[]);

            let view = reviewer_dashboard(&env, &reviewer);
            assert_eq!(view.reviewer, reviewer);
            assert_eq!(view.profile.reviewer, reviewer);
            assert_eq!(view.profile.display_name, String::from_str(&env, ""));
            assert!(view.profile.expertise_tags.is_empty());
            assert_eq!(view.profile.hourly_rate, None);
            assert_eq!(view.profile.reviews_completed, 0);
            assert_eq!(
                view.profile.availability,
                crate::types::ReviewerAvailability::Available
            );
            assert_eq!(view.profile.reputation_score, 0);
            // Storage default reputation for an unknown reviewer.
            assert_eq!(view.reputation, 1);
            assert!(view.pending_votes.is_empty());
            assert_eq!(view.sla_breach_count, 0);
            assert_eq!(view.pending_rewards, 0);
            assert!(!view.truncated);
        });
    }

    #[test]
    fn test_reviewer_dashboard_returns_stored_profile_and_reputation() {
        let env = setup();
        let reviewer = Address::generate(&env);
        crate::test_utils::in_contract(&env, || {
            let profile = ReviewerProfile {
                reviewer: reviewer.clone(),
                display_name: String::from_str(&env, "Ada"),
                expertise_tags: Vec::from_array(&env, [String::from_str(&env, "rust")]),
                hourly_rate: Some(150),
                reviews_completed: 9,
                average_turnaround_ledgers: 42,
                availability: crate::types::ReviewerAvailability::Busy,
                registered_at: 5,
                reputation_score: 88,
            };
            Storage::set_reviewer_profile(&env, &profile);
            Storage::set_reviewer_reputation(&env, reviewer.clone(), 31);

            let view = reviewer_dashboard(&env, &reviewer);
            assert_eq!(view.profile, profile);
            assert_eq!(view.reputation, 31);
            assert!(view.pending_votes.is_empty());
        });
    }

    #[test]
    fn test_reviewer_dashboard_lists_only_unvoted_submitted_milestones_on_active_grants() {
        let env = setup();
        let reviewer = Address::generate(&env);
        let other = Address::generate(&env);
        crate::test_utils::in_contract(&env, || {
            put_grant(
                &env,
                GrantSpec {
                    reviewers: std::vec![reviewer.clone(), other.clone()],
                    total_milestones: 4,
                    ..GrantSpec::active(1)
                },
            );
            put_milestone(&env, 1, 0, MilestoneState::Submitted, &[&other]); // pending
            put_milestone(&env, 1, 1, MilestoneState::Submitted, &[&reviewer]); // voted
            put_milestone(&env, 1, 2, MilestoneState::Pending, &[]); // not submitted
            put_milestone(&env, 1, 3, MilestoneState::Approved, &[]); // done

            // Active, but the reviewer is not assigned.
            put_grant(
                &env,
                GrantSpec {
                    reviewers: std::vec![other.clone()],
                    ..GrantSpec::active(2)
                },
            );
            put_milestone(&env, 2, 0, MilestoneState::Submitted, &[]);

            // Assigned, but the grant is cancelled.
            put_grant(
                &env,
                GrantSpec {
                    status: GrantStatus::Cancelled,
                    reviewers: std::vec![reviewer.clone()],
                    ..GrantSpec::active(3)
                },
            );
            put_milestone(&env, 3, 0, MilestoneState::Submitted, &[]);

            put_grant(
                &env,
                GrantSpec {
                    reviewers: std::vec![reviewer.clone()],
                    total_milestones: 2,
                    ..GrantSpec::active(4)
                },
            );
            put_milestone(&env, 4, 1, MilestoneState::Submitted, &[]);

            let view = reviewer_dashboard(&env, &reviewer);
            assert_eq!(
                view.pending_votes,
                Vec::from_array(&env, [(1u64, 0u32), (4u64, 1u32)])
            );
            assert!(!view.truncated);

            // `other` is assigned to grants 1 and 2 and has voted on 1/0.
            let other_view = reviewer_dashboard(&env, &other);
            assert_eq!(
                other_view.pending_votes,
                Vec::from_array(&env, [(1u64, 1u32), (2u64, 0u32)])
            );
        });
    }

    #[test]
    fn test_reviewer_dashboard_counts_breached_slas_on_assigned_grants() {
        use crate::reviewer_sla;

        let env = setup();
        let reviewer = Address::generate(&env);
        crate::test_utils::in_contract(&env, || {
            put_grant(
                &env,
                GrantSpec {
                    reviewers: std::vec![reviewer.clone()],
                    total_milestones: 3,
                    ..GrantSpec::active(1)
                },
            );
            put_grant(&env, GrantSpec::active(2));

            // Ledger timestamp is 0, so a deadline of 0 is already due.
            let breached = reviewer_sla::milestone_sla_id(1, 0);
            reviewer_sla::register_sla(&env, &reviewer, breached, 0);
            assert!(reviewer_sla::check_and_mark_breach(
                &env, &reviewer, breached
            ));

            // Fulfilled before the deadline: not a breach.
            let fulfilled = reviewer_sla::milestone_sla_id(1, 1);
            reviewer_sla::register_sla(&env, &reviewer, fulfilled, 0);
            reviewer_sla::fulfill_sla(&env, &reviewer, fulfilled);

            // Still open (deadline in the future): not a breach.
            reviewer_sla::register_sla(&env, &reviewer, reviewer_sla::milestone_sla_id(1, 2), 100);

            // Breached, but on a grant the reviewer is not assigned to.
            let unassigned = reviewer_sla::milestone_sla_id(2, 0);
            reviewer_sla::register_sla(&env, &reviewer, unassigned, 0);
            assert!(reviewer_sla::check_and_mark_breach(
                &env, &reviewer, unassigned
            ));

            // Breached, but beyond the grant's milestone count.
            let out_of_range = reviewer_sla::milestone_sla_id(1, 3);
            reviewer_sla::register_sla(&env, &reviewer, out_of_range, 0);
            assert!(reviewer_sla::check_and_mark_breach(
                &env,
                &reviewer,
                out_of_range
            ));

            assert_eq!(reviewer_dashboard(&env, &reviewer).sla_breach_count, 1);
        });
    }

    #[test]
    fn test_grant_cards_summaries_match_stored_grants() {
        let env = setup();
        crate::test_utils::in_contract(&env, || {
            let g1 = put_grant(
                &env,
                GrantSpec {
                    total_milestones: 4,
                    milestone_amount: 250,
                    milestones_paid_out: 1,
                    escrow_balance: 750,
                    funders: 2,
                    ..GrantSpec::active(1)
                },
            );
            let g2 = put_grant(
                &env,
                GrantSpec {
                    status: GrantStatus::Completed,
                    total_milestones: 2,
                    milestone_amount: 40,
                    milestones_paid_out: 2,
                    ..GrantSpec::active(2)
                },
            );

            let cards = grant_cards(&env, Vec::from_array(&env, [2u64, 1]));
            assert_eq!(cards.len(), 2);
            for (card, grant) in cards.iter().zip([g2, g1]) {
                assert_eq!(card.id, grant.id);
                assert_eq!(card.owner, grant.owner);
                assert_eq!(card.title, grant.title);
                assert_eq!(card.description, grant.description);
                assert_eq!(card.token, grant.token);
                assert_eq!(card.status, grant.status);
                assert_eq!(card.total_amount, grant.total_amount);
                assert_eq!(card.milestone_amount, grant.milestone_amount);
                assert_eq!(card.total_milestones, grant.total_milestones);
                assert_eq!(card.milestones_paid_out, grant.milestones_paid_out);
                assert_eq!(card.escrow_balance, grant.escrow_balance);
                assert_eq!(card.timestamp, grant.timestamp);
            }
            let first = cards.get(0).unwrap();
            assert_eq!(first.status, GrantStatus::Completed);
            assert_eq!(first.total_amount, 80);
            let second = cards.get(1).unwrap();
            assert_eq!(second.total_amount, 1_000);
            assert_eq!(second.escrow_balance, 750);
        });
    }

    #[test]
    fn test_grant_cards_skips_missing_ids_and_handles_empty_input() {
        let env = setup();
        crate::test_utils::in_contract(&env, || {
            put_grant(&env, GrantSpec::active(1));
            put_grant(&env, GrantSpec::active(3));

            assert!(grant_cards(&env, Vec::new(&env)).is_empty());
            assert!(grant_cards(&env, Vec::from_array(&env, [7u64, 8])).is_empty());

            // Unlike multi_grant_detail, unknown ids are dropped silently and
            // duplicates are repeated.
            let cards = grant_cards(&env, Vec::from_array(&env, [1u64, 2, 3, 1]));
            let ids: std::vec::Vec<u64> = cards.iter().map(|c| c.id).collect();
            assert_eq!(ids, [1, 3, 1]);
        });
    }

    #[test]
    fn test_grant_cards_is_not_bound_by_multi_detail_batch_limit() {
        let env = setup();
        crate::test_utils::in_contract(&env, || {
            let n = MAX_MULTI_GRANT_BATCH as u64 + 5;
            let mut ids = Vec::new(&env);
            for id in 1..=n {
                put_grant(&env, GrantSpec::active(id));
                ids.push_back(id);
            }
            assert_eq!(
                multi_grant_detail(&env, ids.clone()),
                Err(ContractError::BatchSizeExceeded)
            );
            let cards = grant_cards(&env, ids);
            assert_eq!(cards.len() as u64, n);
            assert_eq!(cards.get(cards.len() - 1).unwrap().id, n);
        });
    }
}
