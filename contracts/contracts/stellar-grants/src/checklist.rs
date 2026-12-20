//! Milestone acceptance checklists.
//!
//! A grant owner attaches a list of acceptance criteria to a milestone, the
//! contributor submits evidence against it, and reviewers approve or reject
//! each criterion. `milestone_vote` in `lib.rs` rejects an approve vote with
//! `ContractError::RequiredCriteriaNotMet` while [`all_required_approved`] is
//! `false`. This includes milestones with no submitted checklist, so a
//! milestone can only be voted through after its required criteria are
//! approved here.
//!
//! # Lifecycle
//!
//! 1. **Define**: the grant owner calls [`define_criteria`]. Criteria are
//!    stored per `(grant_id, milestone_idx)`, capped at
//!    `MAX_CRITERIA_PER_MILESTONE` (20).
//! 2. **Submit**: the contributor calls [`submit_checklist`] with one
//!    evidence entry per criterion. The submission copies the criteria and
//!    sets every status to `CheckedByContributor`. Only one submission can
//!    exist per milestone.
//! 3. **Review**: grant reviewers call [`review_criterion`] for each
//!    criterion, setting it to `ApprovedByReviewer` or
//!    `RejectedByReviewer`. After each review, `all_required_met` is
//!    recomputed. A later review of the same criterion overwrites the
//!    earlier one.
//! 4. **Reset**: when a rejected milestone is resubmitted, the milestone
//!    submit path in `lib.rs` calls [`clear_submission`], so approvals given
//!    to the rejected work do not carry over. The contributor then submits a
//!    fresh checklist (step 2), while the criteria from step 1 are kept.
//!
//! ```text
//! (no submission) --submit_checklist--> CheckedByContributor
//!     CheckedByContributor --review_criterion(approve)--> ApprovedByReviewer
//!     CheckedByContributor --review_criterion(reject)---> RejectedByReviewer
//!     Approved/Rejected   --review_criterion(...)-------> Approved/Rejected
//! (any) --clear_submission--> (no submission)
//! ```
//!
//! The submission keeps its own copy of the criteria, so calling
//! [`define_criteria`] again changes what the next submission is checked
//! against, but not a submission that already exists.

use soroban_sdk::{contractevent, Address, Env, String, Vec};

use crate::constants::MAX_CRITERIA_PER_MILESTONE;
use crate::errors::ContractError;
use crate::events::Events;
use crate::storage::Storage;
use crate::types::{AcceptanceCriteria, ChecklistSubmission, CriterionStatus};

/// Published when a contributor submits a milestone checklist.
#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChecklistSubmitted {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub submitted_at: u64,
}

/// Published each time a reviewer approves or rejects one criterion.
#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CriterionReviewed {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub criterion_idx: u32,
    pub approved: bool,
}

/// Set the acceptance criteria for one milestone, replacing any earlier list.
///
/// An empty list is accepted, but it is not the same as no checklist: a
/// contributor can still submit (with no evidence) and [`all_required_approved`]
/// stays `false` until a review is recorded.
///
/// # Auth
///
/// `owner` must authorize the call and must be the grant's owner.
///
/// # Errors
///
/// * [`ContractError::GrantNotFound`]: no grant with `grant_id`.
/// * [`ContractError::Unauthorized`]: `owner` is not the grant owner.
/// * [`ContractError::MilestoneIndexOutOfBounds`]: `milestone_idx` is not
///   below `grant.total_milestones`.
/// * [`ContractError::MaxCriteriaExceeded`]: more than
///   `MAX_CRITERIA_PER_MILESTONE` (20) criteria.
///
/// Emits the `criteria_defined` event with the criteria count.
pub fn define_criteria(
    env: &Env,
    owner: &Address,
    grant_id: u64,
    milestone_idx: u32,
    criteria: Vec<AcceptanceCriteria>,
) -> Result<(), ContractError> {
    owner.require_auth();

    let grant = Storage::get_grant(env, grant_id).ok_or(ContractError::GrantNotFound)?;
    if grant.owner != *owner {
        return Err(ContractError::Unauthorized);
    }
    if milestone_idx >= grant.total_milestones {
        return Err(ContractError::MilestoneIndexOutOfBounds);
    }

    if criteria.len() > MAX_CRITERIA_PER_MILESTONE {
        return Err(ContractError::MaxCriteriaExceeded);
    }

    Storage::set_milestone_checklist(env, grant_id, milestone_idx, &criteria);
    Events::emit_criteria_defined(env, grant_id, milestone_idx, criteria.len() as u32);
    Ok(())
}

