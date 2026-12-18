use soroban_sdk::{contractevent, Address, Env};

use crate::constants;
use crate::storage::Storage;
use crate::types::{ContractError, DecayConfig, DecayType, ProtocolConfig};

/// Issue #1562: audit event published whenever the platform configuration
/// is updated, so off-chain indexers can observe admin config changes.
#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigUpdated {
    pub admin: Address,
    pub quorum_threshold_bps: u32,
    pub protocol_fee_bps: u32,
    pub referral_fee_bps: u32,
    pub max_reviewers: u32,
    pub max_milestones_per_grant: u32,
    pub timestamp: u64,
}

pub fn default_config() -> ProtocolConfig {
    ProtocolConfig {
        quorum_threshold_bps: 5001,
        max_reviewers: 10,
        min_stake_amount: 1_000_000,
        protocol_fee_bps: constants::DEFAULT_PROTOCOL_FEE_BPS,
        max_milestones_per_grant: crate::params::DEFAULT_MAX_MILESTONES,
        dispute_window_ledgers: 17280,
        max_grant_title_len: 128,
        max_grant_desc_len: 1024,
        multisig_threshold: 0,
        rate_limit_multiplier: 1,
        referral_fee_bps: constants::DEFAULT_REFERRAL_FEE_BPS,
        decay_config: DecayConfig {
            enabled: false,
            decay_type: DecayType::None,
            half_life_ledgers: 0,
            linear_decay_per_day: 0,
            decay_floor: 50,
            inactivity_threshold_ledgers: 0,
        },
        reviewer_reward_pool_bps: constants::DEFAULT_REVIEWER_REWARD_POOL_BPS,
        fast_bonus_bps: constants::DEFAULT_FAST_BONUS_BPS,
        kyc_payout_threshold: i128::MAX,
        revenue_share_pool_bps: constants::DEFAULT_REVENUE_SHARE_POOL_BPS,
        multisig_escrow_threshold: 2,
    }
}

pub fn get_config(env: &Env) -> ProtocolConfig {
    Storage::get_protocol_config(env).unwrap_or_else(default_config)
}

pub fn validate_config(config: &ProtocolConfig) -> Result<(), ContractError> {
    if config.quorum_threshold_bps < 5001 || config.quorum_threshold_bps > 10_000 {
        return Err(ContractError::InvalidInput);
    }
    if config.protocol_fee_bps > constants::MAX_PROTOCOL_FEE_BPS {
        return Err(ContractError::InvalidInput);
    }
    if config.referral_fee_bps > constants::BASIS_POINTS_SCALE {
        return Err(ContractError::InvalidInput);
    }
    if config.reviewer_reward_pool_bps > constants::BASIS_POINTS_SCALE
        || config.revenue_share_pool_bps > constants::BASIS_POINTS_SCALE
    {
        return Err(ContractError::InvalidInput);
    }
    if config
        .reviewer_reward_pool_bps
        .saturating_add(config.revenue_share_pool_bps)
        > constants::BASIS_POINTS_SCALE
    {
        return Err(ContractError::InvalidInput);
    }
    if config.max_reviewers < constants::MIN_REVIEWERS_PER_GRANT
        || config.max_reviewers > constants::MAX_REVIEWERS_PER_GRANT
    {
        return Err(ContractError::InvalidInput);
    }
    if config.max_milestones_per_grant < 1
        || config.max_milestones_per_grant > constants::MAX_MILESTONES_PER_GRANT
    {
        return Err(ContractError::InvalidInput);
    }
    if config.max_grant_title_len < 1 || config.max_grant_desc_len < 1 {
        return Err(ContractError::InvalidInput);
    }
    Ok(())
}

