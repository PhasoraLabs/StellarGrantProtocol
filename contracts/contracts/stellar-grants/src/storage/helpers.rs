use super::keys::{
    ArbitrationKey, AutoApproveKey, BondKey, BountyKey, CollateralKey, ConditionalReleaseKey,
    CrowdfundKey, DaoKey, DataKey, EscrowKey, GrantKey, GrantTimerKey, InsuranceKey, MilestoneKey,
    TreasuryKey, UserKey, VotingKey, WaitlistKey,
};
use crate::constants::{DEFAULT_DAO_QUORUM_VOTES, DEFAULT_DAO_VOTING_PERIOD_LEDGERS};
use crate::types::{
    AcceptanceCriteria, Amendment, AnalyticsSnapshot, AuditEntry, AutoApproveConfig,
    AutoApproveRecord, BountyGrant, BountySubmission, BreakerState, ChecklistSubmission,
    ClawbackRequest, ComplianceAttestation, ContractError, ContractVersion, ContributorProfile,
    CrowdfundCampaign, CrowdfundPledge, DaoProposal, DexConfig, Dispute, EscrowAccount,
    EscrowState, EvidenceSchema, FunderLedger, Grant, GrantCategory, GrantSafetyFlags, GrantTag,
    GrantVersion, HookEvent, HookRegistration, InsuranceClaim, InsurancePolicy, Invoice,
    LicenseRecord, MerkleCommitment, MigrationRecord, Milestone, MilestoneDag, MilestoneNft,
    MultisigProposal, OracleConfig, ParamRecord, PauseRecord, PaymentSplit, PaymentStream,
    ProtocolConfig, ProtocolMetrics, ProtocolModule, PublicReview, QuadraticVoteRecord,
    RateLimitAction, RateLimitRecord, RegistryEntry, RelayAllowance, RelayConfig, ReleaseCondition,
    RenewalProposal, RevenueEpoch, ReviewerProfile, ReviewerRequest, Role, RoleAssignment,
    RollingWindow, ScoringRubric, StakerEpochRecord, StructuredEvidence, SyndicateGrant,
    SyndicateMember, TimerRecord, TokenMetric, TransferProposal, TransferableRole,
    VerificationAttestation, VoiceCredits, VotingMechanism, WaitlistConfig, WaitlistEntry,
};
use crate::types::{
    Arbiter, ArbiterVote, ArbitrationCase, BondClaim, CollateralDeposit, CollateralRequirement,
    ExtensionRequest, PerformanceBond, ReferralCode, ReferralRecord, WhitelistEntry, WhitelistMode,
    WhitelistScope,
};
use soroban_sdk::{Address, Bytes, Env, String, Symbol, Vec};

pub(crate) const PERSISTENT_TTL_THRESHOLD: u32 = 100_000;
pub(crate) const PERSISTENT_TTL_EXTEND_TO: u32 = 1_000_000;

pub struct Storage;

impl Storage {
    fn bump(env: &Env, key: &DataKey) {
        env.storage().persistent().extend_ttl(
            key,
            PERSISTENT_TTL_THRESHOLD,
            PERSISTENT_TTL_EXTEND_TO,
        );
    }

    pub fn increment_grant_counter(env: &Env) -> u64 {
        let key = DataKey::Grant(GrantKey::Counter);
        let mut count: u64 = env.storage().persistent().get(&key).unwrap_or(0);
        count += 1;
        env.storage().persistent().set(&key, &count);
        count
    }

    pub fn get_global_admin(env: &Env) -> Option<Address> {
        env.storage().persistent().get(&DataKey::GlobalAdmin)
    }

    pub fn set_global_admin(env: &Env, admin: &Address) {
        env.storage().persistent().set(&DataKey::GlobalAdmin, admin);
    }

    pub fn get_council(env: &Env) -> Option<Address> {
        env.storage().persistent().get(&DataKey::Council)
    }

    pub fn set_council(env: &Env, council: &Address) {
        env.storage().persistent().set(&DataKey::Council, council);
    }

    pub fn get_grant(env: &Env, grant_id: u64) -> Option<Grant> {
        let key = DataKey::Grant(GrantKey::Data(grant_id));
        let result = env.storage().persistent().get(&key);
        if result.is_some() {
            Self::bump(env, &key);
        }
        result
    }

    pub fn get_grant_v(env: &Env, grant_id: u64) -> Grant {
        Self::get_grant(env, grant_id).unwrap_or_else(|| {
            env.panic_with_error(ContractError::GrantNotFound);
        })
    }

    pub fn set_grant(env: &Env, grant_id: u64, grant: &Grant) {
        let key = DataKey::Grant(GrantKey::Data(grant_id));
        env.storage().persistent().set(&key, grant);
        Self::bump(env, &key);
    }

    pub fn has_grant(env: &Env, grant_id: u64) -> bool {
        env.storage()
            .persistent()
            .has(&DataKey::Grant(GrantKey::Data(grant_id)))
    }

    /// Archetype-derived safety flags for a grant (issue #912). Defaults to
    /// all-false for grants not created via an archetype template.
    pub fn get_grant_safety_flags(env: &Env, grant_id: u64) -> GrantSafetyFlags {
        env.storage()
            .persistent()
            .get(&DataKey::Grant(GrantKey::SafetyFlags(grant_id)))
            .unwrap_or(GrantSafetyFlags {
                requires_staking: false,
                multisig_required: false,
                insurance_opt_in: false,
            })
    }

    pub fn set_grant_safety_flags(env: &Env, grant_id: u64, flags: &GrantSafetyFlags) {
        let key = DataKey::Grant(GrantKey::SafetyFlags(grant_id));
        env.storage().persistent().set(&key, flags);
        Self::bump(env, &key);
    }

    /// Append a grant id to the owner's portfolio index (used by multi_grant queries).
    pub fn push_owner_grant_id(env: &Env, owner: &Address, grant_id: u64) {
        let key = DataKey::Grant(GrantKey::OwnerIndex(owner.clone()));
        let mut ids: Vec<u64> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or_else(|| Vec::new(env));
        ids.push_back(grant_id);
        env.storage().persistent().set(&key, &ids);
        Self::bump(env, &key);
    }

    // ── Protocol revenue sharing (staker epochs) ────────────────────────────

    pub fn get_revenue_epoch(env: &Env, epoch_id: u32) -> Option<RevenueEpoch> {
        env.storage()
            .persistent()
            .get(&DataKey::RevenueEpoch(epoch_id))
    }

    pub fn set_revenue_epoch(env: &Env, epoch: &RevenueEpoch) {
        let key = DataKey::RevenueEpoch(epoch.id);
        env.storage().persistent().set(&key, epoch);
        Self::bump(env, &key);
    }

    pub fn get_staker_epoch_record(
        env: &Env,
        staker: &Address,
        epoch_id: u32,
    ) -> Option<StakerEpochRecord> {
        env.storage()
            .persistent()
            .get(&DataKey::StakerEpochRecord(staker.clone(), epoch_id))
    }

    pub fn set_staker_epoch_record(env: &Env, record: &StakerEpochRecord) {
        let key = DataKey::StakerEpochRecord(record.staker.clone(), record.epoch_id);
        env.storage().persistent().set(&key, record);
        Self::bump(env, &key);
    }

    pub fn get_milestone(env: &Env, grant_id: u64, milestone_idx: u32) -> Option<Milestone> {
        let key = DataKey::Milestone(MilestoneKey::Data(grant_id, milestone_idx));
        let result = env.storage().persistent().get(&key);
        if result.is_some() {
            Self::bump(env, &key);
        }
        result
    }

    pub fn get_milestone_v(env: &Env, grant_id: u64, milestone_idx: u32) -> Milestone {
        Self::get_milestone(env, grant_id, milestone_idx).unwrap_or_else(|| {
            env.panic_with_error(ContractError::MilestoneNotFound);
        })
    }

    pub fn set_milestone(env: &Env, grant_id: u64, milestone_idx: u32, milestone: &Milestone) {
        let key = DataKey::Milestone(MilestoneKey::Data(grant_id, milestone_idx));
        env.storage().persistent().set(&key, milestone);
        Self::bump(env, &key);
    }

    pub fn remove_milestone(env: &Env, grant_id: u64, milestone_idx: u32) {
        let key = DataKey::Milestone(MilestoneKey::Data(grant_id, milestone_idx));
        env.storage().persistent().remove(&key);
    }

    pub fn get_contributor(env: &Env, contributor: Address) -> Option<ContributorProfile> {
        let key = DataKey::User(UserKey::Profile(contributor));
        let result = env.storage().persistent().get(&key);
        if result.is_some() {
            Self::bump(env, &key);
        }
        result
    }

    pub fn set_contributor(env: &Env, contributor: Address, profile: &ContributorProfile) {
        let key = DataKey::User(UserKey::Profile(contributor));
        env.storage().persistent().set(&key, profile);
        Self::bump(env, &key);
    }

    pub fn get_escrow_state(env: &Env, grant_id: u64) -> Option<EscrowState> {
        let key = DataKey::Escrow(EscrowKey::State(grant_id));
        let result = env.storage().persistent().get(&key);
        if result.is_some() {
            Self::bump(env, &key);
        }
        result
    }

    pub fn set_escrow_state(env: &Env, grant_id: u64, state: &EscrowState) {
        let key = DataKey::Escrow(EscrowKey::State(grant_id));
        env.storage().persistent().set(&key, state);
        Self::bump(env, &key);
    }