/// Submit a milestone's checklist for review.
///
/// `evidence_urls[i]` is the evidence for criterion `i`; `None` means no
/// evidence. Every criterion starts as `CheckedByContributor`, and
/// `all_required_met` starts as `false`, even if no criterion is required.
///
/// # Auth
///
/// `contributor` must authorize the call and must be the grant owner, the
/// address that submits milestones for the grant.
///
/// # Errors
///
/// * [`ContractError::GrantNotFound`]: no grant with `grant_id`.
/// * [`ContractError::Unauthorized`]: `contributor` is not the grant owner.
/// * [`ContractError::ChecklistNotFound`]: no criteria defined for this milestone.
/// * [`ContractError::InvalidInput`]: `evidence_urls` length differs from
///   the number of criteria.
/// * [`ContractError::ChecklistAlreadySubmitted`]: a submission already
///   exists; it must be cleared by a milestone resubmission first.
///
/// Publishes [`ChecklistSubmitted`].
pub fn submit_checklist(
    env: &Env,
    contributor: &Address,
    grant_id: u64,
    milestone_idx: u32,
    evidence_urls: Vec<Option<String>>,
) -> Result<(), ContractError> {
    contributor.require_auth();

    let grant = Storage::get_grant(env, grant_id).ok_or(ContractError::GrantNotFound)?;
    if grant.owner != *contributor {
        return Err(ContractError::Unauthorized);
    }

    let criteria = Storage::get_milestone_checklist(env, grant_id, milestone_idx)
        .ok_or(ContractError::ChecklistNotFound)?;

    if evidence_urls.len() != criteria.len() {
        return Err(ContractError::InvalidInput);
    }

    if Storage::get_checklist_submission(env, grant_id, milestone_idx).is_some() {
        return Err(ContractError::ChecklistAlreadySubmitted);
    }

    let mut statuses: Vec<CriterionStatus> = Vec::new(env);
    for _ in 0..criteria.len() {
        statuses.push_back(CriterionStatus::CheckedByContributor);
    }

    let submission = ChecklistSubmission {
        grant_id,
        milestone_idx,
        criteria,
        statuses,
        evidence_urls,
        submitted_at: env.ledger().timestamp(),
        all_required_met: false,
    };

    Storage::set_checklist_submission(env, &submission);

    ChecklistSubmitted {
        grant_id,
        milestone_idx,
        submitted_at: submission.submitted_at,
    }
    .publish(env);

    Ok(())
}