pub fn set_config(
    env: &Env,
    admin: &Address,
    new_config: ProtocolConfig,
) -> Result<(), ContractError> {
    if Storage::get_global_admin(env) != Some(admin.clone()) {
        return Err(ContractError::Unauthorized);
    }
    // Issue #681: once DAO mode is enabled, protocol config changes must go
    // through a passed-and-executed DAO proposal instead of this direct path.
    crate::dao::require_dao_mode_disabled(env)?;
    validate_config(&new_config)?;
    Storage::set_protocol_config(env, &new_config);
    ConfigUpdated {
        admin: admin.clone(),
        quorum_threshold_bps: new_config.quorum_threshold_bps,
        protocol_fee_bps: new_config.protocol_fee_bps,
        referral_fee_bps: new_config.referral_fee_bps,
        max_reviewers: new_config.max_reviewers,
        max_milestones_per_grant: new_config.max_milestones_per_grant,
        timestamp: env.ledger().timestamp(),
    }
    .publish(env);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::testutils::{Address as _, Events as _, Ledger};
    use soroban_sdk::{Env, Event as _};

    #[test]
    fn test_default_config_values() {
        let cfg = default_config();
        assert_eq!(cfg.quorum_threshold_bps, 5001);
        assert_eq!(
            cfg.max_milestones_per_grant,
            crate::params::DEFAULT_MAX_MILESTONES
        );
        assert_eq!(cfg.protocol_fee_bps, constants::DEFAULT_PROTOCOL_FEE_BPS);
    }

    #[test]
    fn test_invalid_quorum_threshold_rejected() {
        let mut cfg = default_config();
        cfg.quorum_threshold_bps = 4999;
        assert_eq!(validate_config(&cfg), Err(ContractError::InvalidInput));
    }

    #[test]
    fn test_invalid_fee_bps_rejected() {
        let mut cfg = default_config();
        cfg.protocol_fee_bps = constants::MAX_PROTOCOL_FEE_BPS + 1;
        assert_eq!(validate_config(&cfg), Err(ContractError::InvalidInput));
    }

    #[test]
    fn test_valid_config_passes_validation() {
        let cfg = default_config();
        assert!(validate_config(&cfg).is_ok());
    }

    #[test]
    fn test_zero_max_reviewers_rejected() {
        let mut cfg = default_config();
        cfg.max_reviewers = 0;
        assert_eq!(validate_config(&cfg), Err(ContractError::InvalidInput));
    }

    #[test]
    fn test_quorum_too_high_rejected() {
        let mut cfg = default_config();
        cfg.quorum_threshold_bps = 10_001;
        assert_eq!(validate_config(&cfg), Err(ContractError::InvalidInput));
    }

    #[test]
    fn test_max_milestones_ceiling_rejected() {
        let mut cfg = default_config();
        cfg.max_milestones_per_grant = crate::constants::MAX_MILESTONES_PER_GRANT + 1;
        assert_eq!(validate_config(&cfg), Err(ContractError::InvalidInput));
    }

    #[test]
    fn test_max_milestones_at_ceiling_accepted() {
        let mut cfg = default_config();
        cfg.max_milestones_per_grant = crate::constants::MAX_MILESTONES_PER_GRANT;
        assert!(validate_config(&cfg).is_ok());
    }

    #[test]
    fn test_max_reviewers_ceiling_rejected() {
        let mut cfg = default_config();
        cfg.max_reviewers = crate::constants::MAX_REVIEWERS_PER_GRANT + 1;
        assert_eq!(validate_config(&cfg), Err(ContractError::InvalidInput));
    }

    #[test]
    fn test_max_reviewers_at_ceiling_accepted() {
        let mut cfg = default_config();
        cfg.max_reviewers = crate::constants::MAX_REVIEWERS_PER_GRANT;
        assert!(validate_config(&cfg).is_ok());
    }

    #[test]
    fn test_min_reviewers_floor_respected() {
        let mut cfg = default_config();
        cfg.max_reviewers = 0;
        assert_eq!(validate_config(&cfg), Err(ContractError::InvalidInput));
        cfg.max_reviewers = crate::constants::MIN_REVIEWERS_PER_GRANT;
        assert!(validate_config(&cfg).is_ok());
    }

    // ── Issue #1562: config_updated audit event ────────────────────────────

    #[test]
    fn test_set_config_emits_config_updated_event() {
        let env = Env::default();
        env.ledger().set_timestamp(1_234);
        let contract_id = env.register(crate::StellarGrantsContract, ());
        let admin = Address::generate(&env);

        env.as_contract(&contract_id, || {
            Storage::set_global_admin(&env, &admin);
            let mut cfg = default_config();
            cfg.max_reviewers = 6;
            set_config(&env, &admin, cfg).unwrap();
            assert_eq!(get_config(&env).max_reviewers, 6);
        });

        let fresh = default_config();
        let expected = ConfigUpdated {
            admin: admin.clone(),
            quorum_threshold_bps: fresh.quorum_threshold_bps,
            protocol_fee_bps: fresh.protocol_fee_bps,
            referral_fee_bps: fresh.referral_fee_bps,
            max_reviewers: 6,
            max_milestones_per_grant: fresh.max_milestones_per_grant,
            timestamp: 1_234,
        };
        assert_eq!(
            env.events().all(),
            soroban_sdk::Vec::from_array(
                &env,
                [(
                    contract_id.clone(),
                    expected.topics(&env),
                    expected.data(&env),
                )]
            )
        );
    }

    #[test]
    fn test_rejected_set_config_emits_no_event() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        let admin = Address::generate(&env);
        let stranger = Address::generate(&env);

        env.as_contract(&contract_id, || {
            Storage::set_global_admin(&env, &admin);
            assert_eq!(
                set_config(&env, &stranger, default_config()),
                Err(ContractError::Unauthorized)
            );
        });

        assert_eq!(env.events().all().events().len(), 0);
    }
}
