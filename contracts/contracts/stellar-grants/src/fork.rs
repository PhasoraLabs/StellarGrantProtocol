//! Grant forking and lineage tracking.
//!
//! [`fork_grant`] creates a new grant from an existing one and stores a
//! [`ForkRecord`] that points from the fork back to its original grant. The
//! original keeps a list of its direct forks. Following fork records from a
//! grant back to a grant with no record gives its full ancestry.
//!
//! Two limits keep lineage bounded:
//!
//! * [`constants::MAX_FORK_DEPTH`]: a grant that is already that many forks
//!   deep cannot be forked again.
//! * [`constants::MAX_FORKS_PER_GRANT`]: the maximum number of direct forks of
//!   one grant.

use soroban_sdk::{Address, Env, Map, String, Vec};

use crate::constants;
use crate::errors::ContractError;
use crate::events::Events;
use crate::storage::Storage;
use crate::types::{ForkRecord, GrantStatus, Milestone, MilestoneState};

/// Fork `original_grant_id` into a new grant owned by `caller`.
///
/// The fork gets a new title, description, total amount and token, and keeps
/// the original's per-milestone amount and milestone count. When
/// `inherit_reviewers` is set it copies the original's reviewers; when
/// `inherit_milestones` is set it copies each stored milestone's description
/// as a fresh `Pending` milestone with no votes, proof or deadline.
///
/// Stores a [`ForkRecord`] listing the inherited and overridden fields, adds
/// the fork to the original's list of forks, emits a grant-forked event and
/// returns the new grant id. `"milestones"` is only listed as inherited when
/// at least one milestone was actually copied.
///
/// # Errors
///
/// * [`ContractError::GrantNotFound`] when the original does not exist.
/// * [`ContractError::InvalidState`] when the original is cancelled.
/// * [`ContractError::InvalidInput`] when the original's fork depth is already
///   [`constants::MAX_FORK_DEPTH`], or it already has
///   [`constants::MAX_FORKS_PER_GRANT`] forks.
/// * Any error from creating the new grant.
pub fn fork_grant(
    env: &Env,
    caller: &Address,
    original_grant_id: u64,
    new_title: String,
    new_description: String,
    new_total_amount: i128,
    new_token: &Address,
    inherit_reviewers: bool,
    inherit_milestones: bool,
) -> Result<u64, ContractError> {
    let original =
        Storage::get_grant(env, original_grant_id).ok_or(ContractError::GrantNotFound)?;

    if original.status == GrantStatus::Cancelled {
        return Err(ContractError::InvalidState);
    }

    let depth = fork_depth(env, original_grant_id);
    if depth >= constants::MAX_FORK_DEPTH {
        return Err(ContractError::InvalidInput);
    }

    let existing_children = Storage::get_fork_children(env, original_grant_id);
    if existing_children.len() >= constants::MAX_FORKS_PER_GRANT {
        return Err(ContractError::InvalidInput);
    }

    let reviewers = if inherit_reviewers {
        original.reviewers.clone()
    } else {
        Vec::new(env)
    };

    let new_grant_id = crate::internal_grant_create(
        env,
        caller,
        new_title,
        new_description,
        new_token,
        new_total_amount,
        original.milestone_amount,
        original.total_milestones,
        reviewers,
    )?;

    let mut inherited_fields = Vec::new(env);
    let mut overridden_fields = Vec::new(env);
    if inherit_reviewers {
        inherited_fields.push_back(String::from_str(env, "reviewers"));
    }
    if inherit_milestones {
        let mut copied_any = false;
        for idx in 0..original.total_milestones {
            if let Some(orig_milestone) = Storage::get_milestone(env, original_grant_id, idx) {
                let new_milestone = Milestone {
                    idx,
                    description: orig_milestone.description.clone(),
                    amount: original.milestone_amount,
                    state: MilestoneState::Pending,
                    votes: Map::new(env),
                    approvals: 0,
                    rejections: 0,
                    reasons: Map::new(env),
                    status_updated_at: 0,
                    proof_url: None,
                    submission_timestamp: 0,
                    deadline: None,
                    reviewer_count_snapshot: 0,
                    reviewer_list_snapshot: soroban_sdk::Vec::new(env),
                };
                Storage::set_milestone(env, new_grant_id, idx, &new_milestone);
                copied_any = true;
            }
        }
        if copied_any {
            inherited_fields.push_back(String::from_str(env, "milestones"));
        }
    }
    overridden_fields.push_back(String::from_str(env, "title"));
    overridden_fields.push_back(String::from_str(env, "description"));
    overridden_fields.push_back(String::from_str(env, "total_amount"));
    overridden_fields.push_back(String::from_str(env, "token"));

    let record = ForkRecord {
        original_grant_id,
        forked_grant_id: new_grant_id,
        forked_by: caller.clone(),
        forked_at: env.ledger().timestamp(),
        inherited_fields,
        overridden_fields,
    };

    Storage::set_fork_record(env, new_grant_id, &record);

    let mut children = existing_children;
    if !children.contains(new_grant_id) {
        children.push_back(new_grant_id);
        Storage::set_fork_children(env, original_grant_id, &children);
    }

    Events::emit_grant_forked(env, original_grant_id, new_grant_id);

    Ok(new_grant_id)
}

