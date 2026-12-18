//! Grant renewal: roll a finished (or nearly finished) grant into a new one.
//!
//! A renewal is a one-per-grant proposal stored under the **original** grant's
//! id. It moves through a small state machine and, once activated, spawns a
//! brand-new grant that is linked back to the original.
//!
//! # Lifecycle
//!
//! ```text
//!                 propose_renewal
//!                        |
//!                        v
//!                    Proposed ----- decline_renewal ----> Declined
//!                        |                                   ^
//!        approve_renewal |                                   |
//!                        v                                   |
//!               ReviewerApproved ---- decline_renewal -------+
//!                        |
//!       activate_renewal |
//!                        v
//!                     Active  (new grant created, chain link written)
//! ```
//!
//! | Step | Function | Contract entrypoint | Who may call it |
//! |------|----------|---------------------|-----------------|
//! | Propose | [`propose_renewal`] | `renewal_propose` | the original grant's owner or one of its reviewers |
//! | Approve | [`approve_renewal`] | `renewal_approve` | a reviewer of the original grant |
//! | Activate | [`activate_renewal`] | `renewal_activate` | the original grant's owner |
//! | Decline | [`decline_renewal`] | `renewal_decline` | the original grant's owner |
//! | Read | [`get_proposal`] | `renewal_get_proposal` | anyone |
//! | Walk the chain | [`renewal_chain`] | `renewal_chain` | anyone |
//!
//! # Storage
//!
//! * `GrantKey::Renewal(original_grant_id)` holds the [`RenewalProposal`]. There
//!   is at most one per original grant; proposing again overwrites it.
//! * `GrantKey::RenewalHistory(new_grant_id)` maps a renewed grant back to the
//!   grant it replaced. It is written on activation.
//!
//! Both are persistent entries whose TTL is extended on every read and write.
//!
//! # Events
//!
//! Each transition publishes an event: `RenewalProposed`, `RenewalApproved`,
//! `RenewalActivated` and `RenewalDeclined`.
//!
//! # Known gaps
//!
//! These describe what the code does today, so integrators are not surprised:
//!
//! * `RenewalStatus::Expired` exists and is checked by [`decline_renewal`], but
//!   nothing in the contract ever sets it. An expired proposal stays `Proposed`
//!   and simply stops being approvable (see [`approve_renewal`]).
//! * `RenewalProposal::inherit_contributor` is stored and returned by
//!   [`get_proposal`] but is not read by [`activate_renewal`].
//! * A single reviewer approval is enough; there is no quorum.

use crate::events::Events;
use crate::storage::Storage;
use crate::types::{ContractError, GrantStatus, RenewalProposal, RenewalStatus};
use soroban_sdk::{Address, Env, String, Vec};

/// Opens a renewal proposal for an existing grant.
///
/// Stores a [`RenewalProposal`] in the `Proposed` state under
/// `original_grant_id`. The proposal records the terms of the grant that will
/// be created on activation; nothing is created or funded yet.
///
/// A grant is eligible when it is `Completed`, or when it is one milestone away
/// from completion (`milestones_paid_out >= total_milestones - 1`), so a renewal
/// can be lined up before the last payout lands.
///
/// The proposal expires `ttl_ledgers * 5` seconds after the current ledger
/// timestamp (the contract assumes 5 seconds per ledger). After that,
/// [`approve_renewal`] refuses it.
///
/// There is no check for an existing proposal: proposing again for the same
/// grant overwrites the previous one, whatever its status, and resets it to
/// `Proposed`. The terms are not validated here either; `new_total_amount` and
/// `new_num_milestones` are only checked when the renewal is activated.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `proposer` - Address proposing the renewal; must authorize the call and be
///   the grant's owner or one of its reviewers
/// * `original_grant_id` - ID of the grant being renewed
/// * `new_title` - Title for the renewed grant
/// * `new_description` - Description for the renewed grant
/// * `new_total_amount` - Total amount for the renewed grant, in the original
///   grant's token units
/// * `new_num_milestones` - Number of milestones for the renewed grant
/// * `inherit_reviewers` - If `true`, the renewed grant copies the original
///   grant's reviewer list; if `false` it starts with no reviewers
/// * `inherit_contributor` - Recorded on the proposal but not currently used
///   by [`activate_renewal`]
/// * `ttl_ledgers` - How long the proposal stays approvable, in ledgers
///
/// # Returns
/// `Ok(())` once the proposal is stored and `RenewalProposed` is published.
///
/// # Errors
/// * `ContractError::Unauthorized` - if `proposer` is neither the owner nor a
///   reviewer of the original grant
/// * `ContractError::InvalidState` - if the grant is neither `Completed` nor
///   within one milestone of completion
///
/// Panics with `ContractError::GrantNotFound` if `original_grant_id` does not
/// exist, and fails the host auth check if `proposer` has not authorized.
pub fn propose_renewal(
    env: &Env,
    proposer: &Address,
    original_grant_id: u64,
    new_title: String,
    new_description: String,
    new_total_amount: i128,
    new_num_milestones: u32,
    inherit_reviewers: bool,
    inherit_contributor: bool,
    ttl_ledgers: u32,
) -> Result<(), ContractError> {
    proposer.require_auth();

    let grant = Storage::get_grant_v(env, original_grant_id);

    if grant.owner != *proposer && !grant.reviewers.contains(proposer.clone()) {
        return Err(ContractError::Unauthorized);
    }

    if grant.status != GrantStatus::Completed
        && grant.milestones_paid_out < grant.total_milestones - 1
    {
        return Err(ContractError::InvalidState);
    }

    let proposal = RenewalProposal {
        original_grant_id,
        proposed_by: proposer.clone(),
        new_title,
        new_description,
        new_total_amount,
        new_num_milestones,
        inherit_reviewers,
        inherit_contributor,
        status: RenewalStatus::Proposed,
        reviewer_votes: 0,
        proposed_at: env.ledger().timestamp(),
        expires_at: env.ledger().timestamp() + (ttl_ledgers as u64 * 5),
        new_grant_id: None,
    };

    Storage::set_renewal_proposal(env, &proposal);
    Events::emit_renewal_proposed(
        env,
        original_grant_id,
        proposer.clone(),
        new_total_amount,
        new_num_milestones,
    );
    Ok(())
}