/// Approve (`approve = true`) or reject one criterion of a submitted checklist.
///
/// Overwrites any earlier status of that criterion, then recomputes
/// `all_required_met`: `true` only when every criterion with
/// `is_required = true` is `ApprovedByReviewer`. Optional criteria never
/// affect it.
///
/// # Auth
///
/// `reviewer` must authorize the call and must be in the grant's reviewer list.
///
/// # Errors
///
/// * [`ContractError::GrantNotFound`]: no grant with `grant_id`.
/// * [`ContractError::Unauthorized`]: `reviewer` is not a grant reviewer.
/// * [`ContractError::ChecklistNotFound`]: nothing submitted for this milestone.
/// * [`ContractError::CriterionNotFound`]: `criterion_idx` is out of range.
///
/// Publishes [`CriterionReviewed`].
pub fn review_criterion(
    env: &Env,
    reviewer: &Address,
    grant_id: u64,
    milestone_idx: u32,
    criterion_idx: u32,
    approve: bool,
) -> Result<(), ContractError> {
    reviewer.require_auth();

    let grant = Storage::get_grant(env, grant_id).ok_or(ContractError::GrantNotFound)?;
    if !grant.reviewers.contains(reviewer.clone()) {
        return Err(ContractError::Unauthorized);
    }

    let mut submission = Storage::get_checklist_submission(env, grant_id, milestone_idx)
        .ok_or(ContractError::ChecklistNotFound)?;

    if criterion_idx >= submission.criteria.len() {
        return Err(ContractError::CriterionNotFound);
    }

    let new_status = if approve {
        CriterionStatus::ApprovedByReviewer
    } else {
        CriterionStatus::RejectedByReviewer
    };
    submission.statuses.set(criterion_idx, new_status);

    let mut all_required_met = true;
    for i in 0..submission.criteria.len() {
        let criterion = submission.criteria.get(i).unwrap();
        if criterion.is_required {
            let status = submission.statuses.get(i).unwrap();
            if status != CriterionStatus::ApprovedByReviewer {
                all_required_met = false;
                break;
            }
        }
    }
    submission.all_required_met = all_required_met;

    Storage::set_checklist_submission(env, &submission);

    CriterionReviewed {
        grant_id,
        milestone_idx,
        criterion_idx,
        approved: approve,
    }
    .publish(env);

    Ok(())
}

/// Drop a milestone's checklist submission so the next submission is reviewed
/// from scratch (Issue #898).
///
/// Removes the submission and all its review statuses. The criteria defined
/// with [`define_criteria`] are kept. A no-op if nothing was submitted.
///
/// # Auth
///
/// None. This is an internal hook, called by the milestone submit path
/// when a rejected milestone is resubmitted. It is not a contract entry point.
pub fn clear_submission(env: &Env, grant_id: u64, milestone_idx: u32) {
    Storage::remove_checklist_submission(env, grant_id, milestone_idx);
}

/// Whether every required criterion of the milestone's submitted checklist
/// is approved.
///
/// Returns the stored `all_required_met` flag, so it is `false` when nothing
/// has been submitted (including after [`clear_submission`]) or before the
/// first review. Read-only.
pub fn all_required_approved(env: &Env, grant_id: u64, milestone_idx: u32) -> bool {
    Storage::get_checklist_submission(env, grant_id, milestone_idx)
        .map(|s| s.all_required_met)
        .unwrap_or(false)
}

/// The milestone's current checklist submission, if any. Read-only.
pub fn get_checklist(env: &Env, grant_id: u64, milestone_idx: u32) -> Option<ChecklistSubmission> {
    Storage::get_checklist_submission(env, grant_id, milestone_idx)
}