/// Return the fork record of `grant_id`, or `None` if it is not a fork.
pub fn get_fork_record(env: &Env, grant_id: u64) -> Option<ForkRecord> {
    Storage::get_fork_record(env, grant_id)
}

/// Return the ids of the direct forks of `original_grant_id`, oldest first.
///
/// Forks of those forks are not included.
pub fn get_forks(env: &Env, original_grant_id: u64) -> Vec<u64> {
    Storage::get_fork_children(env, original_grant_id)
}

/// Number of fork steps between `grant_id` and its root grant.
///
/// A grant that is not a fork has depth `0`, a fork of it has depth `1`, and so
/// on. Walks the fork records up to the root.
pub fn fork_depth(env: &Env, grant_id: u64) -> u32 {
    let mut depth = 0u32;
    let mut current = grant_id;
    loop {
        if let Some(record) = Storage::get_fork_record(env, current) {
            current = record.original_grant_id;
            depth += 1;
        } else {
            break;
        }
    }
    depth
}

/// True when `descendant_id` was forked, directly or through other forks,
/// from `ancestor_id`.
///
/// Walks the fork records from `descendant_id` up to its root. A grant is not
/// its own descendant: `is_descendant(env, id, id)` is `false`.
pub fn is_descendant(env: &Env, ancestor_id: u64, descendant_id: u64) -> bool {
    let mut current = descendant_id;
    loop {
        if let Some(record) = Storage::get_fork_record(env, current) {
            if record.original_grant_id == ancestor_id {
                return true;
            }
            current = record.original_grant_id;
        } else {
            return false;
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::constants::{MAX_FORKS_PER_GRANT, MAX_FORK_DEPTH};
    use crate::storage::Storage;
    use crate::types::{Grant, GrantStatus};
    use crate::StellarGrantsContract;
    use soroban_sdk::testutils::{Address as _, Ledger};
    use soroban_sdk::{vec, Address, Env, String};

    fn setup(env: &Env) -> Address {
        env.mock_all_auths();
        env.register(StellarGrantsContract, ())
    }

    fn setup_grant(env: &Env, id: u64, owner: &Address) {
        let grant = Grant {
            id,
            owner: owner.clone(),
            title: String::from_str(env, "Original Grant"),
            description: String::from_str(env, "Desc"),
            token: Address::generate(env),
            status: GrantStatus::Active,
            total_amount: 1000,
            milestone_amount: 100,
            reviewers: vec![env],
            total_milestones: 10,
            milestones_paid_out: 0,
            escrow_balance: 1000,
            funders: vec![env],
            reason: None,
            timestamp: env.ledger().timestamp(),
            require_compliance: None,
        };
        Storage::set_grant(env, id, &grant);
        // Keep the id counter past seeded grants so forks don't reuse their id.
        while Storage::get_grant_counter(env) < id {
            Storage::increment_grant_counter(env);
        }
    }

    fn setup_milestone(env: &Env, grant_id: u64, idx: u32, description: &str) {
        let milestone = Milestone {
            idx,
            description: String::from_str(env, description),
            amount: 100,
            state: MilestoneState::Approved,
            votes: Map::new(env),
            approvals: 1,
            rejections: 0,
            reasons: Map::new(env),
            status_updated_at: 0,
            proof_url: Some(String::from_str(env, "https://proof")),
            submission_timestamp: env.ledger().timestamp(),
            deadline: None,
            reviewer_count_snapshot: 1,
            reviewer_list_snapshot: soroban_sdk::Vec::new(env),
        };
        Storage::set_milestone(env, grant_id, idx, &milestone);
    }

    #[test]
    fn test_fork_grant_copies_milestone_data_when_inherited() {
        let env = Env::default();
        let contract_id = setup(&env);

        env.as_contract(&contract_id, || {
            let owner = Address::generate(&env);
            let caller = Address::generate(&env);
            let token = Address::generate(&env);
            setup_grant(&env, 1, &owner);
            setup_milestone(&env, 1, 0, "Design doc");
            setup_milestone(&env, 1, 1, "MVP implementation");

            let new_grant_id = fork_grant(
                &env,
                &caller,
                1,
                String::from_str(&env, "Forked Grant"),
                String::from_str(&env, "Forked Desc"),
                2000,
                &token,
                false,
                true,
            )
            .unwrap();

            let record = get_fork_record(&env, new_grant_id).unwrap();
            assert!(record
                .inherited_fields
                .contains(String::from_str(&env, "milestones")));

            let copied_0 = Storage::get_milestone(&env, new_grant_id, 0).unwrap();
            assert_eq!(copied_0.description, String::from_str(&env, "Design doc"));
            assert_eq!(copied_0.state, MilestoneState::Pending);
            assert_eq!(copied_0.approvals, 0);
            assert!(copied_0.proof_url.is_none());

            let copied_1 = Storage::get_milestone(&env, new_grant_id, 1).unwrap();
            assert_eq!(
                copied_1.description,
                String::from_str(&env, "MVP implementation")
            );
            assert_eq!(copied_1.state, MilestoneState::Pending);
        });
    }

    #[test]
    fn test_fork_grant_no_milestones_copied_does_not_claim_inherited() {
        let env = Env::default();
        let contract_id = setup(&env);

        env.as_contract(&contract_id, || {
            let owner = Address::generate(&env);
            let caller = Address::generate(&env);
            let token = Address::generate(&env);
            setup_grant(&env, 1, &owner);

            let new_grant_id = fork_grant(
                &env,
                &caller,
                1,
                String::from_str(&env, "Forked Grant"),
                String::from_str(&env, "Forked Desc"),
                2000,
                &token,
                false,
                true,
            )
            .unwrap();

            let record = get_fork_record(&env, new_grant_id).unwrap();
            assert!(!record
                .inherited_fields
                .contains(String::from_str(&env, "milestones")));
        });
    }

    #[test]
    fn test_fork_grant() {
        let env = Env::default();
        let contract_id = setup(&env);

        env.as_contract(&contract_id, || {
            let owner = Address::generate(&env);
            let caller = Address::generate(&env);
            let token = Address::generate(&env);
            setup_grant(&env, 1, &owner);

            let new_grant_id = fork_grant(
                &env,
                &caller,
                1,
                String::from_str(&env, "Forked Grant"),
                String::from_str(&env, "Forked Desc"),
                2000,
                &token,
                true,
                true,
            )
            .unwrap();

            let record = get_fork_record(&env, new_grant_id).unwrap();
            assert_eq!(record.original_grant_id, 1);
            assert_eq!(record.forked_by, caller);

            let children = get_forks(&env, 1);
            assert_eq!(children.len(), 1);
            assert_eq!(children.get(0).unwrap(), new_grant_id);

            assert_eq!(fork_depth(&env, new_grant_id), 1);
            assert!(is_descendant(&env, 1, new_grant_id));
        });
    }

    #[test]
    fn test_fork_depth_limit() {
        let env = Env::default();
        let contract_id = setup(&env);
        let owner = Address::generate(&env);
        let token = Address::generate(&env);

        env.as_contract(&contract_id, || setup_grant(&env, 1, &owner));

        // Each fork is its own invocation, so it gets its own frame (and its
        // own per-invocation resource limits).
        let fork = |parent: u64| {
            let caller = Address::generate(&env);
            env.as_contract(&contract_id, || {
                fork_grant(
                    &env,
                    &caller,
                    parent,
                    String::from_str(&env, "Fork"),
                    String::from_str(&env, "Desc"),
                    1000,
                    &token,
                    false,
                    false,
                )
            })
        };

        let mut current_id = 1;
        for _ in 0..MAX_FORK_DEPTH {
            current_id = fork(current_id).unwrap();
        }

        assert_eq!(fork(current_id), Err(ContractError::InvalidInput));
    }

    #[test]
    fn test_fork_grant_cap_per_grant() {
        let env = Env::default();
        let contract_id = setup(&env);

        env.as_contract(&contract_id, || {
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            setup_grant(&env, 1, &owner);

            // Pre-populate the fork-children list to the cap so the test
            // doesn't have to pay for MAX_FORKS_PER_GRANT real forks.
            let mut children: Vec<u64> = Vec::new(&env);
            for id in 0..MAX_FORKS_PER_GRANT {
                children.push_back(1000 + id as u64);
            }
            Storage::set_fork_children(&env, 1, &children);

            let caller = Address::generate(&env);
            let result = fork_grant(
                &env,
                &caller,
                1,
                String::from_str(&env, "Fork"),
                String::from_str(&env, "Desc"),
                1000,
                &token,
                false,
                false,
            );
            assert_eq!(result, Err(ContractError::InvalidInput));

            let children = get_forks(&env, 1);
            assert_eq!(children.len(), MAX_FORKS_PER_GRANT);
        });
    }

    #[test]
    fn test_fork_grant_allows_up_to_cap() {
        let env = Env::default();
        let contract_id = setup(&env);

        env.as_contract(&contract_id, || {
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            setup_grant(&env, 1, &owner);

            let mut children: Vec<u64> = Vec::new(&env);
            for id in 0..(MAX_FORKS_PER_GRANT - 1) {
                children.push_back(1000 + id as u64);
            }
            Storage::set_fork_children(&env, 1, &children);

            let caller = Address::generate(&env);
            let result = fork_grant(
                &env,
                &caller,
                1,
                String::from_str(&env, "Fork"),
                String::from_str(&env, "Desc"),
                1000,
                &token,
                false,
                false,
            );
            assert!(result.is_ok());

            let children = get_forks(&env, 1);
            assert_eq!(children.len(), MAX_FORKS_PER_GRANT);
        });
    }

    #[test]
    fn test_fork_multiple_children() {
        let env = Env::default();
        let contract_id = setup(&env);

        env.as_contract(&contract_id, || {
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            setup_grant(&env, 1, &owner);

            let caller1 = Address::generate(&env);
            let child1 = fork_grant(
                &env,
                &caller1,
                1,
                String::from_str(&env, "Fork 1"),
                String::from_str(&env, "Desc"),
                1000,
                &token,
                false,
                false,
            )
            .unwrap();

            let caller2 = Address::generate(&env);
            let child2 = fork_grant(
                &env,
                &caller2,
                1,
                String::from_str(&env, "Fork 2"),
                String::from_str(&env, "Desc"),
                1000,
                &token,
                false,
                false,
            )
            .unwrap();

            let children = get_forks(&env, 1);
            assert_eq!(children.len(), 2);
            assert_eq!(children.get(0).unwrap(), child1);
            assert_eq!(children.get(1).unwrap(), child2);
        });
    }
}