    pub fn get_multisig_signers(env: &Env, grant_id: u64) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::Voting(VotingKey::MultisigSigners(grant_id)))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_multisig_signers(env: &Env, grant_id: u64, signers: &Vec<Address>) {
        env.storage().persistent().set(
            &DataKey::Voting(VotingKey::MultisigSigners(grant_id)),
            signers,
        );
    }

    pub fn has_release_approval(env: &Env, grant_id: u64, signer: &Address) -> bool {
        env.storage()
            .persistent()
            .get(&DataKey::Voting(VotingKey::ReleaseApproval(
                grant_id,
                signer.clone(),
            )))
            .unwrap_or(false)
    }

    pub fn set_release_approval(env: &Env, grant_id: u64, signer: &Address, approved: bool) {
        env.storage().persistent().set(
            &DataKey::Voting(VotingKey::ReleaseApproval(grant_id, signer.clone())),
            &approved,
        );
    }

    pub fn get_reviewer_reputation(env: &Env, reviewer: Address) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::User(UserKey::ReviewerRep(reviewer)))
            .unwrap_or(1)
    }

    pub fn set_reviewer_reputation(env: &Env, reviewer: Address, reputation: u32) {
        env.storage()
            .persistent()
            .set(&DataKey::User(UserKey::ReviewerRep(reviewer)), &reputation);
    }

    pub fn get_reviewer_stake(env: &Env, grant_id: u64, reviewer: &Address) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::User(UserKey::ReviewerStake(
                grant_id,
                reviewer.clone(),
            )))
            .unwrap_or(0)
    }

    pub fn set_reviewer_stake(env: &Env, grant_id: u64, reviewer: &Address, amount: i128) {
        env.storage().persistent().set(
            &DataKey::User(UserKey::ReviewerStake(grant_id, reviewer.clone())),
            &amount,
        );
    }

    pub fn get_min_reviewer_stake(env: &Env) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::MinReviewerStake)
            .unwrap_or(0)
    }

    pub fn get_treasury(env: &Env) -> Option<Address> {
        env.storage().persistent().get(&DataKey::Treasury)
    }

    pub fn set_treasury(env: &Env, treasury: &Address) {
        env.storage().persistent().set(&DataKey::Treasury, treasury);
    }

    pub fn get_identity_oracle(env: &Env) -> Option<Address> {
        env.storage().persistent().get(&DataKey::IdentityOracle)
    }

    // ── Contract Version (#527) ───────────────────────────────────────

    pub fn get_contract_version(env: &Env) -> Option<ContractVersion> {
        env.storage().persistent().get(&DataKey::ContractVersion)
    }

    pub fn set_contract_version(env: &Env, version: &ContractVersion) {
        env.storage()
            .persistent()
            .set(&DataKey::ContractVersion, version);
    }

    pub fn get_migration_log(env: &Env) -> Vec<MigrationRecord> {
        env.storage()
            .persistent()
            .get(&DataKey::MigrationLog)
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_migration_log(env: &Env, log: &Vec<MigrationRecord>) {
        env.storage().persistent().set(&DataKey::MigrationLog, log);
    }

    // ── Global Registry (#520) ────────────────────────────────────────

    pub fn get_contributor_index(env: &Env) -> Vec<RegistryEntry> {
        env.storage()
            .persistent()
            .get(&DataKey::User(UserKey::RegistryIndex))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_contributor_index(env: &Env, index: &Vec<RegistryEntry>) {
        env.storage()
            .persistent()
            .set(&DataKey::User(UserKey::RegistryIndex), index);
    }

    pub fn get_contributor_index_page(env: &Env, page_num: u32) -> Vec<RegistryEntry> {
        env.storage()
            .persistent()
            .get(&DataKey::User(UserKey::RegistryPage(page_num)))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_contributor_index_page(env: &Env, page_num: u32, page: &Vec<RegistryEntry>) {
        env.storage()
            .persistent()
            .set(&DataKey::User(UserKey::RegistryPage(page_num)), page);
    }

    pub fn get_reviewer_allowlist(env: &Env) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::User(UserKey::ReviewerAllowlist))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_reviewer_allowlist(env: &Env, list: &Vec<Address>) {
        env.storage()
            .persistent()
            .set(&DataKey::User(UserKey::ReviewerAllowlist), list);
    }

    // ── Immutable Audit Trail (#523) ──────────────────────────────────

    const AUDIT_TTL_THRESHOLD: u32 = 100_000;
    const AUDIT_TTL_EXTEND_TO: u32 = 1_000_000;
    pub const MAX_ENTRIES_PER_PAGE: u32 = 200;

    pub fn get_audit_log(env: &Env, grant_id: u64) -> Vec<AuditEntry> {
        let page_count_key = DataKey::Grant(GrantKey::AuditLogPageCount(grant_id));
        let page_count: u32 = env.storage().persistent().get(&page_count_key).unwrap_or(0);
        let mut full_log = Vec::new(env);

        // Also check un-sharded single log for backward compatibility
        let legacy_key = DataKey::Grant(GrantKey::AuditLog(grant_id));
        if let Some(log) = env
            .storage()
            .persistent()
            .get::<_, Vec<AuditEntry>>(&legacy_key)
        {
            for entry in log.iter() {
                full_log.push_back(entry);
            }
        }

        for page_num in 0..=page_count {
            let page_key = DataKey::Grant(GrantKey::AuditLogPage(grant_id, page_num));
            if let Some(page) = env
                .storage()
                .persistent()
                .get::<_, Vec<AuditEntry>>(&page_key)
            {
                for entry in page.iter() {
                    full_log.push_back(entry);
                }
            }
        }
        full_log
    }

    pub fn get_audit_log_page(
        env: &Env,
        grant_id: u64,
        offset: u32,
        limit: u32,
    ) -> Vec<AuditEntry> {
        let mut result = Vec::new(env);
        let effective_limit = core::cmp::min(limit, crate::constants::MAX_PAGE_SIZE);
        if effective_limit == 0 {
            return result;
        }

        let legacy_key = DataKey::Grant(GrantKey::AuditLog(grant_id));
        let legacy_log = env
            .storage()
            .persistent()
            .get::<_, Vec<AuditEntry>>(&legacy_key);
        let legacy_len = legacy_log.as_ref().map(Vec::len).unwrap_or(0);
        if let Some(log) = legacy_log {
            let start = core::cmp::min(offset, legacy_len);
            let end = core::cmp::min(start.saturating_add(effective_limit), legacy_len);
            for index in start..end {
                if let Some(entry) = log.get(index) {
                    result.push_back(entry);
                }
            }
        }

        if result.len() == effective_limit {
            return result;
        }

        let shard_offset = offset.saturating_sub(legacy_len);
        let mut page_num = shard_offset / Self::MAX_ENTRIES_PER_PAGE;
        let mut page_index = shard_offset % Self::MAX_ENTRIES_PER_PAGE;
        let page_count_key = DataKey::Grant(GrantKey::AuditLogPageCount(grant_id));
        let page_count: u32 = env.storage().persistent().get(&page_count_key).unwrap_or(0);

        while page_num <= page_count && result.len() < effective_limit {
            let page_key = DataKey::Grant(GrantKey::AuditLogPage(grant_id, page_num));
            if let Some(page) = env
                .storage()
                .persistent()
                .get::<_, Vec<AuditEntry>>(&page_key)
            {
                while page_index < page.len() && result.len() < effective_limit {
                    if let Some(entry) = page.get(page_index) {
                        result.push_back(entry);
                    }
                    page_index += 1;
                }
            }
            page_num += 1;
            page_index = 0;
        }

        result
    }

    pub fn append_audit_entry(env: &Env, grant_id: u64, entry: &AuditEntry) {
        let page_count_key = DataKey::Grant(GrantKey::AuditLogPageCount(grant_id));
        let mut page_num: u32 = env.storage().persistent().get(&page_count_key).unwrap_or(0);
        let page_key = DataKey::Grant(GrantKey::AuditLogPage(grant_id, page_num));
        let mut page: Vec<AuditEntry> = env
            .storage()
            .persistent()
            .get(&page_key)
            .unwrap_or_else(|| Vec::new(env));
        if page.len() >= Self::MAX_ENTRIES_PER_PAGE {
            page_num += 1;
            env.storage().persistent().set(&page_count_key, &page_num);
            page = Vec::new(env);
        }
        page.push_back(entry.clone());
        let key = DataKey::Grant(GrantKey::AuditLogPage(grant_id, page_num));
        env.storage().persistent().set(&key, &page);
        env.storage().persistent().extend_ttl(
            &key,
            Self::AUDIT_TTL_THRESHOLD,
            Self::AUDIT_TTL_EXTEND_TO,
        );
        env.storage()
            .instance()
            .extend_ttl(Self::AUDIT_TTL_THRESHOLD, Self::AUDIT_TTL_EXTEND_TO);
    }

    pub fn set_snapshot(
        env: &Env,
        grant_id: u64,
        snapshot_id: u32,
        snapshot: &crate::types::StateSnapshot,
    ) {
        let key = DataKey::Snapshot(grant_id, snapshot_id);
        env.storage().persistent().set(&key, snapshot);
        env.storage().persistent().extend_ttl(
            &key,
            Self::AUDIT_TTL_THRESHOLD,
            Self::AUDIT_TTL_EXTEND_TO,
        );
    }

    pub fn get_snapshot(
        env: &Env,
        grant_id: u64,
        snapshot_id: u32,
    ) -> Option<crate::types::StateSnapshot> {
        let key = DataKey::Snapshot(grant_id, snapshot_id);
        env.storage().persistent().get(&key)
    }

    pub fn set_snapshot_list(env: &Env, grant_id: u64, snapshots: &Vec<u32>) {
        let key = DataKey::SnapshotList(grant_id);
        env.storage().persistent().set(&key, snapshots);
        env.storage().persistent().extend_ttl(
            &key,
            Self::AUDIT_TTL_THRESHOLD,
            Self::AUDIT_TTL_EXTEND_TO,
        );
    }

    pub fn get_snapshot_list(env: &Env, grant_id: u64) -> Vec<u32> {
        let key = DataKey::SnapshotList(grant_id);
        env.storage()
            .persistent()
            .get(&key)
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_split_recipients(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        recipients: &Vec<crate::types::SplitRecipient>,
    ) {
        let key = DataKey::SplitRecipients(grant_id, milestone_idx);
        env.storage().persistent().set(&key, recipients);
    }

    pub fn get_split_recipients(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Option<Vec<crate::types::SplitRecipient>> {
        let key = DataKey::SplitRecipients(grant_id, milestone_idx);
        env.storage().persistent().get(&key)
    }

    // ── Emergency Pause (#521) ───────────────────────────────────────────────

    pub fn get_is_paused(env: &Env) -> bool {
        env.storage()
            .persistent()
            .get(&DataKey::IsPaused)
            .unwrap_or(false)
    }

    pub fn set_is_paused(env: &Env, paused: bool) {
        env.storage().persistent().set(&DataKey::IsPaused, &paused);
    }

    pub fn get_pause_history(env: &Env) -> Vec<PauseRecord> {
        env.storage()
            .persistent()
            .get(&DataKey::PauseHistory)
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn append_pause_record(env: &Env, record: &PauseRecord) {
        let mut history = Self::get_pause_history(env);
        history.push_back(record.clone());
        env.storage()
            .persistent()
            .set(&DataKey::PauseHistory, &history);
    }

    pub fn set_latest_pause_unpaused_at(env: &Env, timestamp: u64) {
        let mut history = Self::get_pause_history(env);
        let len = history.len();
        if len == 0 {
            return;
        }
        let mut last = history.get(len - 1).unwrap();
        last.unpaused_at = Some(timestamp);
        history.set(len - 1, last);
        env.storage()
            .persistent()
            .set(&DataKey::PauseHistory, &history);
    }

    // ── Streaming Payments (#531) ─────────────────────────────────────────────

    pub fn next_stream_id(env: &Env) -> u32 {
        let mut id: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::StreamCounter)
            .unwrap_or(0);
        id += 1;
        env.storage().persistent().set(&DataKey::StreamCounter, &id);
        id
    }

    pub fn get_stream(env: &Env, stream_id: u32) -> Option<PaymentStream> {
        let key = DataKey::Stream(stream_id);
        let result = env.storage().persistent().get(&key);
        if result.is_some() {
            Self::bump(env, &key);
        }
        result
    }

    pub fn set_stream(env: &Env, stream: &PaymentStream) {
        let key = DataKey::Stream(stream.id);
        env.storage().persistent().set(&key, stream);
        Self::bump(env, &key);
    }

    // ── Quadratic Voting (#537) ───────────────────────────────────────────────

    pub fn get_voice_credits(env: &Env, voter: &Address, grant_id: u64) -> Option<VoiceCredits> {
        env.storage()
            .persistent()
            .get(&DataKey::Voting(VotingKey::VoiceCredits(
                voter.clone(),
                grant_id,
            )))
    }

    pub fn set_voice_credits(env: &Env, credits: &VoiceCredits) {
        env.storage().persistent().set(
            &DataKey::Voting(VotingKey::VoiceCredits(
                credits.voter.clone(),
                credits.grant_id,
            )),
            credits,
        );
    }

    pub fn get_voting_mechanism(env: &Env, grant_id: u64) -> VotingMechanism {
        env.storage()
            .persistent()
            .get(&DataKey::Voting(VotingKey::Mechanism(grant_id)))
            .unwrap_or(VotingMechanism::SimpleMajority)
    }

    pub fn set_voting_mechanism(env: &Env, grant_id: u64, mechanism: &VotingMechanism) {
        env.storage()
            .persistent()
            .set(&DataKey::Voting(VotingKey::Mechanism(grant_id)), mechanism);
    }

    pub fn get_grant_quorum_threshold(env: &Env, grant_id: u64) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::Voting(VotingKey::QuorumThreshold(grant_id)))
            .unwrap_or_else(|| {
                // Fallback to protocol config if grant-specific threshold not set
                let cfg = Self::get_protocol_config(env);
                cfg.unwrap_or_else(crate::config::default_config)
                    .quorum_threshold_bps
            })
    }

    pub fn set_grant_quorum_threshold(env: &Env, grant_id: u64, threshold_bps: u32) {
        env.storage().persistent().set(
            &DataKey::Voting(VotingKey::QuorumThreshold(grant_id)),
            &threshold_bps,
        );
    }

    pub fn get_qv_votes(env: &Env, grant_id: u64, milestone_idx: u32) -> Vec<QuadraticVoteRecord> {
        env.storage()
            .persistent()
            .get(&DataKey::Voting(VotingKey::QvVotes(
                grant_id,
                milestone_idx,
            )))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_qv_votes(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        votes: &Vec<QuadraticVoteRecord>,
    ) {
        env.storage().persistent().set(
            &DataKey::Voting(VotingKey::QvVotes(grant_id, milestone_idx)),
            votes,
        );
    }

    // ── Insurance Pool (#538) ─────────────────────────────────────────────────

    pub fn get_insurance_pool(env: &Env, token: &Address) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::Insurance(InsuranceKey::Pool(token.clone())))
            .unwrap_or(0)
    }

    pub fn set_insurance_pool(env: &Env, token: &Address, balance: i128) {
        env.storage().persistent().set(
            &DataKey::Insurance(InsuranceKey::Pool(token.clone())),
            &balance,
        );
    }

    pub fn get_insurance_policy(env: &Env, grant_id: u64) -> Option<InsurancePolicy> {
        env.storage()
            .persistent()
            .get(&DataKey::Insurance(InsuranceKey::Policy(grant_id)))
    }

    pub fn set_insurance_policy(env: &Env, policy: &InsurancePolicy) {
        env.storage().persistent().set(
            &DataKey::Insurance(InsuranceKey::Policy(policy.grant_id)),
            policy,
        );
    }

    pub fn next_claim_id(env: &Env) -> u32 {
        let mut id: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::Insurance(InsuranceKey::ClaimCounter))
            .unwrap_or(0);
        id += 1;
        env.storage()
            .persistent()
            .set(&DataKey::Insurance(InsuranceKey::ClaimCounter), &id);
        id
    }

    pub fn get_insurance_claim(env: &Env, claim_id: u32) -> Option<InsuranceClaim> {
        env.storage()
            .persistent()
            .get(&DataKey::Insurance(InsuranceKey::Claim(claim_id)))
    }

    pub fn set_insurance_claim(env: &Env, claim: &InsuranceClaim) {
        env.storage()
            .persistent()
            .set(&DataKey::Insurance(InsuranceKey::Claim(claim.id)), claim);
    }

    // ── External Hooks (#539) ─────────────────────────────────────────────────

    pub fn get_hook_registry(env: &Env, event: &HookEvent) -> Vec<HookRegistration> {
        let key = DataKey::HookRegistry(event.clone() as u32);
        env.storage()
            .persistent()
            .get(&key)
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_hook_registry(env: &Env, event: &HookEvent, hooks: &Vec<HookRegistration>) {
        env.storage()
            .persistent()
            .set(&DataKey::HookRegistry(event.clone() as u32), hooks);
    }

    // ── Issue #151: milestone reputation tracking ─────────────────────────────

    pub fn has_milestone_reputation_applied(env: &Env, grant_id: u64, milestone_idx: u32) -> bool {
        env.storage()
            .persistent()
            .has(&DataKey::Milestone(MilestoneKey::ReputationApplied(
                grant_id,
                milestone_idx,
            )))
    }

    pub fn mark_milestone_reputation_applied(env: &Env, grant_id: u64, milestone_idx: u32) {
        let key = DataKey::Milestone(MilestoneKey::ReputationApplied(grant_id, milestone_idx));
        env.storage().persistent().set(&key, &true);
        Self::bump(env, &key);
    }

    // ── Issue #514: arbiter-based dispute record ──────────────────────────────

    pub fn get_dispute(env: &Env, grant_id: u64, milestone_idx: u32) -> Option<Dispute> {
        let key = DataKey::Milestone(MilestoneKey::Dispute(grant_id, milestone_idx));
        let d = env.storage().persistent().get(&key);
        if d.is_some() {
            Self::bump(env, &key);
        }
        d
    }

    pub fn set_dispute(env: &Env, grant_id: u64, milestone_idx: u32, dispute: &Dispute) {
        let key = DataKey::Milestone(MilestoneKey::Dispute(grant_id, milestone_idx));
        env.storage().persistent().set(&key, dispute);
        Self::bump(env, &key);
    }

    pub fn remove_dispute(env: &Env, grant_id: u64, milestone_idx: u32) {
        env.storage()
            .persistent()
            .remove(&DataKey::Milestone(MilestoneKey::Dispute(
                grant_id,
                milestone_idx,
            )));
    }

    // ── Clawback mechanism ─────────────────────────────────────────────────────

    pub fn get_clawback(env: &Env, grant_id: u64, milestone_idx: u32) -> Option<ClawbackRequest> {
        let key = DataKey::Milestone(MilestoneKey::Clawback(grant_id, milestone_idx));
        let c = env.storage().persistent().get(&key);
        if c.is_some() {
            Self::bump(env, &key);
        }
        c
    }

    pub fn set_clawback(env: &Env, grant_id: u64, milestone_idx: u32, clawback: &ClawbackRequest) {
        let key = DataKey::Milestone(MilestoneKey::Clawback(grant_id, milestone_idx));
        env.storage().persistent().set(&key, clawback);
        Self::bump(env, &key);
    }

    pub fn remove_clawback(env: &Env, grant_id: u64, milestone_idx: u32) {
        env.storage()
            .persistent()
            .remove(&DataKey::Milestone(MilestoneKey::Clawback(
                grant_id,
                milestone_idx,
            )));
    }

    // ── Issue #516: ProtocolConfig ────────────────────────────────────────────

    pub fn get_protocol_config(env: &Env) -> Option<ProtocolConfig> {
        let key = DataKey::Config;
        let cfg = env.storage().persistent().get(&key);
        if cfg.is_some() {
            Self::bump(env, &key);
        }
        cfg
    }

    pub fn set_protocol_config(env: &Env, cfg: &ProtocolConfig) {
        let key = DataKey::Config;
        env.storage().persistent().set(&key, cfg);
        Self::bump(env, &key);
    }

    // ── Issue #632: Contributor Verification ────────────────────────────────

    pub fn get_verifier_contract(env: &Env) -> Option<Address> {
        env.storage().persistent().get(&DataKey::VerifierContract)
    }

    pub fn set_verifier_contract(env: &Env, verifier: &Address) {
        env.storage()
            .persistent()
            .set(&DataKey::VerifierContract, verifier);
    }

    pub fn get_verification_attestation(
        env: &Env,
        address: &Address,
    ) -> Option<VerificationAttestation> {
        let key = DataKey::VerificationAttestation(address.clone());
        let attestation = env.storage().persistent().get(&key);
        if attestation.is_some() {
            Self::bump(env, &key);
        }
        attestation
    }

    pub fn set_verification_attestation(env: &Env, attestation: &VerificationAttestation) {
        let key = DataKey::VerificationAttestation(attestation.subject.clone());
        env.storage().persistent().set(&key, attestation);
        Self::bump(env, &key);
    }

    // ── Issue #517: cumulative fees per token ─────────────────────────────────

    pub fn get_fees_collected(env: &Env, token: &Address) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::FeesCollected(token.clone()))
            .unwrap_or(0)
    }

    pub fn add_fees_collected(env: &Env, token: &Address, amount: i128) {
        let key = DataKey::FeesCollected(token.clone());
        let current: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        env.storage()
            .persistent()
            .set(&key, &current.saturating_add(amount));
        Self::bump(env, &key);
    }

    // ── Issue #524: Price oracle configuration ────────────────────────────────

    pub fn get_oracle_config(env: &Env) -> Option<OracleConfig> {
        let key = DataKey::OracleConfig;
        let config = env.storage().persistent().get(&key);
        if config.is_some() {
            Self::bump(env, &key);
        }
        config
    }

    pub fn set_oracle_config(env: &Env, config: &OracleConfig) {
        let key = DataKey::OracleConfig;
        env.storage().persistent().set(&key, config);
        Self::bump(env, &key);
    }

    // ── Issue #529: Escrow Module ─────────────────────────────────────────────

    pub fn get_escrow_account(env: &Env, grant_id: u64) -> Option<EscrowAccount> {
        let key = DataKey::Escrow(EscrowKey::Account(grant_id));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_escrow_account(env: &Env, grant_id: u64, account: &EscrowAccount) {
        let key = DataKey::Escrow(EscrowKey::Account(grant_id));
        env.storage().persistent().set(&key, account);
        Self::bump(env, &key);
    }

    pub fn get_funder_ledger(env: &Env, grant_id: u64, funder: &Address) -> Option<FunderLedger> {
        env.storage()
            .persistent()
            .get(&DataKey::Escrow(EscrowKey::FunderContrib(
                grant_id,
                funder.clone(),
            )))
    }

    pub fn set_funder_ledger(env: &Env, grant_id: u64, funder: &Address, ledger: &FunderLedger) {
        let key = DataKey::Escrow(EscrowKey::FunderContrib(grant_id, funder.clone()));
        env.storage().persistent().set(&key, ledger);
        Self::bump(env, &key);
    }

    pub fn get_escrow_funders_list(env: &Env, grant_id: u64) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::Escrow(EscrowKey::FundersList(grant_id)))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_escrow_funders_list(env: &Env, grant_id: u64, list: &Vec<Address>) {
        let key = DataKey::Escrow(EscrowKey::FundersList(grant_id));
        env.storage().persistent().set(&key, list);
        Self::bump(env, &key);
    }

    // ── Issue #530: Multisig Module ───────────────────────────────────────────

    pub fn next_multisig_proposal_id(env: &Env) -> u32 {
        let mut id: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::Voting(VotingKey::ProposalCounter))
            .unwrap_or(0);
        id += 1;
        env.storage()
            .persistent()
            .set(&DataKey::Voting(VotingKey::ProposalCounter), &id);
        id
    }

    pub fn get_multisig_proposal(env: &Env, proposal_id: u32) -> Option<MultisigProposal> {
        let key = DataKey::Voting(VotingKey::Proposal(proposal_id));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_multisig_proposal(env: &Env, proposal: &MultisigProposal) {
        let key = DataKey::Voting(VotingKey::Proposal(proposal.id));
        env.storage().persistent().set(&key, proposal);
        Self::bump(env, &key);
    }

    // ── Issue #540: Protocol Metrics ──────────────────────────────────────────

    pub fn get_protocol_metrics(env: &Env) -> Option<ProtocolMetrics> {
        env.storage().persistent().get(&DataKey::Metrics)
    }

    pub fn set_protocol_metrics(env: &Env, metrics: &ProtocolMetrics) {
        env.storage().persistent().set(&DataKey::Metrics, metrics);
    }

    pub fn get_token_metrics(env: &Env, token: &Address) -> Option<TokenMetric> {
        env.storage()
            .persistent()
            .get(&DataKey::TokenMetrics(token.clone()))
    }

    pub fn set_token_metrics(env: &Env, metrics: &TokenMetric) {
        env.storage()
            .persistent()
            .set(&DataKey::TokenMetrics(metrics.token.clone()), metrics);
    }

    // ── Issue #548: Compliance Module ─────────────────────────────────────────

    pub fn get_compliance_attestation(
        env: &Env,
        address: &Address,
    ) -> Option<ComplianceAttestation> {
        env.storage()
            .persistent()
            .get(&DataKey::ComplianceAttestation(address.clone()))
    }

    pub fn set_compliance_attestation(env: &Env, attestation: &ComplianceAttestation) {
        let key = DataKey::ComplianceAttestation(attestation.subject.clone());
        env.storage().persistent().set(&key, attestation);
        Self::bump(env, &key);
    }

    pub fn remove_compliance_attestation(env: &Env, address: &Address) {
        env.storage()
            .persistent()
            .remove(&DataKey::ComplianceAttestation(address.clone()));
    }

    pub fn get_compliance_verifier(env: &Env) -> Option<Address> {
        env.storage().persistent().get(&DataKey::ComplianceVerifier)
    }

    pub fn set_compliance_verifier(env: &Env, verifier: &Address) {
        env.storage()
            .persistent()
            .set(&DataKey::ComplianceVerifier, verifier);
    }

    // ── Issue #585: Relay Module ──────────────────────────────────────────────

    pub fn get_relay_config(env: &Env) -> Option<RelayConfig> {
        env.storage().persistent().get(&DataKey::RelayConfig)
    }

    pub fn set_relay_config(env: &Env, config: &RelayConfig) {
        env.storage()
            .persistent()
            .set(&DataKey::RelayConfig, config);
    }

    pub fn get_relay_allowance(env: &Env, address: &Address) -> Option<RelayAllowance> {
        env.storage()
            .persistent()
            .get(&DataKey::RelayAllowance(address.clone()))
    }

    pub fn set_relay_allowance(env: &Env, allowance: &RelayAllowance) {
        env.storage().persistent().set(
            &DataKey::RelayAllowance(allowance.address.clone()),
            allowance,
        );
    }

    pub fn get_relay_nonce(env: &Env, address: &Address) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::RelayNonce(address.clone()))
            .unwrap_or(0)
    }

    pub fn set_relay_nonce(env: &Env, address: &Address, nonce: u32) {
        env.storage()
            .persistent()
            .set(&DataKey::RelayNonce(address.clone()), &nonce);
    }

    /// Append a `RelayRecord` for a successfully dispatched relay action (#694).
    /// The historical set of records lets auditors verify that each nonce
    /// corresponded to an action that actually ran (not just bookkeeping).
    pub fn set_relay_record(env: &Env, record: &crate::types::RelayRecord) {
        let key = DataKey::RelayRecord(record.sender.clone(), record.relayed_at, record.nonce);
        env.storage().persistent().set(&key, record);
    }

    // ── Issue #567: Reviewer Pool Module ──────────────────────────────────────

    pub fn get_reviewer_profile(env: &Env, reviewer: &Address) -> Option<ReviewerProfile> {
        env.storage()
            .persistent()
            .get(&DataKey::User(UserKey::ReviewerProfile(reviewer.clone())))
    }

    pub fn set_reviewer_profile(env: &Env, profile: &ReviewerProfile) {
        env.storage().persistent().set(
            &DataKey::User(UserKey::ReviewerProfile(profile.reviewer.clone())),
            profile,
        );
    }

    /// Reviewers indexed under an exact expertise tag.
    pub fn get_reviewer_tag_index(env: &Env, tag: &String) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::User(UserKey::ReviewerTagIndex(tag.clone())))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_reviewer_tag_index(env: &Env, tag: &String, reviewers: &Vec<Address>) {
        env.storage().persistent().set(
            &DataKey::User(UserKey::ReviewerTagIndex(tag.clone())),
            reviewers,
        );
    }

    pub fn get_reviewer_request(
        env: &Env,
        grant_id: u64,
        reviewer: &Address,
    ) -> Option<ReviewerRequest> {
        env.storage()
            .persistent()
            .get(&DataKey::User(UserKey::ReviewerRequest(
                grant_id,
                reviewer.clone(),
            )))
    }

    pub fn set_reviewer_request(env: &Env, request: &ReviewerRequest) {
        env.storage().persistent().set(
            &DataKey::User(UserKey::ReviewerRequest(
                request.grant_id,
                request.reviewer.clone(),
            )),
            request,
        );
    }

    // ── Issue #571: Grant Tags Module ─────────────────────────────────────────

    pub fn get_grant_tags(env: &Env, grant_id: u64) -> Option<GrantTag> {
        let key = DataKey::Grant(GrantKey::Tags(grant_id));
        let tags = env.storage().persistent().get(&key);
        if tags.is_some() {
            Self::bump(env, &key);
        }
        tags
    }

    pub fn set_grant_tags(env: &Env, tags: &GrantTag) {
        let key = DataKey::Grant(GrantKey::Tags(tags.grant_id));
        env.storage().persistent().set(&key, tags);
        Self::bump(env, &key);
    }

    pub fn get_tag_index(env: &Env, tag_hash: u32) -> Vec<u64> {
        let key = DataKey::Grant(GrantKey::TagIndex(tag_hash));
        let ids = env.storage().persistent().get(&key);
        if ids.is_some() {
            Self::bump(env, &key);
        }
        ids.unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_tag_index(env: &Env, tag_hash: u32, grant_ids: &Vec<u64>) {
        let key = DataKey::Grant(GrantKey::TagIndex(tag_hash));
        env.storage().persistent().set(&key, grant_ids);
        Self::bump(env, &key);
    }

    pub fn get_category_list(env: &Env) -> Vec<GrantCategory> {
        let key = DataKey::Grant(GrantKey::CategoryList);
        let categories = env.storage().persistent().get(&key);
        if categories.is_some() {
            Self::bump(env, &key);
        }
        categories.unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_category_list(env: &Env, categories: &Vec<GrantCategory>) {
        let key = DataKey::Grant(GrantKey::CategoryList);
        env.storage().persistent().set(&key, categories);
        Self::bump(env, &key);
    }

    pub fn get_category_index(env: &Env, category_id: u32) -> Vec<u64> {
        let key = DataKey::Grant(GrantKey::CategoryIndex(category_id));
        let ids = env.storage().persistent().get(&key);
        if ids.is_some() {
            Self::bump(env, &key);
        }
        ids.unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_category_index(env: &Env, category_id: u32, grant_ids: &Vec<u64>) {
        let key = DataKey::Grant(GrantKey::CategoryIndex(category_id));
        env.storage().persistent().set(&key, grant_ids);
        Self::bump(env, &key);
    }

    // ── Issue #577: Grant Renewal Module ──────────────────────────────────────

    pub fn get_renewal_proposal(env: &Env, original_grant_id: u64) -> Option<RenewalProposal> {
        let key = DataKey::Grant(GrantKey::Renewal(original_grant_id));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_renewal_proposal(env: &Env, proposal: &RenewalProposal) {
        let key = DataKey::Grant(GrantKey::Renewal(proposal.original_grant_id));
        env.storage().persistent().set(&key, proposal);
        Self::bump(env, &key);
    }

    pub fn get_renewal_history(env: &Env, grant_id: u64) -> Option<u64> {
        let key = DataKey::Grant(GrantKey::RenewalHistory(grant_id));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_renewal_history(env: &Env, grant_id: u64, original_grant_id: u64) {
        let key = DataKey::Grant(GrantKey::RenewalHistory(grant_id));
        env.storage().persistent().set(&key, &original_grant_id);
        Self::bump(env, &key);
    }

    // ── Issue #576: Token Swap ────────────────────────────────────────────────

    pub fn get_dex_config(env: &Env) -> Option<DexConfig> {
        env.storage().persistent().get(&DataKey::DexConfig)
    }

    pub fn set_dex_config(env: &Env, config: &DexConfig) {
        env.storage().persistent().set(&DataKey::DexConfig, config);
    }

    // ── Issue #581: Milestone Checklist ──────────────────────────────────────

    pub fn get_milestone_checklist(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Option<Vec<AcceptanceCriteria>> {
        env.storage()
            .persistent()
            .get(&DataKey::Milestone(MilestoneKey::Checklist(
                grant_id,
                milestone_idx,
            )))
    }

    pub fn set_milestone_checklist(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        criteria: &Vec<AcceptanceCriteria>,
    ) {
        let key = DataKey::Milestone(MilestoneKey::Checklist(grant_id, milestone_idx));
        env.storage().persistent().set(&key, criteria);
        Self::bump(env, &key);
    }

    pub fn get_checklist_submission(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Option<ChecklistSubmission> {
        env.storage()
            .persistent()
            .get(&DataKey::Milestone(MilestoneKey::Submission(
                grant_id,
                milestone_idx,
            )))
    }

    pub fn remove_checklist_submission(env: &Env, grant_id: u64, milestone_idx: u32) {
        env.storage()
            .persistent()
            .remove(&DataKey::Milestone(MilestoneKey::Submission(
                grant_id,
                milestone_idx,
            )));
    }

    pub fn set_checklist_submission(env: &Env, submission: &ChecklistSubmission) {
        let key = DataKey::Milestone(MilestoneKey::Submission(
            submission.grant_id,
            submission.milestone_idx,
        ));
        env.storage().persistent().set(&key, submission);
        Self::bump(env, &key);
    }

    // ── Issue #589: Scoring ───────────────────────────────────────────────────

    pub fn next_rubric_id(env: &Env) -> u32 {
        let mut id: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::ScoringRubricCounter)
            .unwrap_or(0);
        id += 1;
        env.storage()
            .persistent()
            .set(&DataKey::ScoringRubricCounter, &id);
        id
    }

    pub fn get_rubric_counter(env: &Env) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::ScoringRubricCounter)
            .unwrap_or(0)
    }

    pub fn get_scoring_rubric(env: &Env, rubric_id: u32) -> Option<ScoringRubric> {
        env.storage()
            .persistent()
            .get(&DataKey::ScoringRubric(rubric_id))
    }

    pub fn set_scoring_rubric(env: &Env, rubric: &ScoringRubric) {
        env.storage()
            .persistent()
            .set(&DataKey::ScoringRubric(rubric.id), rubric);
    }

    // ── Issue #594: Circuit Breaker ───────────────────────────────────────────

    pub fn get_breaker_state(env: &Env, module: &ProtocolModule) -> Option<BreakerState> {
        env.storage()
            .persistent()
            .get(&DataKey::BreakerState(module.clone()))
    }

    pub fn set_breaker_state(env: &Env, state: &BreakerState) {
        env.storage()
            .persistent()
            .set(&DataKey::BreakerState(state.module.clone()), state);
    }

    pub fn remove_breaker(env: &Env, module: &ProtocolModule) {
        env.storage()
            .persistent()
            .remove(&DataKey::BreakerState(module.clone()));
    }

    // ── Issue #545: Merkle commitments ───────────────────────────────────────

    pub fn get_merkle_commitment(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Option<MerkleCommitment> {
        env.storage()
            .persistent()
            .get(&DataKey::Milestone(MilestoneKey::MerkleCommit(
                grant_id,
                milestone_idx,
            )))
    }

    pub fn set_merkle_commitment(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        commitment: &MerkleCommitment,
    ) {
        let key = DataKey::Milestone(MilestoneKey::MerkleCommit(grant_id, milestone_idx));
        env.storage().persistent().set(&key, commitment);
        Self::bump(env, &key);
    }

    // ── Issue #544: Rate limits ───────────────────────────────────────────────

    pub fn get_rate_limit_record(
        env: &Env,
        address: &Address,
        action: &RateLimitAction,
    ) -> Option<RateLimitRecord> {
        env.storage()
            .persistent()
            .get(&DataKey::RateLimit(address.clone(), action.clone()))
    }

    pub fn set_rate_limit_record(
        env: &Env,
        address: &Address,
        action: &RateLimitAction,
        record: &RateLimitRecord,
    ) {
        let key = DataKey::RateLimit(address.clone(), action.clone());
        env.storage().persistent().set(&key, record);
        Self::bump(env, &key);
    }

    // ── Issue #566: Invoice Billing ───────────────────────────────────────────

    pub fn get_invoice(env: &Env, grant_id: u64, milestone_idx: u32) -> Option<Invoice> {
        env.storage()
            .persistent()
            .get(&DataKey::Milestone(MilestoneKey::Invoice(
                grant_id,
                milestone_idx,
            )))
    }

    pub fn set_invoice(env: &Env, grant_id: u64, milestone_idx: u32, invoice: &Invoice) {
        let key = DataKey::Milestone(MilestoneKey::Invoice(grant_id, milestone_idx));
        env.storage().persistent().set(&key, invoice);
        Self::bump(env, &key);
    }

    // ── Issue #582: Analytics ─────────────────────────────────────────────────

    pub fn get_rolling_window(env: &Env, metric: &Symbol) -> Option<RollingWindow> {
        env.storage()
            .persistent()
            .get(&DataKey::RollingWindow(metric.clone()))
    }

    pub fn set_rolling_window(env: &Env, metric: &Symbol, window: &RollingWindow) {
        let key = DataKey::RollingWindow(metric.clone());
        env.storage().persistent().set(&key, window);
        Self::bump(env, &key);
    }

    pub fn get_analytics_snapshot(env: &Env) -> Option<AnalyticsSnapshot> {
        env.storage().persistent().get(&DataKey::AnalyticsSnapshot)
    }

    pub fn set_analytics_snapshot(env: &Env, snapshot: &AnalyticsSnapshot) {
        env.storage()
            .persistent()
            .set(&DataKey::AnalyticsSnapshot, snapshot);
    }

    // ── Issue #596: Dynamic Params ────────────────────────────────────────────

    pub fn get_param(env: &Env, key: &Symbol) -> Option<ParamRecord> {
        env.storage().persistent().get(&DataKey::Param(key.clone()))
    }

    pub fn set_param(env: &Env, key: &Symbol, record: &ParamRecord) {
        let data_key = DataKey::Param(key.clone());
        env.storage().persistent().set(&data_key, record);
        Self::bump(env, &data_key);

        let mut keys = Self::list_param_keys(env);
        if !keys.contains(key.clone()) {
            keys.push_back(key.clone());
            env.storage().persistent().set(&DataKey::ParamKeys, &keys);
        }
        Self::bump(env, &DataKey::ParamKeys);
    }

    pub fn get_param_history(env: &Env, key: &Symbol) -> Vec<ParamRecord> {
        env.storage()
            .persistent()
            .get(&DataKey::ParamHistory(key.clone()))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_param_history(env: &Env, key: &Symbol, history: &Vec<ParamRecord>) {
        let data_key = DataKey::ParamHistory(key.clone());
        env.storage().persistent().set(&data_key, history);
        Self::bump(env, &data_key);
    }

    pub fn list_param_keys(env: &Env) -> Vec<Symbol> {
        env.storage()
            .persistent()
            .get(&DataKey::ParamKeys)
            .unwrap_or_else(|| Vec::new(env))
    }

    // ── Issue #593: RBAC ──────────────────────────────────────────────────────

    pub fn get_role_assignment(
        env: &Env,
        address: &Address,
        role: &Role,
    ) -> Option<RoleAssignment> {
        env.storage()
            .persistent()
            .get(&DataKey::RoleAssignment(address.clone(), role.clone()))
    }

    pub fn set_role_assignment(
        env: &Env,
        address: &Address,
        role: &Role,
        assignment: &RoleAssignment,
    ) {
        let key = DataKey::RoleAssignment(address.clone(), role.clone());
        env.storage().persistent().set(&key, assignment);
        Self::bump(env, &key);
    }

    pub fn get_role_members(env: &Env, role: &Role) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::RoleMembers(role.clone()))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_role_members(env: &Env, role: &Role, members: &Vec<Address>) {
        let key = DataKey::RoleMembers(role.clone());
        env.storage().persistent().set(&key, members);
        Self::bump(env, &key);
    }

    // ── Crowdfund Module ──────────────────────────────────────────────────────

    pub fn next_crowdfund_id(env: &Env) -> u64 {
        let mut id: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::Crowdfund(CrowdfundKey::Counter))
            .unwrap_or(0);
        id += 1;
        env.storage()
            .persistent()
            .set(&DataKey::Crowdfund(CrowdfundKey::Counter), &id);
        id
    }

    pub fn get_crowdfund_campaign(env: &Env, id: u64) -> Option<CrowdfundCampaign> {
        let key = DataKey::Crowdfund(CrowdfundKey::Campaign(id));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_crowdfund_campaign(env: &Env, campaign: &CrowdfundCampaign) {
        let key = DataKey::Crowdfund(CrowdfundKey::Campaign(campaign.id));
        env.storage().persistent().set(&key, campaign);
        Self::bump(env, &key);
    }

    pub fn get_crowdfund_pledge(
        env: &Env,
        campaign_id: u64,
        backer: &Address,
    ) -> Option<CrowdfundPledge> {
        let key = DataKey::Crowdfund(CrowdfundKey::Pledge(campaign_id, backer.clone()));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_crowdfund_pledge(env: &Env, pledge: &CrowdfundPledge) {
        let key = DataKey::Crowdfund(CrowdfundKey::Pledge(
            pledge.campaign_id,
            pledge.backer.clone(),
        ));
        env.storage().persistent().set(&key, pledge);
        Self::bump(env, &key);
    }

    pub fn get_crowdfund_backers(env: &Env, campaign_id: u64) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::Crowdfund(CrowdfundKey::Backers(campaign_id)))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_crowdfund_backers(env: &Env, campaign_id: u64, backers: &Vec<Address>) {
        let key = DataKey::Crowdfund(CrowdfundKey::Backers(campaign_id));
        env.storage().persistent().set(&key, backers);
        Self::bump(env, &key);
    }

    // ── Issue #579: IP License Tracking ──────────────────────────────────────

    pub fn get_license_record(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Option<LicenseRecord> {
        let key = DataKey::Milestone(MilestoneKey::License(grant_id, milestone_idx));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_license_record(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        record: &LicenseRecord,
    ) {
        let key = DataKey::Milestone(MilestoneKey::License(grant_id, milestone_idx));
        env.storage().persistent().set(&key, record);
        Self::bump(env, &key);
    }

    // ── Issue #592: Multi-Recipient Payment Splitting ─────────────────────────

    pub fn get_payment_split(env: &Env, grant_id: u64, milestone_idx: u32) -> Option<PaymentSplit> {
        let key = DataKey::Milestone(MilestoneKey::PaymentSplit(grant_id, milestone_idx));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_payment_split(env: &Env, grant_id: u64, milestone_idx: u32, split: &PaymentSplit) {
        let key = DataKey::Milestone(MilestoneKey::PaymentSplit(grant_id, milestone_idx));
        env.storage().persistent().set(&key, split);
        Self::bump(env, &key);
    }

    // ── Issue #578: Cross-Protocol Grant Syndication ─────────────────────────

    pub fn get_syndicate_grant(env: &Env, grant_id: u64) -> Option<SyndicateGrant> {
        let key = DataKey::Grant(GrantKey::Syndicate(grant_id));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_syndicate_grant(env: &Env, grant_id: u64, syndicate: &SyndicateGrant) {
        let key = DataKey::Grant(GrantKey::Syndicate(grant_id));
        env.storage().persistent().set(&key, syndicate);
        Self::bump(env, &key);
    }

    pub fn get_syndicate_member(
        env: &Env,
        grant_id: u64,
        member: &Address,
    ) -> Option<SyndicateMember> {
        let key = DataKey::Grant(GrantKey::SyndicateMember(grant_id, member.clone()));
        let result = env.storage().persistent().get(&key);
        if result.is_some() {
            Self::bump(env, &key);
        }
        result
    }

    pub fn set_syndicate_member(
        env: &Env,
        grant_id: u64,
        member: &Address,
        record: &SyndicateMember,
    ) {
        let key = DataKey::Grant(GrantKey::SyndicateMember(grant_id, member.clone()));
        env.storage().persistent().set(&key, record);
        Self::bump(env, &key);
    }

    pub fn remove_syndicate_member(env: &Env, grant_id: u64, member: &Address) {
        env.storage()
            .persistent()
            .remove(&DataKey::Grant(GrantKey::SyndicateMember(
                grant_id,
                member.clone(),
            )));
    }

    pub fn get_syndicate_member_index(env: &Env, grant_id: u64) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::Grant(GrantKey::SyndicateMembers(grant_id)))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_syndicate_member_index(env: &Env, grant_id: u64, members: &Vec<Address>) {
        let key = DataKey::Grant(GrantKey::SyndicateMembers(grant_id));
        env.storage().persistent().set(&key, members);
        Self::bump(env, &key);
    }

    pub fn set_syndicate_payouts(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        payouts: &Vec<(Address, i128)>,
    ) {
        let key = DataKey::Grant(GrantKey::SyndicatePayouts(grant_id, milestone_idx));
        env.storage().persistent().set(&key, payouts);
        Self::bump(env, &key);
    }

    pub fn get_syndicate_payouts(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Vec<(Address, i128)> {
        let key = DataKey::Grant(GrantKey::SyndicatePayouts(grant_id, milestone_idx));
        env.storage()
            .persistent()
            .get(&key)
            .unwrap_or(Vec::new(env))
    }

    // ── Issue #591: Grant Specification Versioning ───────────────────────────

    pub fn get_grant_version(env: &Env, grant_id: u64, version: u32) -> Option<GrantVersion> {
        let key = DataKey::Grant(GrantKey::SpecVersion(grant_id, version));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_grant_version(env: &Env, grant_id: u64, version: u32, snapshot: &GrantVersion) {
        let key = DataKey::Grant(GrantKey::SpecVersion(grant_id, version));
        env.storage().persistent().set(&key, snapshot);
        Self::bump(env, &key);
    }

    pub fn get_current_version(env: &Env, grant_id: u64) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::Grant(GrantKey::CurrentVersion(grant_id)))
            .unwrap_or(0)
    }

    pub fn set_current_version(env: &Env, grant_id: u64, version: u32) {
        let key = DataKey::Grant(GrantKey::CurrentVersion(grant_id));
        env.storage().persistent().set(&key, &version);
        Self::bump(env, &key);
    }

    pub fn get_amendment(env: &Env, grant_id: u64, version: u32) -> Option<Amendment> {
        env.storage()
            .persistent()
            .get(&DataKey::Grant(GrantKey::Amendment(grant_id, version)))
    }

    pub fn set_amendment(env: &Env, grant_id: u64, version: u32, amendment: &Amendment) {
        let key = DataKey::Grant(GrantKey::Amendment(grant_id, version));
        env.storage().persistent().set(&key, amendment);
        Self::bump(env, &key);
    }

    pub fn get_amendment_history(env: &Env, grant_id: u64) -> Vec<u32> {
        env.storage()
            .persistent()
            .get(&DataKey::Grant(GrantKey::AmendmentHistory(grant_id)))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_amendment_history(env: &Env, grant_id: u64, history: &Vec<u32>) {
        let key = DataKey::Grant(GrantKey::AmendmentHistory(grant_id));
        env.storage().persistent().set(&key, history);
        Self::bump(env, &key);
    }

    // ── Issue #568: Grant Transfer ────────────────────────────────────────────

    pub fn get_transfer_proposal(
        env: &Env,
        grant_id: u64,
        role: &TransferableRole,
    ) -> Option<TransferProposal> {
        let key = DataKey::Grant(GrantKey::Transfer(grant_id, role.clone()));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_transfer_proposal(
        env: &Env,
        grant_id: u64,
        role: &TransferableRole,
        proposal: &TransferProposal,
    ) {
        let key = DataKey::Grant(GrantKey::Transfer(grant_id, role.clone()));
        env.storage().persistent().set(&key, proposal);
        Self::bump(env, &key);
    }

    pub fn remove_transfer_proposal(env: &Env, grant_id: u64, role: &TransferableRole) {
        env.storage()
            .persistent()
            .remove(&DataKey::Grant(GrantKey::Transfer(grant_id, role.clone())));
    }

    // ── Issue #583: Typed Evidence Schemas ───────────────────────────────────

    pub fn get_evidence_schema(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Option<EvidenceSchema> {
        let key = DataKey::Milestone(MilestoneKey::EvidenceSchema(grant_id, milestone_idx));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_evidence_schema(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        schema: &EvidenceSchema,
    ) {
        let key = DataKey::Milestone(MilestoneKey::EvidenceSchema(grant_id, milestone_idx));
        env.storage().persistent().set(&key, schema);
        Self::bump(env, &key);
    }

    pub fn get_structured_evidence(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Option<StructuredEvidence> {
        let key = DataKey::Milestone(MilestoneKey::StructuredEvidence(grant_id, milestone_idx));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_structured_evidence(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        evidence: &StructuredEvidence,
    ) {
        let key = DataKey::Milestone(MilestoneKey::StructuredEvidence(grant_id, milestone_idx));
        env.storage().persistent().set(&key, evidence);
        Self::bump(env, &key);
    }

    // ── Issue #590: Public Review ─────────────────────────────────────────────

    pub fn get_public_reviews(env: &Env, grant_id: u64, milestone_idx: u32) -> Vec<PublicReview> {
        env.storage()
            .persistent()
            .get(&DataKey::Milestone(MilestoneKey::PublicReviews(
                grant_id,
                milestone_idx,
            )))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_public_reviews(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        reviews: &Vec<PublicReview>,
    ) {
        let key = DataKey::Milestone(MilestoneKey::PublicReviews(grant_id, milestone_idx));
        env.storage().persistent().set(&key, reviews);
        Self::bump(env, &key);
    }

    pub fn get_public_reviewer_record(
        env: &Env,
        reviewer: &Address,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Option<PublicReview> {
        env.storage()
            .persistent()
            .get(&DataKey::Milestone(MilestoneKey::ReviewerRecord(
                reviewer.clone(),
                grant_id,
                milestone_idx,
            )))
    }

    pub fn set_public_reviewer_record(
        env: &Env,
        reviewer: &Address,
        grant_id: u64,
        milestone_idx: u32,
        review: &PublicReview,
    ) {
        let key = DataKey::Milestone(MilestoneKey::ReviewerRecord(
            reviewer.clone(),
            grant_id,
            milestone_idx,
        ));
        env.storage().persistent().set(&key, review);
        Self::bump(env, &key);
    }

    // ── Issue #595: Milestone DAG ─────────────────────────────────────────────

    pub fn get_milestone_dag(env: &Env, grant_id: u64) -> Option<MilestoneDag> {
        let key = DataKey::Milestone(MilestoneKey::Dag(grant_id));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_milestone_dag(env: &Env, grant_id: u64, dag: &MilestoneDag) {
        let key = DataKey::Milestone(MilestoneKey::Dag(grant_id));
        env.storage().persistent().set(&key, dag);
        Self::bump(env, &key);
    }

    // ── Issue #570: Milestone NFT ─────────────────────────────────────────────

    pub fn next_nft_id(env: &Env) -> u32 {
        let mut id: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::Milestone(MilestoneKey::NftCounter))
            .unwrap_or(0);
        id += 1;
        env.storage()
            .persistent()
            .set(&DataKey::Milestone(MilestoneKey::NftCounter), &id);
        id
    }

    pub fn get_milestone_nft(env: &Env, grant_id: u64, milestone_idx: u32) -> Option<MilestoneNft> {
        let key = DataKey::Milestone(MilestoneKey::Nft(grant_id, milestone_idx));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_milestone_nft(env: &Env, nft: &MilestoneNft) {
        let key = DataKey::Milestone(MilestoneKey::Nft(nft.grant_id, nft.milestone_idx));
        env.storage().persistent().set(&key, nft);
        Self::bump(env, &key);
    }

    pub fn get_nft_by_token_id(env: &Env, token_id: u32) -> Option<MilestoneNft> {
        let index: Option<(u64, u32)> = env
            .storage()
            .persistent()
            .get(&DataKey::Milestone(MilestoneKey::NftTokenIndex(token_id)));
        index.and_then(|(grant_id, milestone_idx)| {
            Self::get_milestone_nft(env, grant_id, milestone_idx)
        })
    }

    pub fn set_nft_token_index(env: &Env, token_id: u32, grant_id: u64, milestone_idx: u32) {
        let key = DataKey::Milestone(MilestoneKey::NftTokenIndex(token_id));
        env.storage()
            .persistent()
            .set(&key, &(grant_id, milestone_idx));
        Self::bump(env, &key);
    }

    pub fn get_nfts_by_owner(env: &Env, owner: &Address) -> Vec<u32> {
        env.storage()
            .persistent()
            .get(&DataKey::Milestone(MilestoneKey::NftsByOwner(
                owner.clone(),
            )))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_nfts_by_owner(env: &Env, owner: &Address, token_ids: &Vec<u32>) {
        let key = DataKey::Milestone(MilestoneKey::NftsByOwner(owner.clone()));
        env.storage().persistent().set(&key, token_ids);
        Self::bump(env, &key);
    }

    // ── Issue #565: Contributor Portfolio Grant Index ────────────────────────

    pub fn get_contributor_grant_ids(env: &Env, contributor: &Address) -> Vec<u64> {
        env.storage()
            .persistent()
            .get(&DataKey::User(UserKey::GrantIds(contributor.clone())))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn push_contributor_grant_id(env: &Env, contributor: &Address, grant_id: u64) {
        let key = DataKey::User(UserKey::GrantIds(contributor.clone()));
        let mut ids: Vec<u64> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or_else(|| Vec::new(env));
        if !ids.contains(grant_id) {
            ids.push_back(grant_id);
            env.storage().persistent().set(&key, &ids);
            Self::bump(env, &key);
        }
    }

    // ── Issue #569: Referral System ──────────────────────────────────────────

    pub fn get_referral_code(env: &Env, code_hash: &Bytes) -> Option<ReferralCode> {
        env.storage()
            .persistent()
            .get(&DataKey::ReferralCode(code_hash.clone()))
    }

    pub fn set_referral_code(env: &Env, code: &ReferralCode) {
        let key = DataKey::ReferralCode(code.code_hash.clone());
        env.storage().persistent().set(&key, code);
        Self::bump(env, &key);
    }

    pub fn get_referral_record(env: &Env, referred: &Address) -> Option<ReferralRecord> {
        env.storage()
            .persistent()
            .get(&DataKey::ReferralRecord(referred.clone()))
    }

    pub fn set_referral_record(env: &Env, record: &ReferralRecord) {
        let key = DataKey::ReferralRecord(record.referred.clone());
        env.storage().persistent().set(&key, record);
        Self::bump(env, &key);
    }

    pub fn get_referral_rewards(env: &Env, referrer: &Address, token: &Address) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::ReferralRewards(referrer.clone(), token.clone()))
            .unwrap_or(0)
    }

    pub fn set_referral_rewards(env: &Env, referrer: &Address, token: &Address, amount: i128) {
        let key = DataKey::ReferralRewards(referrer.clone(), token.clone());
        env.storage().persistent().set(&key, &amount);
        Self::bump(env, &key);
    }

    // ── Issue #572: Deadline Extension Requests ──────────────────────────────

    pub fn get_extension_request(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Option<ExtensionRequest> {
        env.storage()
            .persistent()
            .get(&DataKey::Milestone(MilestoneKey::Extension(
                grant_id,
                milestone_idx,
            )))
    }

    pub fn set_extension_request(env: &Env, req: &ExtensionRequest) {
        let key = DataKey::Milestone(MilestoneKey::Extension(req.grant_id, req.milestone_idx));
        env.storage().persistent().set(&key, req);
        Self::bump(env, &key);
    }

    pub fn remove_extension_request(env: &Env, grant_id: u64, milestone_idx: u32) {
        env.storage()
            .persistent()
            .remove(&DataKey::Milestone(MilestoneKey::Extension(
                grant_id,
                milestone_idx,
            )));
    }

    pub fn get_extension_history(env: &Env, grant_id: u64) -> Vec<ExtensionRequest> {
        env.storage()
            .persistent()
            .get(&DataKey::Milestone(MilestoneKey::ExtensionHistory(
                grant_id,
            )))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn push_extension_history(env: &Env, req: &ExtensionRequest) {
        let key = DataKey::Milestone(MilestoneKey::ExtensionHistory(req.grant_id));
        let mut history = Self::get_extension_history(env, req.grant_id);
        history.push_back(req.clone());
        env.storage().persistent().set(&key, &history);
        Self::bump(env, &key);
    }

    // ── Issue #573: Community Arbitration Pool ───────────────────────────────

    pub fn get_arbiter_pool(env: &Env) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::Arbitration(ArbitrationKey::Pool))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_arbiter_pool(env: &Env, pool: &Vec<Address>) {
        let key = DataKey::Arbitration(ArbitrationKey::Pool);
        env.storage().persistent().set(&key, pool);
        Self::bump(env, &key);
    }

    pub fn get_arbiter(env: &Env, address: &Address) -> Option<Arbiter> {
        env.storage()
            .persistent()
            .get(&DataKey::Arbitration(ArbitrationKey::Arbiter(
                address.clone(),
            )))
    }

    pub fn set_arbiter(env: &Env, arbiter: &Arbiter) {
        let key = DataKey::Arbitration(ArbitrationKey::Arbiter(arbiter.address.clone()));
        env.storage().persistent().set(&key, arbiter);
        Self::bump(env, &key);
    }

    pub fn get_arbiter_pool_token(env: &Env) -> Option<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::Arbitration(ArbitrationKey::PoolToken))
    }

    pub fn set_arbiter_pool_token(env: &Env, token: &Address) {
        env.storage()
            .persistent()
            .set(&DataKey::Arbitration(ArbitrationKey::PoolToken), token);
    }

    pub fn get_arbiter_active_cases(env: &Env, arbiter: &Address) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::Arbitration(ArbitrationKey::ActiveCases(
                arbiter.clone(),
            )))
            .unwrap_or(0)
    }

    pub fn set_arbiter_active_cases(env: &Env, arbiter: &Address, count: u32) {
        let key = DataKey::Arbitration(ArbitrationKey::ActiveCases(arbiter.clone()));
        env.storage().persistent().set(&key, &count);
        Self::bump(env, &key);
    }

    pub fn get_arbiter_pending_settlements(env: &Env, arbiter: &Address) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::Arbitration(ArbitrationKey::PendingSettlements(
                arbiter.clone(),
            )))
            .unwrap_or(0)
    }

    pub fn set_arbiter_pending_settlements(env: &Env, arbiter: &Address, count: u32) {
        let key = DataKey::Arbitration(ArbitrationKey::PendingSettlements(arbiter.clone()));
        env.storage().persistent().set(&key, &count);
        Self::bump(env, &key);
    }

    pub fn next_arbitration_case_id(env: &Env) -> u32 {
        let mut id: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::Arbitration(ArbitrationKey::CaseCounter))
            .unwrap_or(0);
        id += 1;
        env.storage()
            .persistent()
            .set(&DataKey::Arbitration(ArbitrationKey::CaseCounter), &id);
        id
    }

    pub fn get_arbitration_case(env: &Env, case_id: u32) -> Option<ArbitrationCase> {
        env.storage()
            .persistent()
            .get(&DataKey::Arbitration(ArbitrationKey::Case(case_id)))
    }

    pub fn set_arbitration_case(env: &Env, case: &ArbitrationCase) {
        let key = DataKey::Arbitration(ArbitrationKey::Case(case.id));
        env.storage().persistent().set(&key, case);
        Self::bump(env, &key);
    }

    pub fn get_case_id_by_dispute(env: &Env, dispute_id: u32) -> Option<u32> {
        env.storage()
            .persistent()
            .get(&DataKey::Arbitration(ArbitrationKey::CaseByDispute(
                dispute_id,
            )))
    }

    pub fn set_case_id_by_dispute(env: &Env, dispute_id: u32, case_id: u32) {
        let key = DataKey::Arbitration(ArbitrationKey::CaseByDispute(dispute_id));
        env.storage().persistent().set(&key, &case_id);
        Self::bump(env, &key);
    }

    pub fn is_arbitration_settled(env: &Env, case_id: u32) -> bool {
        env.storage()
            .persistent()
            .get(&DataKey::Arbitration(ArbitrationKey::Settled(case_id)))
            .unwrap_or(false)
    }

    pub fn set_arbitration_settled(env: &Env, case_id: u32) {
        env.storage().persistent().set(
            &DataKey::Arbitration(ArbitrationKey::Settled(case_id)),
            &true,
        );
    }

    pub fn get_arbiter_vote(env: &Env, case_id: u32, arbiter: &Address) -> Option<ArbiterVote> {
        env.storage()
            .persistent()
            .get(&DataKey::Arbitration(ArbitrationKey::Vote(
                case_id,
                arbiter.clone(),
            )))
    }

    pub fn set_arbiter_vote(env: &Env, case_id: u32, vote: &ArbiterVote) {
        let key = DataKey::Arbitration(ArbitrationKey::Vote(case_id, vote.arbiter.clone()));
        env.storage().persistent().set(&key, vote);
        Self::bump(env, &key);
    }

    // ── Issue #574: Performance Bonds ────────────────────────────────────────

    pub fn get_performance_bond(env: &Env, grant_id: u64) -> Option<PerformanceBond> {
        env.storage()
            .persistent()
            .get(&DataKey::Bond(BondKey::Bond(grant_id)))
    }

    pub fn set_performance_bond(env: &Env, bond: &PerformanceBond) {
        let key = DataKey::Bond(BondKey::Bond(bond.grant_id));
        env.storage().persistent().set(&key, bond);
        Self::bump(env, &key);
    }

    pub fn next_bond_id(env: &Env) -> u32 {
        let mut id: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::Bond(BondKey::Counter))
            .unwrap_or(0);
        id += 1;
        env.storage()
            .persistent()
            .set(&DataKey::Bond(BondKey::Counter), &id);
        id
    }

    pub fn get_bond_grant(env: &Env, bond_id: u32) -> Option<u64> {
        env.storage()
            .persistent()
            .get(&DataKey::Bond(BondKey::BondGrant(bond_id)))
    }

    pub fn set_bond_grant(env: &Env, bond_id: u32, grant_id: u64) {
        let key = DataKey::Bond(BondKey::BondGrant(bond_id));
        env.storage().persistent().set(&key, &grant_id);
        Self::bump(env, &key);
    }

    pub fn get_bond_claim(env: &Env, bond_id: u32) -> Option<BondClaim> {
        env.storage()
            .persistent()
            .get(&DataKey::Bond(BondKey::BondClaim(bond_id)))
    }

    pub fn set_bond_claim(env: &Env, claim: &BondClaim) {
        let key = DataKey::Bond(BondKey::BondClaim(claim.bond_id));
        env.storage().persistent().set(&key, claim);
        Self::bump(env, &key);
    }

    // ── Issue #564: Collateral Escrow ─────────────────────────────────────────

    pub fn get_collateral_requirement(env: &Env, grant_id: u64) -> Option<CollateralRequirement> {
        let key = DataKey::Collateral(CollateralKey::Requirement(grant_id));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_collateral_requirement(env: &Env, grant_id: u64, req: &CollateralRequirement) {
        let key = DataKey::Collateral(CollateralKey::Requirement(grant_id));
        env.storage().persistent().set(&key, req);
        Self::bump(env, &key);
    }

    pub fn get_collateral_deposit(
        env: &Env,
        grant_id: u64,
        contributor: &Address,
    ) -> Option<CollateralDeposit> {
        let key = DataKey::Collateral(CollateralKey::Deposit(grant_id, contributor.clone()));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_collateral_deposit(
        env: &Env,
        grant_id: u64,
        contributor: &Address,
        deposit: &CollateralDeposit,
    ) {
        let key = DataKey::Collateral(CollateralKey::Deposit(grant_id, contributor.clone()));
        env.storage().persistent().set(&key, deposit);
        Self::bump(env, &key);
    }

    // ── Issue #512: Whitelist ─────────────────────────────────────────────────

    pub fn get_whitelist_entries(env: &Env, scope: &WhitelistScope) -> Vec<WhitelistEntry> {
        env.storage()
            .persistent()
            .get(&DataKey::WhitelistEntries(scope.clone()))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_whitelist_entries(env: &Env, scope: &WhitelistScope, entries: &Vec<WhitelistEntry>) {
        let key = DataKey::WhitelistEntries(scope.clone());
        env.storage().persistent().set(&key, entries);
        Self::bump(env, &key);
    }

    pub fn push_whitelist_entry(env: &Env, scope: &WhitelistScope, entry: &WhitelistEntry) {
        let mut entries = Self::get_whitelist_entries(env, scope);
        entries.push_back(entry.clone());
        Self::set_whitelist_entries(env, scope, &entries);
    }

    pub fn get_whitelist_mode(env: &Env, scope: &WhitelistScope) -> Option<WhitelistMode> {
        env.storage()
            .persistent()
            .get(&DataKey::WhitelistMode(scope.clone()))
    }

    pub fn set_whitelist_mode(env: &Env, scope: &WhitelistScope, mode: WhitelistMode) {
        let key = DataKey::WhitelistMode(scope.clone());
        env.storage().persistent().set(&key, &mode);
        Self::bump(env, &key);
    }

    // ── Issue #598: Funder Report ─────────────────────────────────────────────

    pub fn get_funder_grant_index(env: &Env, funder: &Address) -> Vec<u64> {
        env.storage()
            .persistent()
            .get(&DataKey::User(UserKey::FunderGrants(funder.clone())))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn push_funder_grant_index(env: &Env, funder: &Address, grant_id: u64) {
        let key = DataKey::User(UserKey::FunderGrants(funder.clone()));
        let mut ids: Vec<u64> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or_else(|| Vec::new(env));
        if !ids.contains(grant_id) {
            ids.push_back(grant_id);
            env.storage().persistent().set(&key, &ids);
            Self::bump(env, &key);
        }
    }

    pub fn get_matching_contribution(env: &Env, funder: &Address) -> Option<i128> {
        env.storage()
            .persistent()
            .get(&DataKey::User(UserKey::MatchingContrib(funder.clone())))
    }

    pub fn get_grant_counter(env: &Env) -> u64 {
        env.storage()
            .persistent()
            .get(&DataKey::Grant(GrantKey::Counter))
            .unwrap_or(0)
    }

    // ── Issue #587: Fork Record ───────────────────────────────────────────────

    pub fn get_fork_record(env: &Env, grant_id: u64) -> Option<super::super::types::ForkRecord> {
        env.storage()
            .persistent()
            .get(&DataKey::Grant(GrantKey::Fork(grant_id)))
    }

    pub fn set_fork_record(env: &Env, grant_id: u64, record: &super::super::types::ForkRecord) {
        env.storage()
            .persistent()
            .set(&DataKey::Grant(GrantKey::Fork(grant_id)), record);
    }

    pub fn get_fork_children(env: &Env, grant_id: u64) -> Vec<u64> {
        env.storage()
            .persistent()
            .get(&DataKey::Grant(GrantKey::ForkChildren(grant_id)))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_fork_children(env: &Env, grant_id: u64, children: &Vec<u64>) {
        env.storage()
            .persistent()
            .set(&DataKey::Grant(GrantKey::ForkChildren(grant_id)), children);
    }

    // ── Issue #613: Conditional Release Conditions ────────────────────────

    pub fn get_release_conditions(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Vec<ReleaseCondition> {
        env.storage()
            .persistent()
            .get(&DataKey::ConditionalRelease(
                ConditionalReleaseKey::Conditions(grant_id, milestone_idx),
            ))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_release_conditions(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        conditions: &Vec<ReleaseCondition>,
    ) {
        let key =
            DataKey::ConditionalRelease(ConditionalReleaseKey::Conditions(grant_id, milestone_idx));
        env.storage().persistent().set(&key, conditions);
        Self::bump(env, &key);
    }

    // ── Issue #612: Auto-Approve Config ──────────────────────────────────

    pub fn get_auto_approve_config(env: &Env, grant_id: u64) -> Option<AutoApproveConfig> {
        let key = DataKey::AutoApprove(AutoApproveKey::Config(grant_id));
        env.storage().persistent().get(&key)
    }

    pub fn set_auto_approve_config(env: &Env, grant_id: u64, config: &AutoApproveConfig) {
        let key = DataKey::AutoApprove(AutoApproveKey::Config(grant_id));
        env.storage().persistent().set(&key, config);
        Self::bump(env, &key);
    }

    pub fn get_auto_approve_record(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
    ) -> Option<AutoApproveRecord> {
        env.storage()
            .persistent()
            .get(&DataKey::AutoApprove(AutoApproveKey::Record(
                grant_id,
                milestone_idx,
            )))
    }

    pub fn set_auto_approve_record(
        env: &Env,
        grant_id: u64,
        milestone_idx: u32,
        record: &AutoApproveRecord,
    ) {
        let key = DataKey::AutoApprove(AutoApproveKey::Record(grant_id, milestone_idx));
        env.storage().persistent().set(&key, record);
        Self::bump(env, &key);
    }

    // ── Issue #618: Grant Timers ─────────────────────────────────────────

    pub fn get_grant_timers(env: &Env, grant_id: u64) -> Vec<TimerRecord> {
        env.storage()
            .persistent()
            .get(&DataKey::GrantTimer(GrantTimerKey::Timers(grant_id)))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_grant_timers(env: &Env, grant_id: u64, timers: &Vec<TimerRecord>) {
        let key = DataKey::GrantTimer(GrantTimerKey::Timers(grant_id));
        env.storage().persistent().set(&key, timers);
        Self::bump(env, &key);
    }

    // ── Waitlist Module ───────────────────────────────────────────────────────

    pub fn get_waitlist_config(env: &Env, grant_id: u64) -> Option<WaitlistConfig> {
        env.storage()
            .persistent()
            .get(&DataKey::Waitlist(WaitlistKey::Config(grant_id)))
    }

    pub fn set_waitlist_config(env: &Env, grant_id: u64, config: &WaitlistConfig) {
        let key = DataKey::Waitlist(WaitlistKey::Config(grant_id));
        env.storage().persistent().set(&key, config);
        Self::bump(env, &key);
    }

    pub fn get_waitlist_entries(env: &Env, grant_id: u64) -> Vec<WaitlistEntry> {
        env.storage()
            .persistent()
            .get(&DataKey::Waitlist(WaitlistKey::Entries(grant_id)))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn set_waitlist_entries(env: &Env, grant_id: u64, entries: &Vec<WaitlistEntry>) {
        let key = DataKey::Waitlist(WaitlistKey::Entries(grant_id));
        env.storage().persistent().set(&key, entries);
        Self::bump(env, &key);
    }

    // Issue #927: tracks how many waitlist promotions have happened for this
    // grant so promote_next can enforce config.max_slots.
    pub fn get_waitlist_promoted_count(env: &Env, grant_id: u64) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::Waitlist(WaitlistKey::PromotedCount(grant_id)))
            .unwrap_or(0)
    }

    pub fn set_waitlist_promoted_count(env: &Env, grant_id: u64, count: u32) {
        let key = DataKey::Waitlist(WaitlistKey::PromotedCount(grant_id));
        env.storage().persistent().set(&key, &count);
        Self::bump(env, &key);
    }

    // ── Issue #533: Bounty-Mode Grants ───────────────────────────────────────

    pub fn next_bounty_id(env: &Env) -> u64 {
        let key = DataKey::Bounty(BountyKey::Counter);
        let mut id: u64 = env.storage().persistent().get(&key).unwrap_or(0);
        id += 1;
        env.storage().persistent().set(&key, &id);
        id
    }

    pub fn get_bounty(env: &Env, bounty_id: u64) -> Option<BountyGrant> {
        env.storage()
            .persistent()
            .get(&DataKey::Bounty(BountyKey::Data(bounty_id)))
    }

    pub fn set_bounty(env: &Env, bounty: &BountyGrant) {
        let key = DataKey::Bounty(BountyKey::Data(bounty.id));
        env.storage().persistent().set(&key, bounty);
        Self::bump(env, &key);
    }

    pub fn get_bounty_submission(
        env: &Env,
        bounty_id: u64,
        submitter: &Address,
    ) -> Option<BountySubmission> {
        env.storage()
            .persistent()
            .get(&DataKey::Bounty(BountyKey::Submission(
                bounty_id,
                submitter.clone(),
            )))
    }

    pub fn set_bounty_submission(env: &Env, submission: &BountySubmission) {
        let key = DataKey::Bounty(BountyKey::Submission(
            submission.bounty_id,
            submission.submitter.clone(),
        ));
        env.storage().persistent().set(&key, submission);
        Self::bump(env, &key);
    }

    pub fn get_bounty_submitters(env: &Env, bounty_id: u64) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::Bounty(BountyKey::Submitters(bounty_id)))
            .unwrap_or_else(|| Vec::new(env))
    }

    pub fn add_bounty_submitter(env: &Env, bounty_id: u64, submitter: &Address) {
        let key = DataKey::Bounty(BountyKey::Submitters(bounty_id));
        let mut submitters: Vec<Address> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or_else(|| Vec::new(env));
        submitters.push_back(submitter.clone());
        env.storage().persistent().set(&key, &submitters);
        Self::bump(env, &key);
    }

    // ── Issue #681: DAO Governance ────────────────────────────────────────────

    pub fn next_dao_proposal_id(env: &Env) -> u64 {
        let key = DataKey::Dao(DaoKey::Counter);
        let mut id: u64 = env.storage().persistent().get(&key).unwrap_or(0);
        id += 1;
        env.storage().persistent().set(&key, &id);
        id
    }

    pub fn get_dao_proposal(env: &Env, proposal_id: u64) -> Option<DaoProposal> {
        let key = DataKey::Dao(DaoKey::Proposal(proposal_id));
        let v = env.storage().persistent().get(&key);
        if v.is_some() {
            Self::bump(env, &key);
        }
        v
    }

    pub fn set_dao_proposal(env: &Env, proposal: &DaoProposal) {
        let key = DataKey::Dao(DaoKey::Proposal(proposal.id));
        env.storage().persistent().set(&key, proposal);
        Self::bump(env, &key);
    }

    pub fn has_dao_voted(env: &Env, proposal_id: u64, voter: &Address) -> bool {
        env.storage()
            .persistent()
            .has(&DataKey::Dao(DaoKey::Vote(proposal_id, voter.clone())))
    }

    pub fn record_dao_vote(env: &Env, proposal_id: u64, voter: &Address) {
        let key = DataKey::Dao(DaoKey::Vote(proposal_id, voter.clone()));
        env.storage().persistent().set(&key, &true);
        Self::bump(env, &key);
    }

    pub fn is_dao_mode_enabled(env: &Env) -> bool {
        env.storage()
            .persistent()
            .get(&DataKey::Dao(DaoKey::ModeEnabled))
            .unwrap_or(false)
    }

    pub fn set_dao_mode_enabled(env: &Env, enabled: bool) {
        env.storage()
            .persistent()
            .set(&DataKey::Dao(DaoKey::ModeEnabled), &enabled);
    }

    pub fn get_dao_voting_period_ledgers(env: &Env) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::Dao(DaoKey::VotingPeriod))
            .unwrap_or(DEFAULT_DAO_VOTING_PERIOD_LEDGERS)
    }

    pub fn set_dao_voting_period_ledgers(env: &Env, ledgers: u32) {
        env.storage()
            .persistent()
            .set(&DataKey::Dao(DaoKey::VotingPeriod), &ledgers);
    }

    pub fn get_dao_quorum_votes(env: &Env) -> u64 {
        env.storage()
            .persistent()
            .get(&DataKey::Dao(DaoKey::QuorumVotes))
            .unwrap_or(DEFAULT_DAO_QUORUM_VOTES)
    }

    pub fn set_dao_quorum_votes(env: &Env, quorum: u64) {
        env.storage()
            .persistent()
            .set(&DataKey::Dao(DaoKey::QuorumVotes), &quorum);
    }

    // ── Issue #681: Treasury ledger (separate from Storage::get_treasury/
    // set_treasury — see PR description for the design rationale) ─────────────

    pub fn get_treasury_balance(env: &Env, token: &Address) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::TreasuryLedger(TreasuryKey::Balance(
                token.clone(),
            )))
            .unwrap_or(0)
    }

    pub fn set_treasury_balance(env: &Env, token: &Address, balance: i128) {
        let key = DataKey::TreasuryLedger(TreasuryKey::Balance(token.clone()));
        env.storage().persistent().set(&key, &balance);
        Self::bump(env, &key);
    }

    pub fn set_treasury_address(env: &Env, treasury: &Address) {
        env.storage().persistent().set(
            &DataKey::TreasuryLedger(TreasuryKey::ManagerAddress),
            treasury,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::{
        testutils::{storage::Persistent as _, Address as _, Ledger as _},
        Env,
    };

    #[test]
    fn test_global_admin_roundtrip() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract_id, || {
            assert!(Storage::get_global_admin(&env).is_none());

            let admin = Address::generate(&env);
            Storage::set_global_admin(&env, &admin);
            assert_eq!(Storage::get_global_admin(&env).unwrap(), admin);
        });
    }

    #[test]
    fn test_council_roundtrip() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract_id, || {
            assert!(Storage::get_council(&env).is_none());

            let council = Address::generate(&env);
            Storage::set_council(&env, &council);
            assert_eq!(Storage::get_council(&env).unwrap(), council);
        });
    }

    #[test]
    fn test_grant_counter_increments() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract_id, || {
            let id1 = Storage::increment_grant_counter(&env);
            let id2 = Storage::increment_grant_counter(&env);
            let id3 = Storage::increment_grant_counter(&env);
            assert_eq!(id1, 1);
            assert_eq!(id2, 2);
            assert_eq!(id3, 3);
        });
    }

    #[test]
    fn test_grant_not_found_returns_none() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract_id, || {
            assert!(Storage::get_grant(&env, 999).is_none());
        });
    }

    #[test]
    fn test_set_and_get_grant() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract_id, || {
            let owner = Address::generate(&env);
            let grant = crate::types::Grant {
                id: 1,
                owner: owner.clone(),
                title: soroban_sdk::String::from_str(&env, "Test Grant"),
                description: soroban_sdk::String::from_str(&env, "Test"),
                token: Address::generate(&env),
                status: crate::types::GrantStatus::Active,
                total_amount: 0,
                milestone_amount: 0,
                reviewers: soroban_sdk::Vec::new(&env),
                total_milestones: 3,
                milestones_paid_out: 0,
                escrow_balance: 0,
                funders: soroban_sdk::Vec::new(&env),
                reason: None,
                timestamp: env.ledger().timestamp(),
                require_compliance: None,
            };
            Storage::set_grant(&env, 1, &grant);

            let loaded = Storage::get_grant(&env, 1).unwrap();
            assert_eq!(loaded.owner, owner);
            assert_eq!(loaded.total_milestones, 3);
        });
    }

    fn advance_ledger_sequence(env: &Env, by: u32) {
        env.ledger().with_mut(|li| {
            li.sequence_number += by;
            li.max_entry_ttl = li.max_entry_ttl.max(PERSISTENT_TTL_EXTEND_TO * 2);
        });
    }

    fn assert_tag_storage_ttl(env: &Env, key: &DataKey, write: impl Fn(), read: impl Fn()) {
        let contract = env.register(crate::StellarGrantsContract, ());
        advance_ledger_sequence(env, 0);
        env.as_contract(&contract, || {
            write();
            assert_eq!(
                env.storage().persistent().get_ttl(key),
                PERSISTENT_TTL_EXTEND_TO
            );
        });
        for access in [&read as &dyn Fn(), &write as &dyn Fn()] {
            advance_ledger_sequence(env, PERSISTENT_TTL_EXTEND_TO - PERSISTENT_TTL_THRESHOLD / 2);
            env.as_contract(&contract, || {
                assert!(env.storage().persistent().get_ttl(key) < PERSISTENT_TTL_THRESHOLD);
                access();
                assert_eq!(
                    env.storage().persistent().get_ttl(key),
                    PERSISTENT_TTL_EXTEND_TO
                );
            });
        }
    }

    #[test]
    fn test_grant_tags_storage_extends_ttl() {
        let env = Env::default();
        let tags = GrantTag {
            grant_id: 1,
            category_id: Some(2),
            subcategory: None,
            freeform_tags: Vec::from_array(&env, [String::from_str(&env, "rust")]),
            tagged_by: Address::generate(&env),
            tagged_at: 0,
        };
        assert_tag_storage_ttl(
            &env,
            &DataKey::Grant(GrantKey::Tags(1)),
            || Storage::set_grant_tags(&env, &tags),
            || assert_eq!(Storage::get_grant_tags(&env, 1), Some(tags.clone())),
        );
    }

    #[test]
    fn test_tag_index_storage_extends_ttl() {
        let env = Env::default();
        let ids = Vec::from_array(&env, [1_u64, 2]);
        assert_tag_storage_ttl(
            &env,
            &DataKey::Grant(GrantKey::TagIndex(7)),
            || Storage::set_tag_index(&env, 7, &ids),
            || assert_eq!(Storage::get_tag_index(&env, 7), ids),
        );
    }

    #[test]
    fn test_category_list_storage_extends_ttl() {
        let env = Env::default();
        let categories = Vec::from_array(
            &env,
            [GrantCategory {
                id: 2,
                name: String::from_str(&env, "Infrastructure"),
                subcategories: Vec::new(&env),
            }],
        );
        assert_tag_storage_ttl(
            &env,
            &DataKey::Grant(GrantKey::CategoryList),
            || Storage::set_category_list(&env, &categories),
            || assert_eq!(Storage::get_category_list(&env), categories),
        );
    }

    #[test]
    fn test_category_index_storage_extends_ttl() {
        let env = Env::default();
        let ids = Vec::from_array(&env, [1_u64, 2]);
        assert_tag_storage_ttl(
            &env,
            &DataKey::Grant(GrantKey::CategoryIndex(2)),
            || Storage::set_category_index(&env, 2, &ids),
            || assert_eq!(Storage::get_category_index(&env, 2), ids),
        );
    }

    #[test]
    fn test_missing_tag_storage_reads_do_not_create_entries() {
        let env = Env::default();
        let contract = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract, || {
            assert_eq!(Storage::get_grant_tags(&env, 1), None);
            assert!(Storage::get_tag_index(&env, 7).is_empty());
            assert!(Storage::get_category_list(&env).is_empty());
            assert!(Storage::get_category_index(&env, 2).is_empty());
            for key in [
                GrantKey::Tags(1),
                GrantKey::TagIndex(7),
                GrantKey::CategoryList,
                GrantKey::CategoryIndex(2),
            ] {
                assert!(!env.storage().persistent().has(&DataKey::Grant(key)));
            }
        });
    }

    #[test]
    fn test_get_and_set_grant_extend_ttl() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        advance_ledger_sequence(&env, 0);

        let owner = Address::generate(&env);
        let grant = crate::types::Grant {
            id: 1,
            owner: owner.clone(),
            title: soroban_sdk::String::from_str(&env, "Test Grant"),
            description: soroban_sdk::String::from_str(&env, "Test"),
            token: Address::generate(&env),
            status: crate::types::GrantStatus::Active,
            total_amount: 0,
            milestone_amount: 0,
            reviewers: soroban_sdk::Vec::new(&env),
            total_milestones: 3,
            milestones_paid_out: 0,
            escrow_balance: 0,
            funders: soroban_sdk::Vec::new(&env),
            reason: None,
            timestamp: env.ledger().timestamp(),
            require_compliance: None,
        };
        let key = DataKey::Grant(GrantKey::Data(1));

        // A write extends the TTL out to PERSISTENT_TTL_EXTEND_TO.
        env.as_contract(&contract_id, || {
            Storage::set_grant(&env, 1, &grant);
        });
        let ttl_after_set =
            env.as_contract(&contract_id, || env.storage().persistent().get_ttl(&key));
        assert!(ttl_after_set >= PERSISTENT_TTL_THRESHOLD);

        // Let the TTL decay below the bump threshold.
        advance_ledger_sequence(
            &env,
            PERSISTENT_TTL_EXTEND_TO - PERSISTENT_TTL_THRESHOLD / 2,
        );
        let ttl_before_get =
            env.as_contract(&contract_id, || env.storage().persistent().get_ttl(&key));
        assert!(ttl_before_get < PERSISTENT_TTL_THRESHOLD);

        // A read re-extends the TTL back out.
        let loaded = env.as_contract(&contract_id, || Storage::get_grant(&env, 1));
        assert!(loaded.is_some());
        let ttl_after_get =
            env.as_contract(&contract_id, || env.storage().persistent().get_ttl(&key));
        assert!(ttl_after_get >= PERSISTENT_TTL_THRESHOLD);
        assert!(ttl_after_get > ttl_before_get);
    }

    #[test]
    fn test_param_keys_index_extends_ttl_on_existing_param_update() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        advance_ledger_sequence(&env, 0);
        let key = Symbol::new(&env, "max_amount");
        let record = ParamRecord {
            key: key.clone(),
            value: crate::types::ParamValue {
                param_type: crate::types::ParamType::U32,
                u32_val: Some(100),
                i128_val: None,
                bool_val: None,
                address_val: None,
                string_val: None,
            },
            set_by: Address::generate(&env),
            set_at: 0,
            description: String::from_str(&env, "Maximum amount"),
            requires_dao_vote: false,
        };

        env.as_contract(&contract_id, || {
            Storage::set_param(&env, &key, &record);
            assert_eq!(
                env.storage().persistent().get_ttl(&DataKey::ParamKeys),
                PERSISTENT_TTL_EXTEND_TO
            );
        });

        for _ in 0..3 {
            advance_ledger_sequence(
                &env,
                PERSISTENT_TTL_EXTEND_TO - PERSISTENT_TTL_THRESHOLD / 2,
            );
            env.as_contract(&contract_id, || {
                assert!(
                    env.storage().persistent().get_ttl(&DataKey::ParamKeys)
                        < PERSISTENT_TTL_THRESHOLD
                );
                // Update an existing key; ParamKeys is not re-written but must be bumped.
                Storage::set_param(&env, &key, &record);
                assert_eq!(
                    env.storage().persistent().get_ttl(&DataKey::ParamKeys),
                    PERSISTENT_TTL_EXTEND_TO
                );
                let keys = Storage::list_param_keys(&env);
                assert_eq!(keys.len(), 1);
                assert_eq!(keys.get(0).unwrap(), key);
            });
        }
    }

    #[test]
    fn test_contributor_index_empty_by_default() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract_id, || {
            let index = Storage::get_contributor_index(&env);
            assert_eq!(index.len(), 0);
        });
    }

    #[test]
    fn test_reviewer_allowlist_roundtrip() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract_id, || {
            let allowlist = Storage::get_reviewer_allowlist(&env);
            assert_eq!(allowlist.len(), 0);

            let reviewer = Address::generate(&env);
            let mut list = soroban_sdk::Vec::new(&env);
            list.push_back(reviewer.clone());
            Storage::set_reviewer_allowlist(&env, &list);

            let loaded = Storage::get_reviewer_allowlist(&env);
            assert_eq!(loaded.len(), 1);
            assert_eq!(loaded.get(0).unwrap(), reviewer);
        });
    }

    #[test]
    fn test_payment_split_roundtrip() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract_id, || {
            let addr = Address::generate(&env);
            let split = PaymentSplit {
                grant_id: 1,
                milestone_idx: 0,
                recipients: soroban_sdk::Vec::new(&env),
                registered_by: addr,
                registered_at: 12345,
            };
            Storage::set_payment_split(&env, 1, 0, &split);

            let loaded = Storage::get_payment_split(&env, 1, 0).unwrap();
            assert_eq!(loaded.grant_id, 1);
            assert_eq!(loaded.registered_at, 12345);
        });
    }

    #[test]
    fn test_payment_split_none_for_missing() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract_id, || {
            assert!(Storage::get_payment_split(&env, 999, 0).is_none());
        });
    }

    // Regression test for issue #885: `TransferableRole` was missing from
    // this file's `use crate::types::{...}` import block, which failed
    // `get_transfer_proposal`/`set_transfer_proposal`/`remove_transfer_proposal`
    // to compile with E0425. Covers the full set/get/remove round trip so a
    // future edit to this file's imports can't silently drop the type again.
    #[test]
    fn test_transfer_proposal_round_trip() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract_id, || {
            let grant_id: u64 = 1;
            let current_holder = Address::generate(&env);
            let proposed_new_holder = Address::generate(&env);
            let proposal = TransferProposal {
                grant_id,
                current_holder: current_holder.clone(),
                proposed_new_holder: proposed_new_holder.clone(),
                role: TransferableRole::Owner,
                reviewer_to_replace: None,
                proposed_at: 1_000,
            };

            assert!(
                Storage::get_transfer_proposal(&env, grant_id, &TransferableRole::Owner).is_none()
            );

            Storage::set_transfer_proposal(&env, grant_id, &TransferableRole::Owner, &proposal);
            let got =
                Storage::get_transfer_proposal(&env, grant_id, &TransferableRole::Owner).unwrap();
            assert_eq!(got.current_holder, current_holder);
            assert_eq!(got.proposed_new_holder, proposed_new_holder);
            assert_eq!(got.role, TransferableRole::Owner);

            Storage::remove_transfer_proposal(&env, grant_id, &TransferableRole::Owner);
            assert!(
                Storage::get_transfer_proposal(&env, grant_id, &TransferableRole::Owner).is_none()
            );
        });
    }
}
