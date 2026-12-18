use crate::types::{MilestoneState, RefundPolicyType, ReviewerAvailability};
use soroban_sdk::{contractevent, Address, Env, String};

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReputationDecayed {
    pub contributor: Address,
    pub previous_score: u32,
    pub decayed_score: u32,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewerRegistered {
    pub reviewer: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewerAvailabilitySet {
    pub reviewer: Address,
    pub availability: ReviewerAvailability,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewerRequested {
    pub grant_id: u64,
    pub reviewer: Address,
    pub requested_by: Address,
    pub expires_at: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewerRequestAccepted {
    pub grant_id: u64,
    pub reviewer: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewerRequestDeclined {
    pub grant_id: u64,
    pub reviewer: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundPolicySet {
    pub grant_id: u64,
    pub owner: Address,
    pub policy_type: RefundPolicyType,
    pub penalty_bps: u32,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockupAttached {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub owner: Address,
    pub unlocks_at: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockupPayoutLocked {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub holder: Address,
    pub token: Address,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockupReleased {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub holder: Address,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockupRevoked {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub admin: Address,
    pub returned_amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantCancelled {
    pub grant_id: u64,
    pub owner: Address,
    pub reason: String,
    pub refund_amount: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamChanged {
    pub key: soroban_sdk::Symbol,
    pub set_by: Address,
    pub timestamp: u64,
}

/// Issue #698: emitted instead of silently dropping the entry when a
/// `grant_index` list (per-owner, per-status, per-token, or the global
/// recency order) has already reached `MAX_INDEX_ENTRIES`.
#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexCapReached {
    pub grant_id: u64,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundExecuted {
    pub grant_id: u64,
    pub funder: Address,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundIssued {
    pub grant_id: u64,
    pub funder: Address,
    pub amount: i128,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantCompleted {
    pub grant_id: u64,
    pub total_paid: i128,
    pub remaining_balance: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContributorRegistered {
    pub contributor: Address,
    pub name: String,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MilestoneSubmitted {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub description: String,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantFunded {
    pub grant_id: u64,
    pub funder: Address,
    pub amount: i128,
    pub new_balance: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantCreated {
    pub grant_id: u64,
    pub owner: Address,
    pub title: String,
    pub total_amount: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MilestoneVoted {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub reviewer: Address,
    pub approve: bool,
    pub feedback: Option<String>,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionVoteCast {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub reviewer: Address,
    pub approve: bool,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MilestoneRejected {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub reviewer: Address,
    pub reason: String,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MilestoneStatusChanged {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub new_state: MilestoneState,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MilestonePaid {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub amount: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractMigrated {
    pub from_version: u32,
    pub to_version: u32,
    pub run_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewerApproved {
    pub reviewer: Address,
    pub approved_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewerRevoked {
    pub reviewer: Address,
    pub revoked_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractPaused {
    pub admin: Address,
    pub reason: String,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractUnpaused {
    pub admin: Address,
    pub timestamp: u64,
}

// ── Issue #514: Dispute events ────────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisputeRaised {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub raised_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArbiterAssigned {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub arbiter: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArbiterVoted {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub arbiter: Address,
    pub favor_contributor: bool,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisputeResolved {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub resolved_for_contributor: bool,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisputeCancelled {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub cancelled_by: Address,
    pub timestamp: u64,
}

// ── Clawback events ───────────────────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClawbackInitiated {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub target: Address,
    pub amount: i128,
    pub token: Address,
    pub initiated_by: Address,
    pub dispute_window_ends: u64,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClawbackApproved {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub approver: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClawbackDisputed {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub disputed_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClawbackExecuted {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub amount_recovered: i128,
    pub token: Address,
    pub treasury: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClawbackCancelled {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub cancelled_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClawbackAllowanceAuthorized {
    pub grant_id: u64,
    pub contributor: Address,
    pub token: Address,
    pub amount: i128,
    pub live_until_ledger: u32,
    pub timestamp: u64,
}

// ── Issue #135: Machine-readable receipts ───────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayerReceipt {
    pub grant_id: u64,
    pub funder: Address,
    pub token: Address,
    pub amount: i128,
    pub memo: Option<String>,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayeeReceipt {
    pub grant_id: u64,
    pub recipient: Address,
    pub token: Address,
    pub amount: i128,
    pub milestone_idx: Option<u32>,
    pub timestamp: u64,
}

// ── Issue #515: Reputation event ──────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReputationUpdated {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub contributor: Address,
    pub new_reputation_score: u64,
    pub total_earned: i128,
    pub timestamp: u64,
}

// ── Issue #517: Fee collected event ──────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeeCollected {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub fee_amount: i128,
    pub token: Address,
    pub treasury: Address,
    pub timestamp: u64,
}

// ── Issue #519: Treasury events ───────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreasuryDeposited {
    pub token: Address,
    pub from: Address,
    pub amount: i128,
    pub new_balance: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreasuryWithdrawn {
    pub token: Address,
    pub to: Address,
    pub amount: i128,
    pub new_balance: i128,
    pub admin: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreasuryReallocated {
    pub from_token: Address,
    pub to_token: Address,
    pub amount: i128,
    pub admin: Address,
    pub timestamp: u64,
}

// ── Issue #532: DAO governance events ─────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaoProposalCreated {
    pub proposal_id: u64,
    pub proposer: Address,
    pub title: String,
    pub voting_deadline: u64,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaoVoteCast {
    pub proposal_id: u64,
    pub voter: Address,
    pub support: bool,
    pub weight: u64,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaoProposalFinalized {
    pub proposal_id: u64,
    pub passed: bool,
    pub votes_for: u64,
    pub votes_against: u64,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaoProposalExecuted {
    pub proposal_id: u64,
    pub executed_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaoProposalCancelled {
    pub proposal_id: u64,
    pub cancelled_by: Address,
    pub timestamp: u64,
}

// ── Issue #533: Bounty-mode grant events ──────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BountyCreated {
    pub bounty_id: u64,
    pub owner: Address,
    pub title: String,
    pub prize_amount: i128,
    pub submission_deadline: u64,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BountySubmissionReceived {
    pub bounty_id: u64,
    pub submitter: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BountyAwarded {
    pub bounty_id: u64,
    pub winner: Address,
    pub prize_amount: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BountyCancelled {
    pub bounty_id: u64,
    pub cancelled_by: Address,
    pub refund_amount: i128,
    pub timestamp: u64,
}

pub struct Events;

impl Events {
    pub fn emit_param_changed(env: &Env, key: soroban_sdk::Symbol, set_by: Address) {
        let event = ParamChanged {
            key,
            set_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_grant_cancelled(
        env: &Env,
        grant_id: u64,
        owner: Address,
        reason: String,
        refund_amount: i128,
    ) {
        let event = GrantCancelled {
            grant_id,
            owner,
            reason,
            refund_amount,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_index_cap_reached(env: &Env, grant_id: u64) {
        let event = IndexCapReached {
            grant_id,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_refund_executed(env: &Env, grant_id: u64, funder: Address, amount: i128) {
        let event = RefundExecuted {
            grant_id,
            funder,
            amount,
        };
        event.publish(env);
    }

    pub fn emit_refund_issued(env: &Env, grant_id: u64, funder: Address, amount: i128) {
        let event = RefundIssued {
            grant_id,
            funder,
            amount,
        };
        event.publish(env);
    }

    pub fn emit_grant_completed(
        env: &Env,
        grant_id: u64,
        total_paid: i128,
        remaining_balance: i128,
    ) {
        let event = GrantCompleted {
            grant_id,
            total_paid,
            remaining_balance,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_milestone_submitted(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        description: String,
    ) {
        let event = MilestoneSubmitted {
            grant_id,
            milestone_idx,
            description,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_grant_funded(
        env: &Env,
        grant_id: u64,
        funder: Address,
        amount: i128,
        new_balance: i128,
    ) {
        let event = GrantFunded {
            grant_id,
            funder,
            amount,
            new_balance,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_grant_created(
        env: &Env,
        grant_id: u64,
        owner: Address,
        title: String,
        total_amount: i128,
    ) {
        let event = GrantCreated {
            grant_id,
            owner,
            title,
            total_amount,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_contributor_registered(env: &Env, contributor: Address, name: String) {
        let event = ContributorRegistered {
            contributor,
            name,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn milestone_voted(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        reviewer: Address,
        approve: bool,
        feedback: Option<String>,
    ) {
        let event = MilestoneVoted {
            grant_id,
            milestone_idx,
            reviewer,
            approve,
            feedback,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_extension_vote_cast(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        reviewer: Address,
        approve: bool,
    ) {
        let event = ExtensionVoteCast {
            grant_id,
            milestone_idx,
            reviewer,
            approve,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn milestone_rejected(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        reviewer: Address,
        reason: String,
    ) {
        let event = MilestoneRejected {
            grant_id,
            milestone_idx,
            reviewer,
            reason,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn milestone_status_changed(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        new_state: MilestoneState,
    ) {
        let event = MilestoneStatusChanged {
            grant_id,
            milestone_idx,
            new_state,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_milestone_paid(env: &Env, grant_id: u64, milestone_idx: u32, amount: i128) {
        let event = MilestonePaid {
            grant_id,
            milestone_idx,
            amount,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_contract_migrated(env: &Env, from_version: u32, to_version: u32, run_by: Address) {
        let event = ContractMigrated {
            from_version,
            to_version,
            run_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_reviewer_approved(env: &Env, reviewer: Address, approved_by: Address) {
        let event = ReviewerApproved {
            reviewer,
            approved_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_reviewer_revoked(env: &Env, reviewer: Address, revoked_by: Address) {
        let event = ReviewerRevoked {
            reviewer,
            revoked_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_contract_paused(env: &Env, admin: Address, reason: String) {
        let event = ContractPaused {
            admin,
            reason,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_contract_unpaused(env: &Env, admin: Address) {
        let event = ContractUnpaused {
            admin,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #514: Dispute emit methods ──────────────────────────────────────

    pub fn emit_dispute_raised(env: &Env, grant_id: u64, milestone_idx: u32, raised_by: Address) {
        let event = DisputeRaised {
            grant_id,
            milestone_idx,
            raised_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_arbiter_assigned(env: &Env, grant_id: u64, milestone_idx: u32, arbiter: Address) {
        let event = ArbiterAssigned {
            grant_id,
            milestone_idx,
            arbiter,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_arbiter_voted(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        arbiter: Address,
        favor_contributor: bool,
    ) {
        let event = ArbiterVoted {
            grant_id,
            milestone_idx,
            arbiter,
            favor_contributor,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_dispute_resolved(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        resolved_for_contributor: bool,
    ) {
        let event = DisputeResolved {
            grant_id,
            milestone_idx,
            resolved_for_contributor,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_dispute_cancelled(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        cancelled_by: Address,
    ) {
        let event = DisputeCancelled {
            grant_id,
            milestone_idx,
            cancelled_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Clawback emit methods ─────────────────────────────────────────────────

    pub fn emit_clawback_initiated(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        target: Address,
        amount: i128,
        token: Address,
        initiated_by: Address,
        dispute_window_ends: u64,
    ) {
        let event = ClawbackInitiated {
            grant_id,
            milestone_idx,
            target,
            amount,
            token,
            initiated_by,
            dispute_window_ends,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_clawback_approved(env: &Env, grant_id: u64, milestone_idx: u32, approver: Address) {
        let event = ClawbackApproved {
            grant_id,
            milestone_idx,
            approver,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_clawback_disputed(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        disputed_by: Address,
    ) {
        let event = ClawbackDisputed {
            grant_id,
            milestone_idx,
            disputed_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_clawback_executed(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        amount_recovered: i128,
        token: Address,
        treasury: Address,
    ) {
        let event = ClawbackExecuted {
            grant_id,
            milestone_idx,
            amount_recovered,
            token,
            treasury,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_clawback_cancelled(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        cancelled_by: Address,
    ) {
        let event = ClawbackCancelled {
            grant_id,
            milestone_idx,
            cancelled_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_clawback_allowance_authorized(
        env: &Env,
        grant_id: u64,
        contributor: Address,
        token: Address,
        amount: i128,
        live_until_ledger: u32,
    ) {
        let event = ClawbackAllowanceAuthorized {
            grant_id,
            contributor,
            token,
            amount,
            live_until_ledger,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #135: Machine-readable receipt emit methods ─────────────────────

    pub fn emit_payer_receipt(
        env: &Env,
        grant_id: u64,
        funder: Address,
        token: Address,
        amount: i128,
        memo: Option<String>,
    ) {
        let event = PayerReceipt {
            grant_id,
            funder,
            token,
            amount,
            memo,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_payee_receipt(
        env: &Env,
        grant_id: u64,
        recipient: Address,
        token: Address,
        amount: i128,
        milestone_idx: Option<u32>,
    ) {
        let event = PayeeReceipt {
            grant_id,
            recipient,
            token,
            amount,
            milestone_idx,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #515: Reputation emit method ───────────────────────────────────

    pub fn emit_reputation_updated(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        contributor: Address,
        new_reputation_score: u64,
        total_earned: i128,
    ) {
        let event = ReputationUpdated {
            grant_id,
            milestone_idx,
            contributor,
            new_reputation_score,
            total_earned,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #517: Fee emit method ───────────────────────────────────────────

    pub fn emit_fee_collected(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        fee_amount: i128,
        token: Address,
        treasury: Address,
    ) {
        let event = FeeCollected {
            grant_id,
            milestone_idx,
            fee_amount,
            token,
            treasury,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #519: Treasury emit methods ─────────────────────────────────────

    pub fn emit_treasury_deposited(
        env: &Env,
        token: Address,
        from: Address,
        amount: i128,
        new_balance: i128,
    ) {
        let event = TreasuryDeposited {
            token,
            from,
            amount,
            new_balance,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_treasury_withdrawn(
        env: &Env,
        token: Address,
        to: Address,
        amount: i128,
        new_balance: i128,
        admin: Address,
    ) {
        let event = TreasuryWithdrawn {
            token,
            to,
            amount,
            new_balance,
            admin,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_treasury_reallocated(
        env: &Env,
        from_token: Address,
        to_token: Address,
        amount: i128,
        admin: Address,
    ) {
        let event = TreasuryReallocated {
            from_token,
            to_token,
            amount,
            admin,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #532: DAO governance emit methods ───────────────────────────────

    pub fn emit_dao_proposal_created(
        env: &Env,
        proposal_id: u64,
        proposer: Address,
        title: String,
        voting_deadline: u64,
    ) {
        let event = DaoProposalCreated {
            proposal_id,
            proposer,
            title,
            voting_deadline,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_dao_vote_cast(
        env: &Env,
        proposal_id: u64,
        voter: Address,
        support: bool,
        weight: u64,
    ) {
        let event = DaoVoteCast {
            proposal_id,
            voter,
            support,
            weight,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_dao_proposal_finalized(
        env: &Env,
        proposal_id: u64,
        passed: bool,
        votes_for: u64,
        votes_against: u64,
    ) {
        let event = DaoProposalFinalized {
            proposal_id,
            passed,
            votes_for,
            votes_against,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_dao_proposal_executed(env: &Env, proposal_id: u64, executed_by: Address) {
        let event = DaoProposalExecuted {
            proposal_id,
            executed_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_dao_proposal_cancelled(env: &Env, proposal_id: u64, cancelled_by: Address) {
        let event = DaoProposalCancelled {
            proposal_id,
            cancelled_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #533: Bounty emit methods ────────────────────────────────────────

    pub fn emit_bounty_created(
        env: &Env,
        bounty_id: u64,
        owner: Address,
        title: String,
        prize_amount: i128,
        submission_deadline: u64,
    ) {
        let event = BountyCreated {
            bounty_id,
            owner,
            title,
            prize_amount,
            submission_deadline,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_bounty_submission_received(env: &Env, bounty_id: u64, submitter: Address) {
        let event = BountySubmissionReceived {
            bounty_id,
            submitter,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_bounty_awarded(env: &Env, bounty_id: u64, winner: Address, prize_amount: i128) {
        let event = BountyAwarded {
            bounty_id,
            winner,
            prize_amount,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_bounty_cancelled(
        env: &Env,
        bounty_id: u64,
        cancelled_by: Address,
        refund_amount: i128,
    ) {
        let event = BountyCancelled {
            bounty_id,
            cancelled_by,
            refund_amount,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }
}

// ── Issue #530: Multisig events ───────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultisigProposalCreated {
    pub proposal_id: u32,
    pub grant_id: u64,
    pub created_by: Address,
    pub threshold: u32,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultisigSigned {
    pub proposal_id: u32,
    pub signer: Address,
    pub approved: bool,
    pub total_weight_signed: u32,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultisigExecuted {
    pub proposal_id: u32,
    pub grant_id: u64,
    pub executed_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultisigProposalExpired {
    pub proposal_id: u32,
    pub timestamp: u64,
}

// ── Issue #548: Compliance events ─────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComplianceAttested {
    pub subject: Address,
    pub attested_by: Address,
    pub level: u32,
    pub expires_at: u64,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComplianceRevoked {
    pub subject: Address,
    pub revoked_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifierChanged {
    pub old_verifier: Option<Address>,
    pub new_verifier: Address,
}

// ── Issue #923: License events ────────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseAttached {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub spdx_id: String,
    pub attached_by: Address,
}

// ── Issue #566: Invoice events ────────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoiceSubmitted {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub invoice_number: String,
    pub total: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoiceApproved {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub approved_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoiceRejected {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub rejected_by: Address,
    pub reason: String,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoiceResubmitted {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub total: i128,
    pub timestamp: u64,
}

// ── Issue #593: RBAC events ───────────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleGranted {
    pub holder: Address,
    pub role: u32,
    pub granted_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleRevoked {
    pub holder: Address,
    pub role: u32,
    pub revoked_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleRenounced {
    pub holder: Address,
    pub role: u32,
    pub timestamp: u64,
}

impl Events {
    pub fn emit_multisig_proposal_expired(env: &Env, proposal_id: u32) {
        MultisigProposalExpired {
            proposal_id,
            timestamp: env.ledger().timestamp(),
        }
        .publish(env);
    }

    // ... existing methods ...

    // ── Invoice event emitters ────────────────────────────────────────────────

    pub fn invoice_submitted(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        invoice_number: String,
        total: i128,
    ) {
        let event = InvoiceSubmitted {
            grant_id,
            milestone_idx,
            invoice_number,
            total,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn invoice_approved(env: &Env, grant_id: u64, milestone_idx: u32, approved_by: Address) {
        let event = InvoiceApproved {
            grant_id,
            milestone_idx,
            approved_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn invoice_rejected(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        rejected_by: Address,
        reason: String,
    ) {
        let event = InvoiceRejected {
            grant_id,
            milestone_idx,
            rejected_by,
            reason,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn invoice_resubmitted(env: &Env, grant_id: u64, milestone_idx: u32, total: i128) {
        let event = InvoiceResubmitted {
            grant_id,
            milestone_idx,
            total,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── RBAC event emitters ───────────────────────────────────────────────────

    pub fn role_granted(env: &Env, holder: Address, role: crate::types::Role, granted_by: Address) {
        let event = RoleGranted {
            holder,
            role: role as u32,
            granted_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn role_revoked(env: &Env, holder: Address, role: crate::types::Role, revoked_by: Address) {
        let event = RoleRevoked {
            holder,
            role: role as u32,
            revoked_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn role_renounced(env: &Env, holder: Address, role: crate::types::Role) {
        let event = RoleRenounced {
            holder,
            role: role as u32,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Crowdfund emit methods ────────────────────────────────────────────────

    pub fn emit_crowdfund_created(
        env: &Env,
        campaign_id: u64,
        owner: Address,
        title: String,
        target_amount: i128,
        deadline: u64,
    ) {
        let event = CrowdfundCreated {
            campaign_id,
            owner,
            title,
            target_amount,
            deadline,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_crowdfund_pledged(
        env: &Env,
        campaign_id: u64,
        backer: Address,
        amount: i128,
        total_pledged: i128,
    ) {
        let event = CrowdfundPledged {
            campaign_id,
            backer,
            amount,
            total_pledged,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_crowdfund_succeeded(env: &Env, campaign_id: u64, total_pledged: i128) {
        let event = CrowdfundSucceeded {
            campaign_id,
            total_pledged,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_crowdfund_failed(env: &Env, campaign_id: u64, total_pledged: i128) {
        let event = CrowdfundFailed {
            campaign_id,
            total_pledged,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_crowdfund_refunded(env: &Env, campaign_id: u64, backer: Address, amount: i128) {
        let event = CrowdfundRefunded {
            campaign_id,
            backer,
            amount,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_crowdfund_cancelled(
        env: &Env,
        campaign_id: u64,
        cancelled_by: Address,
        total_pledged: i128,
    ) {
        let event = CrowdfundCancelled {
            campaign_id,
            cancelled_by,
            total_pledged,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }
}

// ── Crowdfund events ──────────────────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrowdfundCreated {
    pub campaign_id: u64,
    pub owner: Address,
    pub title: String,
    pub target_amount: i128,
    pub deadline: u64,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrowdfundPledged {
    pub campaign_id: u64,
    pub backer: Address,
    pub amount: i128,
    pub total_pledged: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrowdfundSucceeded {
    pub campaign_id: u64,
    pub total_pledged: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrowdfundFailed {
    pub campaign_id: u64,
    pub total_pledged: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrowdfundRefunded {
    pub campaign_id: u64,
    pub backer: Address,
    pub amount: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrowdfundCancelled {
    pub campaign_id: u64,
    pub cancelled_by: Address,
    pub total_pledged: i128,
    pub timestamp: u64,
}

// ── Issue #590: Public review events ─────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicReviewSubmitted {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub reviewer: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewMarkedHelpful {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub reviewer: Address,
    pub voter: Address,
    pub timestamp: u64,
}

// ── Issue #570: Milestone NFT events ─────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NftMinted {
    pub token_id: u32,
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub owner: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NftTransferred {
    pub token_id: u32,
    pub from: Address,
    pub to: Address,
    pub timestamp: u64,
}

// ── Issue #564: Collateral events ───────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollateralDeposited {
    pub grant_id: u64,
    pub contributor: Address,
    pub amount: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollateralReleased {
    pub grant_id: u64,
    pub contributor: Address,
    pub amount: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollateralForfeited {
    pub grant_id: u64,
    pub contributor: Address,
    pub amount: i128,
    pub reason: String,
    pub timestamp: u64,
}

// ── Issue #512: Whitelist events ────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhitelistAddressAdded {
    pub address: Address,
    pub scope: crate::types::WhitelistScope,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhitelistAddressRemoved {
    pub address: Address,
    pub scope: crate::types::WhitelistScope,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhitelistModeChanged {
    pub scope: crate::types::WhitelistScope,
    pub mode: crate::types::WhitelistMode,
    pub timestamp: u64,
}

impl Events {
    pub fn emit_public_review_submitted(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        reviewer: Address,
    ) {
        let event = PublicReviewSubmitted {
            grant_id,
            milestone_idx,
            reviewer,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_review_marked_helpful(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        reviewer: Address,
        voter: Address,
    ) {
        let event = ReviewMarkedHelpful {
            grant_id,
            milestone_idx,
            reviewer,
            voter,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_nft_minted(
        env: &Env,
        token_id: u32,
        grant_id: u64,
        milestone_idx: u32,
        owner: Address,
    ) {
        let event = NftMinted {
            token_id,
            grant_id,
            milestone_idx,
            owner,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_nft_transferred(env: &Env, token_id: u32, from: Address, to: Address) {
        let event = NftTransferred {
            token_id,
            from,
            to,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #587: Grant Forked event ────────────────────────────────────────

    pub fn emit_grant_forked(env: &Env, original_grant_id: u64, forked_grant_id: u64) {
        let event = GrantForked {
            original_grant_id,
            forked_grant_id,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #564: Collateral event emitters ──────────────────────────────

    pub fn emit_collateral_deposited(env: &Env, grant_id: u64, contributor: Address, amount: i128) {
        let event = CollateralDeposited {
            grant_id,
            contributor,
            amount,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_collateral_released(env: &Env, grant_id: u64, contributor: Address, amount: i128) {
        let event = CollateralReleased {
            grant_id,
            contributor,
            amount,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_collateral_forfeited(
        env: &Env,
        grant_id: u64,
        contributor: Address,
        amount: i128,
        reason: String,
    ) {
        let event = CollateralForfeited {
            grant_id,
            contributor,
            amount,
            reason,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #512: Whitelist event emitters ───────────────────────────────

    pub fn emit_whitelist_address_added(
        env: &Env,
        address: Address,
        scope: crate::types::WhitelistScope,
    ) {
        let event = WhitelistAddressAdded {
            address,
            scope,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_whitelist_address_removed(
        env: &Env,
        address: Address,
        scope: crate::types::WhitelistScope,
    ) {
        let event = WhitelistAddressRemoved {
            address,
            scope,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_whitelist_mode_changed(
        env: &Env,
        scope: crate::types::WhitelistScope,
        mode: crate::types::WhitelistMode,
    ) {
        let event = WhitelistModeChanged {
            scope,
            mode,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Waitlist events ───────────────────────────────────────────────────────

    pub fn emit_waitlist_joined(env: &Env, grant_id: u64, applicant: Address, position: u32) {
        let event = WaitlistJoined {
            grant_id,
            applicant,
            position,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_waitlist_promoted(env: &Env, grant_id: u64, applicant: Address, position: u32) {
        let event = WaitlistPromoted {
            grant_id,
            applicant,
            position,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_waitlist_left(env: &Env, grant_id: u64, applicant: Address) {
        let event = WaitlistLeft {
            grant_id,
            applicant,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #945: Scoring rubric event emitters ───────────────────────────

    pub fn emit_rubric_defined(env: &Env, rubric_id: u32, name: String, created_by: Address) {
        let event = RubricDefined {
            rubric_id,
            name,
            created_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #946: Checklist event emitters ────────────────────────────────

    pub fn emit_criteria_defined(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        criteria_count: u32,
    ) {
        let event = CriteriaDefined {
            grant_id,
            milestone_idx,
            criteria_count,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #947: Waitlist configuration event emitters ─────────────────

    pub fn emit_waitlist_configured(
        env: &Env,
        grant_id: u64,
        max_waitlist_size: u32,
        auto_promote: bool,
    ) {
        let event = WaitlistConfigured {
            grant_id,
            max_waitlist_size,
            auto_promote,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #955: Reviewer event emitters ────────────────────────────────

    pub fn emit_reviewer_added_to_grant(env: &Env, grant_id: u64, reviewer: Address) {
        let event = ReviewerAddedToGrant {
            grant_id,
            reviewer,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_reviewer_removed_from_grant(env: &Env, grant_id: u64, reviewer: Address) {
        let event = ReviewerRemovedFromGrant {
            grant_id,
            reviewer,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #954: Template event emitters ────────────────────────────────

    pub fn emit_template_saved(env: &Env, template_id: u64, owner: Address, name: String) {
        let event = TemplateSaved {
            template_id,
            owner,
            name,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_template_deleted(env: &Env, template_id: u64, owner: Address) {
        let event = TemplateDeleted {
            template_id,
            owner,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_template_used(env: &Env, template_id: u64) {
        let event = TemplateUsed {
            template_id,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }
}

// ── Issue #587: Grant Forked event ──────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantForked {
    pub original_grant_id: u64,
    pub forked_grant_id: u64,
    pub timestamp: u64,
}

// ── Waitlist events ─────────────────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitlistJoined {
    pub grant_id: u64,
    pub applicant: Address,
    pub position: u32,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitlistPromoted {
    pub grant_id: u64,
    pub applicant: Address,
    pub position: u32,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitlistLeft {
    pub grant_id: u64,
    pub applicant: Address,
    pub timestamp: u64,
}

// ── Issue #955: Grant reviewer events ───────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewerAddedToGrant {
    pub grant_id: u64,
    pub reviewer: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewerRemovedFromGrant {
    pub grant_id: u64,
    pub reviewer: Address,
    pub timestamp: u64,
}

// ── Issue #945: Scoring rubric events ───────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RubricDefined {
    pub rubric_id: u32,
    pub name: String,
    pub created_by: Address,
    pub timestamp: u64,
}

// ── Issue #946: Checklist events ────────────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CriteriaDefined {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub criteria_count: u32,
    pub timestamp: u64,
}

// ── Issue #947: Waitlist configuration events ───────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitlistConfigured {
    pub grant_id: u64,
    pub max_waitlist_size: u32,
    pub auto_promote: bool,
    pub timestamp: u64,
}

// ── Issue #954: Milestone template events ───────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateSaved {
    pub template_id: u64,
    pub owner: Address,
    pub name: String,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateDeleted {
    pub template_id: u64,
    pub owner: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateUsed {
    pub template_id: u64,
    pub timestamp: u64,
}

// ── Issue #926: Escrow multisig events ──────────────────────────────────────

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EscrowMultisigRequestCreated {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub amount: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EscrowMultisigApproved {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub approver: Address,
    pub total_approvals: u32,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EscrowMultisigExecuted {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub amount: i128,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceSchemaSet {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub caller: Address,
    pub field_count: u32,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceSubmitted {
    pub grant_id: u64,
    pub milestone_idx: u32,
    pub submitted_by: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenewalProposed {
    pub original_grant_id: u64,
    pub proposed_by: Address,
    pub new_total_amount: i128,
    pub new_num_milestones: u32,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenewalApproved {
    pub original_grant_id: u64,
    pub reviewer: Address,
    pub reviewer_votes: u32,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenewalActivated {
    pub original_grant_id: u64,
    pub new_grant_id: u64,
    pub owner: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenewalDeclined {
    pub original_grant_id: u64,
    pub caller: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryCreated {
    pub category_id: u32,
    pub admin: Address,
    pub name: String,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantTagged {
    pub grant_id: u64,
    pub tagged_by: Address,
    pub category_id: Option<u32>,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantTagsUpdated {
    pub grant_id: u64,
    pub owner: Address,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantTagRemoved {
    pub grant_id: u64,
    pub owner: Address,
    pub tag: String,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferProposed {
    pub grant_id: u64,
    pub current_holder: Address,
    pub proposed_new_holder: Address,
    pub role: crate::types::TransferableRole,
    pub timestamp: u64,
}

#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferAccepted {
    pub grant_id: u64,
    pub current_holder: Address,
    pub new_holder: Address,
    pub role: crate::types::TransferableRole,
    pub timestamp: u64,
}

impl Events {
    pub fn emit_escrow_multisig_request_created(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        amount: i128,
    ) {
        let event = EscrowMultisigRequestCreated {
            grant_id,
            milestone_idx,
            amount,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_escrow_multisig_approved(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        approver: Address,
        total_approvals: u32,
    ) {
        let event = EscrowMultisigApproved {
            grant_id,
            milestone_idx,
            approver,
            total_approvals,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_escrow_multisig_executed(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        amount: i128,
    ) {
        let event = EscrowMultisigExecuted {
            grant_id,
            milestone_idx,
            amount,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #943: Split payment registered event ─────────────────────────────

    pub fn emit_split_registered(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        recipient_count: u32,
    ) {
        env.events().publish(
            (
                soroban_sdk::symbol_short!("split_reg"),
                grant_id,
                milestone_idx,
            ),
            recipient_count,
        );
    }

    // ── Issue #1563: Evidence schema events ──────────────────────────────────

    pub fn emit_evidence_schema_set(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        caller: Address,
        field_count: u32,
    ) {
        let event = EvidenceSchemaSet {
            grant_id,
            milestone_idx,
            caller,
            field_count,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_evidence_submitted(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        submitted_by: Address,
    ) {
        let event = EvidenceSubmitted {
            grant_id,
            milestone_idx,
            submitted_by,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #1564: Grant renewal events ────────────────────────────────────

    pub fn emit_renewal_proposed(
        env: &Env,
        original_grant_id: u64,
        proposed_by: Address,
        new_total_amount: i128,
        new_num_milestones: u32,
    ) {
        let event = RenewalProposed {
            original_grant_id,
            proposed_by,
            new_total_amount,
            new_num_milestones,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_renewal_approved(
        env: &Env,
        original_grant_id: u64,
        reviewer: Address,
        reviewer_votes: u32,
    ) {
        let event = RenewalApproved {
            original_grant_id,
            reviewer,
            reviewer_votes,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_renewal_activated(
        env: &Env,
        original_grant_id: u64,
        new_grant_id: u64,
        owner: Address,
    ) {
        let event = RenewalActivated {
            original_grant_id,
            new_grant_id,
            owner,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_renewal_declined(env: &Env, original_grant_id: u64, caller: Address) {
        let event = RenewalDeclined {
            original_grant_id,
            caller,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #1565: Grant tag events ────────────────────────────────────────

    pub fn emit_category_created(env: &Env, category_id: u32, admin: Address, name: String) {
        let event = CategoryCreated {
            category_id,
            admin,
            name,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_grant_tagged(
        env: &Env,
        grant_id: u64,
        tagged_by: Address,
        category_id: Option<u32>,
    ) {
        let event = GrantTagged {
            grant_id,
            tagged_by,
            category_id,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_grant_tags_updated(env: &Env, grant_id: u64, owner: Address) {
        let event = GrantTagsUpdated {
            grant_id,
            owner,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_grant_tag_removed(env: &Env, grant_id: u64, owner: Address, tag: String) {
        let event = GrantTagRemoved {
            grant_id,
            owner,
            tag,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    // ── Issue #1566: Grant transfer events ───────────────────────────────────

    pub fn emit_transfer_proposed(
        env: &Env,
        grant_id: u64,
        current_holder: Address,
        proposed_new_holder: Address,
        role: crate::types::TransferableRole,
    ) {
        let event = TransferProposed {
            grant_id,
            current_holder,
            proposed_new_holder,
            role,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }

    pub fn emit_transfer_accepted(
        env: &Env,
        grant_id: u64,
        current_holder: Address,
        new_holder: Address,
        role: crate::types::TransferableRole,
    ) {
        let event = TransferAccepted {
            grant_id,
            current_holder,
            new_holder,
            role,
            timestamp: env.ledger().timestamp(),
        };
        event.publish(env);
    }
}