/// Records a reviewer's approval of a renewal proposal.
///
/// Moves the proposal from `Proposed` to `ReviewerApproved`, which is what
/// [`activate_renewal`] requires. One approval is enough: there is no quorum, so
/// `reviewer_votes` is `1` after the first approval and a second call fails
/// because the proposal is no longer `Proposed`.
///
/// The expiry check is inclusive of the deadline: a call at exactly
/// `expires_at` still succeeds, one second later fails. An expired proposal is
/// not marked `Expired`; it stays `Proposed` and cannot be approved.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `reviewer` - Address approving the renewal; must authorize the call and be
///   in the **original** grant's reviewer list
/// * `original_grant_id` - ID of the grant whose renewal is being approved
///
/// # Returns
/// The proposal's new status, always `RenewalStatus::ReviewerApproved` on
/// success. Publishes `RenewalApproved` with the vote count.
///
/// # Errors
/// * `ContractError::Unauthorized` - if `reviewer` is not a reviewer of the
///   original grant
/// * `ContractError::InvalidState` - if there is no proposal for the grant, the
///   proposal is not in the `Proposed` state, or it has expired
/// * `ContractError::InvalidInput` - if the vote counter would overflow
///
/// Panics with `ContractError::GrantNotFound` if `original_grant_id` does not
/// exist.
pub fn approve_renewal(
    env: &Env,
    reviewer: &Address,
    original_grant_id: u64,
) -> Result<RenewalStatus, ContractError> {
    reviewer.require_auth();

    let grant = Storage::get_grant_v(env, original_grant_id);
    if !grant.reviewers.contains(reviewer.clone()) {
        return Err(ContractError::Unauthorized);
    }

    let mut proposal =
        Storage::get_renewal_proposal(env, original_grant_id).ok_or(ContractError::InvalidState)?;

    if proposal.status != RenewalStatus::Proposed {
        return Err(ContractError::InvalidState);
    }

    if env.ledger().timestamp() > proposal.expires_at {
        return Err(ContractError::InvalidState);
    }

    proposal.reviewer_votes = proposal
        .reviewer_votes
        .checked_add(1)
        .ok_or(ContractError::InvalidInput)?;
    proposal.status = RenewalStatus::ReviewerApproved;
    Storage::set_renewal_proposal(env, &proposal);
    Events::emit_renewal_approved(
        env,
        original_grant_id,
        reviewer.clone(),
        proposal.reviewer_votes,
    );
    Ok(proposal.status)
}