/// Status of one criterion in the current submission. `None` if nothing is
/// submitted or `criterion_idx` is out of range. Read-only.
pub fn get_criterion_status(
    env: &Env,
    grant_id: u64,
    milestone_idx: u32,
    criterion_idx: u32,
) -> Option<CriterionStatus> {
    let submission = Storage::get_checklist_submission(env, grant_id, milestone_idx)?;
    submission.statuses.get(criterion_idx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StellarGrantsContract;
    use soroban_sdk::testutils::{Address as _, Events};
    use soroban_sdk::Env;

    fn setup_grant(env: &Env, owner: &Address, reviewer: &Address) -> u64 {
        Storage::set_global_admin(env, owner);
        crate::escrow::open(env, 1, owner, &Address::generate(env)).unwrap();
        let reviewers: Vec<Address> = {
            let mut v = Vec::new(env);
            v.push_back(reviewer.clone());
            v
        };
        let grant = crate::types::Grant {
            id: 1,
            owner: owner.clone(),
            title: soroban_sdk::String::from_str(env, "test"),
            description: soroban_sdk::String::from_str(env, "desc"),
            token: Address::generate(env),
            status: crate::types::GrantStatus::Active,
            total_amount: 100_000,
            milestone_amount: 10_000,
            reviewers,
            total_milestones: 3,
            milestones_paid_out: 0,
            escrow_balance: 0,
            funders: soroban_sdk::Vec::new(env),
            reason: None,
            timestamp: env.ledger().timestamp(),
            require_compliance: None,
        };
        Storage::set_grant(env, 1, &grant);
        1
    }

    #[test]
    fn test_define_criteria() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(StellarGrantsContract, ());
        let owner = Address::generate(&env);
        let reviewer = Address::generate(&env);

        env.as_contract(&contract_id, || {
            setup_grant(&env, &owner, &reviewer);
        });

        let mut criteria: Vec<AcceptanceCriteria> = Vec::new(&env);
        criteria.push_back(AcceptanceCriteria {
            idx: 0,
            description: soroban_sdk::String::from_str(&env, "Code compiles"),
            is_required: true,
        });

        let result = env.as_contract(&contract_id, || {
            define_criteria(&env, &owner, 1, 0, criteria.clone())
        });
        assert!(result.is_ok());

        let stored = env.as_contract(&contract_id, || {
            Storage::get_milestone_checklist(&env, 1, 0).unwrap()
        });
        assert_eq!(stored.len(), 1);
        assert_eq!(
            stored.get(0).unwrap().description,
            soroban_sdk::String::from_str(&env, "Code compiles")
        );
    }

    #[test]
    fn test_submit_and_review_required_approved() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(StellarGrantsContract, ());
        let owner = Address::generate(&env);
        let reviewer = Address::generate(&env);

        env.as_contract(&contract_id, || {
            setup_grant(&env, &owner, &reviewer);
        });

        let mut criteria: Vec<AcceptanceCriteria> = Vec::new(&env);
        criteria.push_back(AcceptanceCriteria {
            idx: 0,
            description: soroban_sdk::String::from_str(&env, "Code compiles"),
            is_required: true,
        });
        env.as_contract(&contract_id, || {
            define_criteria(&env, &owner, 1, 0, criteria).unwrap();
        });

        let mut evidence: Vec<Option<String>> = Vec::new(&env);
        evidence.push_back(Some(soroban_sdk::String::from_str(
            &env,
            "https://example.com",
        )));
        env.as_contract(&contract_id, || {
            submit_checklist(&env, &owner, 1, 0, evidence).unwrap();
        });

        assert!(!env.as_contract(&contract_id, || all_required_approved(&env, 1, 0)));

        env.as_contract(&contract_id, || {
            review_criterion(&env, &reviewer, 1, 0, 0, true).unwrap();
        });
        assert!(env.as_contract(&contract_id, || all_required_approved(&env, 1, 0)));
    }

    #[test]
    fn test_required_rejected_blocks_approval() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(StellarGrantsContract, ());
        let owner = Address::generate(&env);
        let reviewer = Address::generate(&env);

        env.as_contract(&contract_id, || {
            setup_grant(&env, &owner, &reviewer);
        });

        let mut criteria: Vec<AcceptanceCriteria> = Vec::new(&env);
        criteria.push_back(AcceptanceCriteria {
            idx: 0,
            description: soroban_sdk::String::from_str(&env, "Must pass"),
            is_required: true,
        });
        env.as_contract(&contract_id, || {
            define_criteria(&env, &owner, 1, 0, criteria).unwrap();
        });

        let mut evidence: Vec<Option<String>> = Vec::new(&env);
        evidence.push_back(Some(soroban_sdk::String::from_str(&env, "proof")));
        env.as_contract(&contract_id, || {
            submit_checklist(&env, &owner, 1, 0, evidence).unwrap();
            review_criterion(&env, &reviewer, 1, 0, 0, false).unwrap();
        });

        assert!(!env.as_contract(&contract_id, || all_required_approved(&env, 1, 0)));
    }

    #[test]
    fn test_optional_rejected_does_not_block() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(StellarGrantsContract, ());
        let owner = Address::generate(&env);
        let reviewer = Address::generate(&env);

        env.as_contract(&contract_id, || {
            setup_grant(&env, &owner, &reviewer);
        });

        let mut criteria: Vec<AcceptanceCriteria> = Vec::new(&env);
        criteria.push_back(AcceptanceCriteria {
            idx: 0,
            description: soroban_sdk::String::from_str(&env, "Nice to have"),
            is_required: false,
        });
        env.as_contract(&contract_id, || {
            define_criteria(&env, &owner, 1, 0, criteria).unwrap();
        });

        let mut evidence: Vec<Option<String>> = Vec::new(&env);
        evidence.push_back(Some(soroban_sdk::String::from_str(&env, "proof")));
        env.as_contract(&contract_id, || {
            submit_checklist(&env, &owner, 1, 0, evidence).unwrap();
            review_criterion(&env, &reviewer, 1, 0, 0, false).unwrap();
        });

        assert!(env.as_contract(&contract_id, || all_required_approved(&env, 1, 0)));
    }

    #[test]
    fn test_max_criteria_limit() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(StellarGrantsContract, ());
        let owner = Address::generate(&env);
        let reviewer = Address::generate(&env);

        env.as_contract(&contract_id, || {
            setup_grant(&env, &owner, &reviewer);
        });

        let mut criteria: Vec<AcceptanceCriteria> = Vec::new(&env);
        for i in 0..MAX_CRITERIA_PER_MILESTONE + 1 {
            criteria.push_back(AcceptanceCriteria {
                idx: i,
                description: soroban_sdk::String::from_str(&env, "criterion"),
                is_required: false,
            });
        }
        let result = env.as_contract(&contract_id, || {
            define_criteria(&env, &owner, 1, 0, criteria)
        });
        assert_eq!(result, Err(ContractError::MaxCriteriaExceeded));
    }

    #[test]
    fn test_define_criteria_emits_event() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(StellarGrantsContract, ());
        let owner = Address::generate(&env);
        let reviewer = Address::generate(&env);

        env.as_contract(&contract_id, || {
            setup_grant(&env, &owner, &reviewer);
        });

        let mut criteria: Vec<AcceptanceCriteria> = Vec::new(&env);
        criteria.push_back(AcceptanceCriteria {
            idx: 0,
            description: soroban_sdk::String::from_str(&env, "Code compiles"),
            is_required: true,
        });

        env.as_contract(&contract_id, || {
            define_criteria(&env, &owner, 1, 0, criteria.clone()).unwrap();
        });

        // Verify the event was emitted
        let events = env.events().all();
        assert!(
            !events.events().is_empty(),
            "At least one event should be emitted"
        );
    }

    // Issue #898
    #[test]
    fn test_resubmission_after_rejection_clears_checklist_approval() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(StellarGrantsContract, ());
        let owner = Address::generate(&env);
        let reviewer = Address::generate(&env);

        let evidence = || {
            let mut e: Vec<Option<String>> = Vec::new(&env);
            e.push_back(Some(soroban_sdk::String::from_str(&env, "proof")));
            e
        };

        env.as_contract(&contract_id, || {
            setup_grant(&env, &owner, &reviewer);

            let mut criteria: Vec<AcceptanceCriteria> = Vec::new(&env);
            criteria.push_back(AcceptanceCriteria {
                idx: 0,
                description: soroban_sdk::String::from_str(&env, "Code compiles"),
                is_required: true,
            });
            define_criteria(&env, &owner, 1, 0, criteria).unwrap();
        });
        env.as_contract(&contract_id, || {
            submit_checklist(&env, &owner, 1, 0, evidence()).unwrap();
        });
        env.as_contract(&contract_id, || {
            review_criterion(&env, &reviewer, 1, 0, 0, true).unwrap();
            assert!(all_required_approved(&env, 1, 0));
        });
        env.as_contract(&contract_id, || {
            // Reviewers reject the milestone despite the passing checklist.
            let mut milestone = crate::types::Milestone {
                idx: 0,
                description: soroban_sdk::String::from_str(&env, "M1"),
                amount: 10_000,
                state: crate::types::MilestoneState::Rejected,
                votes: soroban_sdk::Map::new(&env),
                approvals: 0,
                rejections: 1,
                reasons: soroban_sdk::Map::new(&env),
                status_updated_at: 0,
                proof_url: None,
                submission_timestamp: 0,
                deadline: None,
                reviewer_count_snapshot: 1,
                reviewer_list_snapshot: Vec::new(&env),
            };
            milestone.reviewer_list_snapshot.push_back(reviewer.clone());
            Storage::set_milestone(&env, 1, 0, &milestone);
        });
        env.as_contract(&contract_id, || {
            // Contributor resubmits different work.
            let grant = Storage::get_grant(&env, 1).unwrap();
            crate::apply_milestone_submission(
                &env,
                1,
                &grant,
                0,
                soroban_sdk::String::from_str(&env, "M1 v2"),
                soroban_sdk::String::from_str(&env, "https://example.com/v2"),
                &owner,
            )
            .unwrap();

            // The stale approval must not carry over.
            assert!(!all_required_approved(&env, 1, 0));
            assert!(get_checklist(&env, 1, 0).is_none());

            // A fresh checklist submission is accepted and needs a fresh review.
            submit_checklist(&env, &owner, 1, 0, evidence()).unwrap();
            assert!(!all_required_approved(&env, 1, 0));
        });
        env.as_contract(&contract_id, || {
            review_criterion(&env, &reviewer, 1, 0, 0, true).unwrap();
            assert!(all_required_approved(&env, 1, 0));
        });
    }

    // ── Documented behaviour (Issue #1536) ─────────────────────────────────

    fn criteria(env: &Env, required: &[bool]) -> Vec<AcceptanceCriteria> {
        let mut v = Vec::new(env);
        for (i, r) in required.iter().enumerate() {
            v.push_back(AcceptanceCriteria {
                idx: i as u32,
                description: soroban_sdk::String::from_str(env, "c"),
                is_required: *r,
            });
        }
        v
    }

    fn evidence(env: &Env, n: u32) -> Vec<Option<String>> {
        let mut v = Vec::new(env);
        for _ in 0..n {
            v.push_back(None);
        }
        v
    }

    #[test]
    fn test_submit_errors() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(StellarGrantsContract, ());
        let owner = Address::generate(&env);
        let reviewer = Address::generate(&env);
        env.as_contract(&contract_id, || {
            setup_grant(&env, &owner, &reviewer);
        });

        // No criteria defined yet.
        let r = env.as_contract(&contract_id, || {
            submit_checklist(&env, &owner, 1, 0, evidence(&env, 1))
        });
        assert_eq!(r, Err(ContractError::ChecklistNotFound));

        env.as_contract(&contract_id, || {
            define_criteria(&env, &owner, 1, 0, criteria(&env, &[true, false])).unwrap();
        });
        // Evidence length must match the criteria count.
        let r = env.as_contract(&contract_id, || {
            submit_checklist(&env, &owner, 1, 0, evidence(&env, 1))
        });
        assert_eq!(r, Err(ContractError::InvalidInput));
        // Only the grant owner submits.
        let r = env.as_contract(&contract_id, || {
            submit_checklist(&env, &reviewer, 1, 0, evidence(&env, 2))
        });
        assert_eq!(r, Err(ContractError::Unauthorized));

        env.as_contract(&contract_id, || {
            submit_checklist(&env, &owner, 1, 0, evidence(&env, 2)).unwrap();
        });
        let r = env.as_contract(&contract_id, || {
            submit_checklist(&env, &owner, 1, 0, evidence(&env, 2))
        });
        assert_eq!(r, Err(ContractError::ChecklistAlreadySubmitted));
    }

    #[test]
    fn test_review_errors() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(StellarGrantsContract, ());
        let owner = Address::generate(&env);
        let reviewer = Address::generate(&env);
        env.as_contract(&contract_id, || {
            setup_grant(&env, &owner, &reviewer);
        });
        env.as_contract(&contract_id, || {
            define_criteria(&env, &owner, 1, 0, criteria(&env, &[true])).unwrap();
        });

        let r = env.as_contract(&contract_id, || {
            review_criterion(&env, &reviewer, 1, 0, 0, true)
        });
        assert_eq!(r, Err(ContractError::ChecklistNotFound));

        env.as_contract(&contract_id, || {
            submit_checklist(&env, &owner, 1, 0, evidence(&env, 1)).unwrap();
        });
        let r = env.as_contract(&contract_id, || {
            review_criterion(&env, &reviewer, 1, 0, 1, true)
        });
        assert_eq!(r, Err(ContractError::CriterionNotFound));
        let r = env.as_contract(&contract_id, || {
            review_criterion(&env, &owner, 1, 0, 0, true)
        });
        assert_eq!(r, Err(ContractError::Unauthorized));
    }

    #[test]
    fn test_later_review_overwrites_and_optional_only_needs_a_review() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(StellarGrantsContract, ());
        let owner = Address::generate(&env);
        let reviewer = Address::generate(&env);
        env.as_contract(&contract_id, || {
            setup_grant(&env, &owner, &reviewer);
        });
        env.as_contract(&contract_id, || {
            define_criteria(&env, &owner, 1, 0, criteria(&env, &[false])).unwrap();
        });
        env.as_contract(&contract_id, || {
            submit_checklist(&env, &owner, 1, 0, evidence(&env, 1)).unwrap();
            // No required criteria, but the flag starts false until a review.
            assert!(!all_required_approved(&env, 1, 0));
            assert_eq!(
                get_criterion_status(&env, 1, 0, 0),
                Some(CriterionStatus::CheckedByContributor)
            );
        });
        env.as_contract(&contract_id, || {
            review_criterion(&env, &reviewer, 1, 0, 0, false).unwrap();
            assert!(all_required_approved(&env, 1, 0));
        });
        env.as_contract(&contract_id, || {
            review_criterion(&env, &reviewer, 1, 0, 0, true).unwrap();
            assert_eq!(
                get_criterion_status(&env, 1, 0, 0),
                Some(CriterionStatus::ApprovedByReviewer)
            );
            assert_eq!(get_criterion_status(&env, 1, 0, 1), None);
        });
    }

    #[test]
    fn test_redefine_keeps_existing_submission_and_clear_keeps_criteria() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(StellarGrantsContract, ());
        let owner = Address::generate(&env);
        let reviewer = Address::generate(&env);
        env.as_contract(&contract_id, || {
            setup_grant(&env, &owner, &reviewer);
            // Clearing with nothing submitted is a no-op.
            clear_submission(&env, 1, 0);
        });
        env.as_contract(&contract_id, || {
            define_criteria(&env, &owner, 1, 0, criteria(&env, &[true])).unwrap();
        });
        env.as_contract(&contract_id, || {
            submit_checklist(&env, &owner, 1, 0, evidence(&env, 1)).unwrap();
        });
        env.as_contract(&contract_id, || {
            define_criteria(&env, &owner, 1, 0, criteria(&env, &[true, true])).unwrap();
        });
        env.as_contract(&contract_id, || {
            assert_eq!(get_checklist(&env, 1, 0).unwrap().criteria.len(), 1);
            clear_submission(&env, 1, 0);
            assert!(get_checklist(&env, 1, 0).is_none());
            assert_eq!(
                Storage::get_milestone_checklist(&env, 1, 0).unwrap().len(),
                2
            );
        });
    }
}