/// Turns an approved renewal into a new grant.
///
/// Creates the renewed grant through the same path as a normal grant creation
/// (`internal_grant_create`), so all of its validation applies, then marks the
/// proposal `Active` and records the link between the two grants.
///
/// The new grant:
/// * is owned by `owner` and uses the **original grant's token**;
/// * takes its title, description and total from the proposal;
/// * has `milestone_amount = new_total_amount / new_num_milestones`, with
///   integer division, so any remainder is not allocated to a milestone;
/// * copies the original reviewers when `inherit_reviewers` was set, otherwise
///   starts with none. Inherited reviewers are re-checked against the reviewer
///   whitelist, so a reviewer removed since the original grant blocks activation.
///
/// Activation does not check the proposal's expiry: an approved proposal can be
/// activated after `expires_at`. It also does not move any funds; the new grant
/// starts with an empty escrow.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `owner` - Owner of the original grant; must authorize the call and becomes
///   the owner of the new grant
/// * `original_grant_id` - ID of the grant being renewed
///
/// # Returns
/// The ID of the newly created grant. Also writes
/// `RenewalHistory(new_grant_id) = original_grant_id` and publishes
/// `RenewalActivated`.
///
/// # Errors
/// * `ContractError::InvalidState` - if there is no proposal, or it is not in
///   the `ReviewerApproved` state
/// * `ContractError::Unauthorized` - if `owner` does not own the original grant
/// * `ContractError::InvalidInput` - if `new_num_milestones` is `0`, exceeds the
///   protocol maximum, or the milestone amounts do not add up to the total
/// * `ContractError::ZeroAmount` - if the total or the derived milestone amount
///   is not positive
/// * `ContractError::AddressNotWhitelisted` - if an inherited reviewer is no
///   longer allowed
/// * `ContractError::ReviewerLimitExceeded` - if the inherited reviewer list is
///   over the protocol limit
///
/// Panics with `ContractError::GrantNotFound` if the original grant does not
/// exist.
pub fn activate_renewal(
    env: &Env,
    owner: &Address,
    original_grant_id: u64,
) -> Result<u64, ContractError> {
    owner.require_auth();

    let mut proposal =
        Storage::get_renewal_proposal(env, original_grant_id).ok_or(ContractError::InvalidState)?;

    if proposal.status != RenewalStatus::ReviewerApproved {
        return Err(ContractError::InvalidState);
    }

    let original_grant = Storage::get_grant_v(env, original_grant_id);
    if original_grant.owner != *owner {
        return Err(ContractError::Unauthorized);
    }

    let reviewers = if proposal.inherit_reviewers {
        original_grant.reviewers.clone()
    } else {
        Vec::new(env)
    };

    let new_grant_id = crate::internal_grant_create(
        env,
        owner,
        proposal.new_title.clone(),
        proposal.new_description.clone(),
        &original_grant.token,
        proposal.new_total_amount,
        proposal
            .new_total_amount
            .checked_div(proposal.new_num_milestones as i128)
            .ok_or(ContractError::InvalidInput)?,
        proposal.new_num_milestones,
        reviewers,
    )?;

    proposal.status = RenewalStatus::Active;
    proposal.new_grant_id = Some(new_grant_id);
    Storage::set_renewal_proposal(env, &proposal);
    Storage::set_renewal_history(env, new_grant_id, original_grant_id);
    Events::emit_renewal_activated(env, original_grant_id, new_grant_id, owner.clone());

    Ok(new_grant_id)
}

/// Declines a renewal proposal.
///
/// Sets the proposal to `Declined` and publishes `RenewalDeclined`. Only the
/// original grant's owner may decline.
///
/// Declining is permitted from any state except `Declined` and `Expired`. That
/// includes `Active`: declining after activation flips the proposal's status but
/// does **not** undo the grant that activation created, and the chain link stays.
/// A declined proposal can be replaced by calling [`propose_renewal`] again.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `caller` - Address declining the proposal; must authorize the call and own
///   the original grant
/// * `original_grant_id` - ID of the grant whose renewal is being declined
///
/// # Returns
/// `Ok(())` once the proposal is marked `Declined`.
///
/// # Errors
/// * `ContractError::InvalidState` - if there is no proposal, or it is already
///   `Declined` or `Expired`
/// * `ContractError::Unauthorized` - if `caller` does not own the original grant
///
/// Panics with `ContractError::GrantNotFound` if the original grant does not
/// exist.
pub fn decline_renewal(
    env: &Env,
    caller: &Address,
    original_grant_id: u64,
) -> Result<(), ContractError> {
    caller.require_auth();

    let mut proposal =
        Storage::get_renewal_proposal(env, original_grant_id).ok_or(ContractError::InvalidState)?;

    if proposal.status == RenewalStatus::Declined || proposal.status == RenewalStatus::Expired {
        return Err(ContractError::InvalidState);
    }

    let grant = Storage::get_grant_v(env, original_grant_id);
    if grant.owner != *caller {
        return Err(ContractError::Unauthorized);
    }

    proposal.status = RenewalStatus::Declined;
    Storage::set_renewal_proposal(env, &proposal);
    Events::emit_renewal_declined(env, original_grant_id, caller.clone());
    Ok(())
}

/// Reads the renewal proposal for a grant.
///
/// Read-only apart from extending the entry's TTL, and requires no
/// authorization. Use it to inspect the terms, the current [`RenewalStatus`],
/// the vote count, `expires_at`, and, once activated, `new_grant_id`.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `original_grant_id` - ID of the grant that was proposed for renewal
///
/// # Returns
/// `Some(RenewalProposal)` if a proposal exists for the grant, `None` otherwise.
///
/// # Errors
/// None. A grant with no proposal, or a grant that does not exist, returns
/// `None`.
pub fn get_proposal(env: &Env, original_grant_id: u64) -> Option<RenewalProposal> {
    Storage::get_renewal_proposal(env, original_grant_id)
}

/// Lists a grant and every grant renewed from it, oldest first.
///
/// Starts at `original_grant_id` and repeatedly follows `new_grant_id` from each
/// grant's renewal proposal, stopping at the first grant that has no proposal or
/// whose proposal has not been activated. The result therefore always begins with
/// `original_grant_id` itself.
///
/// The walk only goes forward. Passing a renewed grant returns that grant and its
/// own successors, not its ancestors; use `GrantKey::RenewalHistory` to look one
/// step back. Requires no authorization.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `original_grant_id` - ID of the grant to start the chain from
///
/// # Returns
/// A vector `[original_grant_id, renewal_1, renewal_2, ...]`. For a grant that
/// was never renewed, or does not exist, this is just `[original_grant_id]`.
///
/// # Errors
/// None.
pub fn renewal_chain(env: &Env, original_grant_id: u64) -> soroban_sdk::Vec<u64> {
    let mut chain = soroban_sdk::Vec::new(env);
    chain.push_back(original_grant_id);

    let mut current_id = original_grant_id;
    while let Some(proposal) = Storage::get_renewal_proposal(env, current_id) {
        if let Some(new_id) = proposal.new_grant_id {
            chain.push_back(new_id);
            current_id = new_id;
        } else {
            break;
        }
    }

    chain
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Grant, GrantStatus, WhitelistMode, WhitelistScope};
    use crate::StellarGrantsContract;
    use soroban_sdk::testutils::{Address as _, Ledger};
    use soroban_sdk::{Address, Env};

    struct Ctx {
        env: Env,
        cid: Address,
        owner: Address,
        reviewer: Address,
    }

    fn make_grant(env: &Env, owner: &Address, reviewer: &Address, completed: bool) -> Grant {
        let mut reviewers = Vec::new(env);
        reviewers.push_back(reviewer.clone());
        Grant {
            id: 1,
            owner: owner.clone(),
            title: String::from_str(env, "Orig"),
            description: String::from_str(env, "Orig desc"),
            token: Address::generate(env),
            status: if completed {
                GrantStatus::Completed
            } else {
                GrantStatus::Active
            },
            total_amount: 1_000,
            milestone_amount: 500,
            reviewers,
            total_milestones: 2,
            milestones_paid_out: if completed { 2 } else { 0 },
            escrow_balance: 0,
            funders: Vec::new(env),
            reason: None,
            timestamp: 0,
            require_compliance: None,
        }
    }

    fn setup(completed: bool) -> Ctx {
        let env = Env::default();
        env.mock_all_auths();
        let cid = env.register(StellarGrantsContract, ());
        let owner = Address::generate(&env);
        let reviewer = Address::generate(&env);
        env.as_contract(&cid, || {
            // Claim id 1 from the counter so the seeded original grant matches
            // what internal_grant_create would have produced.
            assert_eq!(Storage::increment_grant_counter(&env), 1);
            Storage::set_grant(&env, 1, &make_grant(&env, &owner, &reviewer, completed));
        });
        Ctx {
            env,
            cid,
            owner,
            reviewer,
        }
    }

    fn propose(
        ctx: &Ctx,
        proposer: &Address,
        inherit_reviewers: bool,
    ) -> Result<(), ContractError> {
        let env = &ctx.env;
        let proposer = proposer.clone();
        ctx.env.as_contract(&ctx.cid, || {
            propose_renewal(
                env,
                &proposer,
                1,
                String::from_str(env, "Renewed"),
                String::from_str(env, "Renewed desc"),
                1_000,
                2,
                inherit_reviewers,
                false,
                100,
            )
        })
    }

    fn approve(ctx: &Ctx, reviewer: &Address) -> Result<RenewalStatus, ContractError> {
        let env = &ctx.env;
        let reviewer = reviewer.clone();
        ctx.env
            .as_contract(&ctx.cid, || approve_renewal(env, &reviewer, 1))
    }

    fn activate(ctx: &Ctx, owner: &Address) -> Result<u64, ContractError> {
        let env = &ctx.env;
        let owner = owner.clone();
        ctx.env
            .as_contract(&ctx.cid, || activate_renewal(env, &owner, 1))
    }

    // ── happy path ─────────────────────────────────────────────────────────

    #[test]
    fn propose_approve_activate_creates_a_real_new_grant() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();
        assert_eq!(
            approve(&ctx, &ctx.reviewer).unwrap(),
            RenewalStatus::ReviewerApproved
        );

        let new_id = activate(&ctx, &ctx.owner).unwrap();
        assert_ne!(new_id, 1);

        ctx.env.as_contract(&ctx.cid, || {
            let new_grant = Storage::get_grant(&ctx.env, new_id).unwrap();
            assert_eq!(new_grant.owner, ctx.owner);
            assert_eq!(new_grant.total_amount, 1_000);
            assert_eq!(new_grant.status, GrantStatus::Active);

            let proposal = get_proposal(&ctx.env, 1).unwrap();
            assert_eq!(proposal.status, RenewalStatus::Active);
            assert_eq!(proposal.new_grant_id, Some(new_id));

            // renewal_chain links original -> new grant.
            let chain = renewal_chain(&ctx.env, 1);
            assert_eq!(chain.len(), 2);
            assert_eq!(chain.get(0).unwrap(), 1);
            assert_eq!(chain.get(1).unwrap(), new_id);
        });
    }

    // ── authorization guards ───────────────────────────────────────────────

    #[test]
    fn propose_renewal_rejects_unrelated_caller() {
        let ctx = setup(true);
        let stranger = Address::generate(&ctx.env);
        assert_eq!(
            propose(&ctx, &stranger, false),
            Err(ContractError::Unauthorized)
        );
    }

    #[test]
    fn propose_renewal_rejects_grant_not_near_completion() {
        // Active grant, 0 of 2 milestones paid out -> not eligible.
        let ctx = setup(false);
        assert_eq!(
            propose(&ctx, &ctx.owner, false),
            Err(ContractError::InvalidState)
        );
    }

    #[test]
    fn approve_renewal_rejects_non_reviewer() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();
        let stranger = Address::generate(&ctx.env);
        assert_eq!(approve(&ctx, &stranger), Err(ContractError::Unauthorized));
    }

    #[test]
    fn approve_renewal_rejects_expired_proposal() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();
        // ttl_ledgers = 100 -> expires_at = now + 500.
        ctx.env.ledger().set_timestamp(10_000);
        assert_eq!(
            approve(&ctx, &ctx.reviewer),
            Err(ContractError::InvalidState)
        );
    }

    #[test]
    fn decline_renewal_rejects_non_owner() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();
        let stranger = Address::generate(&ctx.env);
        let env = &ctx.env;
        let s = stranger.clone();
        let res = ctx
            .env
            .as_contract(&ctx.cid, || decline_renewal(env, &s, 1));
        assert_eq!(res, Err(ContractError::Unauthorized));

        let o = ctx.owner.clone();
        ctx.env
            .as_contract(&ctx.cid, || decline_renewal(env, &o, 1))
            .unwrap();
        ctx.env.as_contract(&ctx.cid, || {
            assert_eq!(
                get_proposal(&ctx.env, 1).unwrap().status,
                RenewalStatus::Declined
            );
        });
    }

    // ── inherit_reviewers vs. whitelist (issue #971) ───────────────────────

    #[test]
    fn activate_with_inherit_reviewers_rechecks_whitelist_and_rejects_removed_reviewer() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, true).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();

        // The original reviewer is no longer allowed under a now-restricted
        // GlobalReviewer scope; internal_grant_create must re-validate the
        // inherited reviewer list and refuse.
        ctx.env.as_contract(&ctx.cid, || {
            Storage::set_whitelist_mode(
                &ctx.env,
                &WhitelistScope::GlobalReviewer,
                WhitelistMode::Restricted,
            );
        });

        assert_eq!(
            activate(&ctx, &ctx.owner),
            Err(ContractError::AddressNotWhitelisted)
        );
    }

    #[test]
    fn activate_with_inherit_reviewers_succeeds_when_reviewer_still_whitelisted() {
        // Default GlobalReviewer mode is Open -> inherited reviewer passes.
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, true).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();

        let new_id = activate(&ctx, &ctx.owner).unwrap();
        ctx.env.as_contract(&ctx.cid, || {
            let new_grant = Storage::get_grant(&ctx.env, new_id).unwrap();
            assert_eq!(new_grant.reviewers.len(), 1);
            assert_eq!(new_grant.reviewers.get(0).unwrap(), ctx.reviewer);
        });
    }

    // ── storage TTL (#1574) ────────────────────────────────────────────────

    use crate::storage::helpers::{PERSISTENT_TTL_EXTEND_TO, PERSISTENT_TTL_THRESHOLD};
    use crate::storage::{DataKey, GrantKey};

    fn ttl(ctx: &Ctx, key: GrantKey) -> u32 {
        use soroban_sdk::testutils::storage::Persistent as _;
        ctx.env.as_contract(&ctx.cid, || {
            ctx.env.storage().persistent().get_ttl(&DataKey::Grant(key))
        })
    }

    fn setup_ttl() -> Ctx {
        let ctx = setup(true);
        ctx.env
            .ledger()
            .with_mut(|li| li.max_entry_ttl = PERSISTENT_TTL_EXTEND_TO * 2);
        propose(&ctx, &ctx.owner, false).unwrap();
        ctx
    }

    /// Advances the ledger until a freshly bumped entry is below the threshold.
    fn decay_ttl(ctx: &Ctx) {
        ctx.env.ledger().with_mut(|li| {
            li.sequence_number += PERSISTENT_TTL_EXTEND_TO - PERSISTENT_TTL_THRESHOLD / 2;
        });
        assert!(ttl(ctx, GrantKey::Renewal(1)) < PERSISTENT_TTL_THRESHOLD);
    }

    #[test]
    fn proposal_writes_and_reads_extend_ttl() {
        let ctx = setup_ttl();
        assert_eq!(ttl(&ctx, GrantKey::Renewal(1)), PERSISTENT_TTL_EXTEND_TO);

        decay_ttl(&ctx);
        approve(&ctx, &ctx.reviewer).unwrap();
        assert_eq!(ttl(&ctx, GrantKey::Renewal(1)), PERSISTENT_TTL_EXTEND_TO);

        decay_ttl(&ctx);
        ctx.env.as_contract(&ctx.cid, || {
            assert!(get_proposal(&ctx.env, 1).is_some());
        });
        assert_eq!(ttl(&ctx, GrantKey::Renewal(1)), PERSISTENT_TTL_EXTEND_TO);
    }

    #[test]
    fn renewal_history_and_chain_extend_ttl() {
        let ctx = setup_ttl();
        approve(&ctx, &ctx.reviewer).unwrap();
        let new_id = activate(&ctx, &ctx.owner).unwrap();
        assert_eq!(
            ttl(&ctx, GrantKey::RenewalHistory(new_id)),
            PERSISTENT_TTL_EXTEND_TO
        );

        decay_ttl(&ctx);
        assert!(ttl(&ctx, GrantKey::RenewalHistory(new_id)) < PERSISTENT_TTL_THRESHOLD);
        ctx.env.as_contract(&ctx.cid, || {
            assert_eq!(renewal_chain(&ctx.env, 1).len(), 2);
            assert_eq!(Storage::get_renewal_history(&ctx.env, new_id), Some(1));
        });
        assert_eq!(ttl(&ctx, GrantKey::Renewal(1)), PERSISTENT_TTL_EXTEND_TO);
        assert_eq!(
            ttl(&ctx, GrantKey::RenewalHistory(new_id)),
            PERSISTENT_TTL_EXTEND_TO
        );
    }

    #[test]
    fn reading_missing_renewal_entries_returns_none() {
        let ctx = setup(true);
        ctx.env.as_contract(&ctx.cid, || {
            assert!(get_proposal(&ctx.env, 1).is_none());
            assert_eq!(Storage::get_renewal_history(&ctx.env, 1), None);
        });
    }

    // ── documented behaviour (#1543) ───────────────────────────────────────
    //
    // Each test pins a claim made in the rustdoc above, so the docs cannot drift
    // from the code.

    fn propose_terms(
        ctx: &Ctx,
        total: i128,
        milestones: u32,
        ttl_ledgers: u32,
        inherit_reviewers: bool,
    ) -> Result<(), ContractError> {
        let env = &ctx.env;
        let owner = ctx.owner.clone();
        ctx.env.as_contract(&ctx.cid, || {
            propose_renewal(
                env,
                &owner,
                1,
                String::from_str(env, "Renewed"),
                String::from_str(env, "Renewed desc"),
                total,
                milestones,
                inherit_reviewers,
                false,
                ttl_ledgers,
            )
        })
    }

    fn decline(ctx: &Ctx, caller: &Address) -> Result<(), ContractError> {
        let env = &ctx.env;
        let caller = caller.clone();
        ctx.env
            .as_contract(&ctx.cid, || decline_renewal(env, &caller, 1))
    }

    fn proposal(ctx: &Ctx) -> RenewalProposal {
        ctx.env
            .as_contract(&ctx.cid, || get_proposal(&ctx.env, 1).unwrap())
    }

    /// Rewrites the seeded original grant (id 1) with the given progress.
    fn seed_progress(ctx: &Ctx, status: GrantStatus, paid_out: u32) {
        ctx.env.as_contract(&ctx.cid, || {
            let mut grant = Storage::get_grant(&ctx.env, 1).unwrap();
            grant.status = status;
            grant.milestones_paid_out = paid_out;
            Storage::set_grant(&ctx.env, 1, &grant);
        });
    }

    #[test]
    fn propose_accepts_an_active_grant_one_milestone_from_completion() {
        // total_milestones = 2, so 1 paid out is "one milestone away".
        let ctx = setup(false);
        seed_progress(&ctx, GrantStatus::Active, 1);
        assert_eq!(propose(&ctx, &ctx.owner, false), Ok(()));
    }

    #[test]
    fn propose_accepts_a_reviewer_as_proposer() {
        let ctx = setup(true);
        assert_eq!(propose(&ctx, &ctx.reviewer, false), Ok(()));
        assert_eq!(proposal(&ctx).proposed_by, ctx.reviewer);
    }

    #[test]
    fn propose_expires_after_ttl_ledgers_times_five_seconds() {
        let ctx = setup(true);
        ctx.env.ledger().set_timestamp(1_000);
        propose_terms(&ctx, 1_000, 2, 100, false).unwrap();

        let stored = proposal(&ctx);
        assert_eq!(stored.proposed_at, 1_000);
        assert_eq!(stored.expires_at, 1_000 + 100 * 5);
        assert_eq!(stored.status, RenewalStatus::Proposed);
        assert_eq!(stored.reviewer_votes, 0);
        assert_eq!(stored.new_grant_id, None);
    }

    #[test]
    fn propose_again_overwrites_and_resets_an_existing_proposal() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();
        assert_eq!(proposal(&ctx).status, RenewalStatus::ReviewerApproved);

        propose_terms(&ctx, 2_000, 4, 100, false).unwrap();

        let stored = proposal(&ctx);
        assert_eq!(stored.status, RenewalStatus::Proposed);
        assert_eq!(stored.reviewer_votes, 0);
        assert_eq!(stored.new_total_amount, 2_000);
        assert_eq!(stored.new_num_milestones, 4);
    }

    #[test]
    fn propose_does_not_validate_the_terms() {
        // Zero milestones are accepted here and only fail on activation.
        let ctx = setup(true);
        assert_eq!(propose_terms(&ctx, 1_000, 0, 100, false), Ok(()));
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")]
    fn propose_panics_with_grant_not_found_for_a_missing_grant() {
        let ctx = setup(true);
        let env = &ctx.env;
        let owner = ctx.owner.clone();
        ctx.env.as_contract(&ctx.cid, || {
            let _ = propose_renewal(
                env,
                &owner,
                999,
                String::from_str(env, "t"),
                String::from_str(env, "d"),
                1,
                1,
                false,
                false,
                1,
            );
        });
    }

    #[test]
    fn approve_needs_only_one_reviewer_and_cannot_be_repeated() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();

        assert_eq!(
            approve(&ctx, &ctx.reviewer),
            Ok(RenewalStatus::ReviewerApproved)
        );
        assert_eq!(proposal(&ctx).reviewer_votes, 1);

        // No longer `Proposed`, so a second approval is refused.
        assert_eq!(
            approve(&ctx, &ctx.reviewer),
            Err(ContractError::InvalidState)
        );
        assert_eq!(proposal(&ctx).reviewer_votes, 1);
    }

    #[test]
    fn approve_without_a_proposal_is_invalid_state() {
        let ctx = setup(true);
        assert_eq!(
            approve(&ctx, &ctx.reviewer),
            Err(ContractError::InvalidState)
        );
    }

    #[test]
    fn approve_expiry_is_inclusive_and_never_marks_the_proposal_expired() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap(); // ttl 100 -> expires_at 500
        assert_eq!(proposal(&ctx).expires_at, 500);

        ctx.env.ledger().set_timestamp(501);
        assert_eq!(
            approve(&ctx, &ctx.reviewer),
            Err(ContractError::InvalidState)
        );
        // Still `Proposed`: nothing in the contract ever sets `Expired`.
        assert_eq!(proposal(&ctx).status, RenewalStatus::Proposed);

        ctx.env.ledger().set_timestamp(500);
        assert_eq!(
            approve(&ctx, &ctx.reviewer),
            Ok(RenewalStatus::ReviewerApproved)
        );
    }

    #[test]
    fn activate_requires_an_approved_proposal() {
        let ctx = setup(true);
        // No proposal at all.
        assert_eq!(activate(&ctx, &ctx.owner), Err(ContractError::InvalidState));
        // Proposed but not yet approved.
        propose(&ctx, &ctx.owner, false).unwrap();
        assert_eq!(activate(&ctx, &ctx.owner), Err(ContractError::InvalidState));
    }

    #[test]
    fn activate_rejects_anyone_but_the_original_owner() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();
        let stranger = Address::generate(&ctx.env);
        assert_eq!(activate(&ctx, &stranger), Err(ContractError::Unauthorized));
        assert_eq!(proposal(&ctx).status, RenewalStatus::ReviewerApproved);
    }

    #[test]
    fn activate_works_after_the_proposal_has_expired() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();

        ctx.env.ledger().set_timestamp(1_000_000);
        assert!(proposal(&ctx).expires_at < 1_000_000);
        assert!(activate(&ctx, &ctx.owner).is_ok());
    }

    #[test]
    fn activate_derives_the_milestone_amount_with_integer_division() {
        // 1_000 / 3 = 333 per milestone; the 1 left over is not allocated.
        let ctx = setup(true);
        propose_terms(&ctx, 1_000, 3, 100, false).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();
        let new_id = activate(&ctx, &ctx.owner).unwrap();

        ctx.env.as_contract(&ctx.cid, || {
            let grant = Storage::get_grant(&ctx.env, new_id).unwrap();
            assert_eq!(grant.total_amount, 1_000);
            assert_eq!(grant.milestone_amount, 333);
            assert_eq!(grant.total_milestones, 3);
            assert_eq!(grant.milestones_paid_out, 0);
            assert_eq!(grant.escrow_balance, 0);
        });
    }

    #[test]
    fn activate_uses_the_original_token_and_no_reviewers_when_not_inherited() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();
        let new_id = activate(&ctx, &ctx.owner).unwrap();

        ctx.env.as_contract(&ctx.cid, || {
            let original = Storage::get_grant(&ctx.env, 1).unwrap();
            let renewed = Storage::get_grant(&ctx.env, new_id).unwrap();
            assert_eq!(renewed.token, original.token);
            assert_eq!(renewed.reviewers.len(), 0);
            assert_eq!(Storage::get_renewal_history(&ctx.env, new_id), Some(1));
        });
    }

    #[test]
    fn activate_rejects_zero_milestones_as_invalid_input() {
        let ctx = setup(true);
        propose_terms(&ctx, 1_000, 0, 100, false).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();
        assert_eq!(activate(&ctx, &ctx.owner), Err(ContractError::InvalidInput));
        // The failed activation leaves the proposal approved, not active.
        assert_eq!(proposal(&ctx).status, RenewalStatus::ReviewerApproved);
    }

    #[test]
    fn activate_rejects_a_total_too_small_to_fund_every_milestone() {
        // 2 / 3 = 0 per milestone -> a non-positive milestone amount.
        let ctx = setup(true);
        propose_terms(&ctx, 2, 3, 100, false).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();
        assert_eq!(activate(&ctx, &ctx.owner), Err(ContractError::ZeroAmount));
    }

    #[test]
    fn decline_without_a_proposal_is_invalid_state() {
        let ctx = setup(true);
        assert_eq!(decline(&ctx, &ctx.owner), Err(ContractError::InvalidState));
    }

    #[test]
    fn decline_is_allowed_after_approval_but_not_twice() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();

        assert_eq!(decline(&ctx, &ctx.owner), Ok(()));
        assert_eq!(proposal(&ctx).status, RenewalStatus::Declined);
        assert_eq!(decline(&ctx, &ctx.owner), Err(ContractError::InvalidState));
        // A declined proposal cannot be activated.
        assert_eq!(activate(&ctx, &ctx.owner), Err(ContractError::InvalidState));
    }

    #[test]
    fn decline_after_activation_does_not_undo_the_new_grant() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();
        let new_id = activate(&ctx, &ctx.owner).unwrap();

        assert_eq!(decline(&ctx, &ctx.owner), Ok(()));

        assert_eq!(proposal(&ctx).status, RenewalStatus::Declined);
        ctx.env.as_contract(&ctx.cid, || {
            // The renewed grant and the chain link survive.
            assert!(Storage::get_grant(&ctx.env, new_id).is_some());
            assert_eq!(renewal_chain(&ctx.env, 1).len(), 2);
        });
    }

    #[test]
    fn renewal_chain_of_an_unrenewed_or_unknown_grant_is_just_itself() {
        let ctx = setup(true);
        ctx.env.as_contract(&ctx.cid, || {
            // Never proposed.
            let chain = renewal_chain(&ctx.env, 1);
            assert_eq!(chain.len(), 1);
            assert_eq!(chain.get(0).unwrap(), 1);
            // Does not exist at all.
            let chain = renewal_chain(&ctx.env, 4_242);
            assert_eq!(chain.len(), 1);
            assert_eq!(chain.get(0).unwrap(), 4_242);
        });
    }

    #[test]
    fn renewal_chain_stops_at_a_proposal_that_was_never_activated() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();
        ctx.env.as_contract(&ctx.cid, || {
            assert_eq!(renewal_chain(&ctx.env, 1).len(), 1);
        });
    }

    #[test]
    fn renewal_chain_is_forward_only() {
        let ctx = setup(true);
        propose(&ctx, &ctx.owner, false).unwrap();
        approve(&ctx, &ctx.reviewer).unwrap();
        let new_id = activate(&ctx, &ctx.owner).unwrap();
        ctx.env.as_contract(&ctx.cid, || {
            // Starting from the renewed grant does not walk back to the original.
            let chain = renewal_chain(&ctx.env, new_id);
            assert_eq!(chain.len(), 1);
            assert_eq!(chain.get(0).unwrap(), new_id);
            assert_eq!(Storage::get_renewal_history(&ctx.env, new_id), Some(1));
        });
    }
}
