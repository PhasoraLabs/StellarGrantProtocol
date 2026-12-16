use soroban_sdk::{token, Address, Env, String, Vec};

use crate::circuit_breaker;
use crate::emergency;
use crate::events::Events;
use crate::storage::Storage;
use crate::types::{
    ContractError, CrowdfundCampaign, CrowdfundPledge, CrowdfundStatus, ProtocolModule,
};

/// Create a new crowdfunding campaign. Funds are held in the contract until
/// the deadline passes. If the target is met, the owner may call `finalize`
/// to receive the collected tokens. If the target is missed, backers may
/// call `claim_refund` to reclaim their pledges.
pub fn create_campaign(
    env: &Env,
    owner: &Address,
    title: String,
    description: String,
    token: &Address,
    target_amount: i128,
    deadline_ledgers: u32,
) -> Result<u64, ContractError> {
    emergency::require_not_paused(env)?;
    circuit_breaker::require_open(env, ProtocolModule::Crowdfund)?;

    if target_amount <= 0 {
        return Err(ContractError::ZeroAmount);
    }
    if title.is_empty() {
        return Err(ContractError::InvalidInput);
    }
    if deadline_ledgers == 0 {
        return Err(ContractError::InvalidInput);
    }

    let now = env.ledger().timestamp();
    let deadline = now.saturating_add(deadline_ledgers as u64);
    let id = Storage::next_crowdfund_id(env);

    let campaign = CrowdfundCampaign {
        id,
        owner: owner.clone(),
        title: title.clone(),
        description,
        token: token.clone(),
        target_amount,
        total_pledged: 0,
        deadline,
        status: CrowdfundStatus::Active,
        created_at: now,
    };

    Storage::set_crowdfund_campaign(env, &campaign);
    Events::emit_crowdfund_created(env, id, owner.clone(), title, target_amount, deadline);

    Ok(id)
}

/// Pledge tokens to an active campaign. The caller must approve the contract
/// to transfer `amount` tokens before calling this function. Each address may
/// pledge multiple times; subsequent calls increase the existing pledge.
pub fn pledge(
    env: &Env,
    campaign_id: u64,
    backer: &Address,
    amount: i128,
) -> Result<(), ContractError> {
    emergency::require_not_paused(env)?;
    circuit_breaker::require_open(env, ProtocolModule::Crowdfund)?;
    crate::reentrancy::protect(env)?;

    if amount <= 0 {
        return Err(ContractError::ZeroAmount);
    }

    let mut campaign = Storage::get_crowdfund_campaign(env, campaign_id)
        .ok_or(ContractError::CrowdfundNotFound)?;

    if campaign.status != CrowdfundStatus::Active {
        return Err(ContractError::CrowdfundNotActive);
    }
    if env.ledger().timestamp() > campaign.deadline {
        return Err(ContractError::DeadlinePassed);
    }

    crate::reentrancy::protect_external_call(env, || {
        token::Client::new(env, &campaign.token).transfer(
            backer,
            &env.current_contract_address(),
            &amount,
        );
        Ok(())
    })?;

    let existing = Storage::get_crowdfund_pledge(env, campaign_id, backer);
    let (new_amount, is_new_backer) = match existing {
        Some(mut p) => {
            p.amount = p.amount.saturating_add(amount);
            p.pledged_at = env.ledger().timestamp();
            Storage::set_crowdfund_pledge(env, &p);
            (p.amount, false)
        }
        None => {
            let pledge = CrowdfundPledge {
                campaign_id,
                backer: backer.clone(),
                amount,
                pledged_at: env.ledger().timestamp(),
                refunded: false,
            };
            Storage::set_crowdfund_pledge(env, &pledge);
            (amount, true)
        }
    };

    if is_new_backer {
        let mut backers = Storage::get_crowdfund_backers(env, campaign_id);
        backers.push_back(backer.clone());
        Storage::set_crowdfund_backers(env, campaign_id, &backers);
    }

    campaign.total_pledged = campaign.total_pledged.saturating_add(amount);
    Storage::set_crowdfund_campaign(env, &campaign);

    Events::emit_crowdfund_pledged(
        env,
        campaign_id,
        backer.clone(),
        amount,
        campaign.total_pledged,
    );

    let _ = new_amount;
    Ok(())
}

/// Finalize a campaign once its deadline has passed. Anyone may call this.
///
/// - If `total_pledged >= target_amount`: marks the campaign as Succeeded and
///   transfers all pledged tokens to the campaign owner.
/// - If `total_pledged < target_amount`: marks the campaign as Failed so that
///   backers can call `claim_refund`.
pub fn finalize(env: &Env, campaign_id: u64) -> Result<CrowdfundStatus, ContractError> {
    emergency::require_not_paused(env)?;
    circuit_breaker::require_open(env, ProtocolModule::Crowdfund)?;
    crate::reentrancy::protect(env)?;
    let mut campaign = Storage::get_crowdfund_campaign(env, campaign_id)
        .ok_or(ContractError::CrowdfundNotFound)?;

    if campaign.status != CrowdfundStatus::Active {
        return Err(ContractError::CrowdfundAlreadyFinalized);
    }
    if env.ledger().timestamp() <= campaign.deadline {
        return Err(ContractError::CrowdfundDeadlineNotReached);
    }

    let new_status = if campaign.total_pledged >= campaign.target_amount {
        crate::reentrancy::protect_external_call(env, || {
            token::Client::new(env, &campaign.token).transfer(
                &env.current_contract_address(),
                &campaign.owner,
                &campaign.total_pledged,
            );
            Ok(())
        })?;
        Events::emit_crowdfund_succeeded(env, campaign_id, campaign.total_pledged);
        CrowdfundStatus::Succeeded
    } else {
        Events::emit_crowdfund_failed(env, campaign_id, campaign.total_pledged);
        CrowdfundStatus::Failed
    };

    campaign.status = new_status.clone();
    Storage::set_crowdfund_campaign(env, &campaign);

    Ok(new_status)
}

/// Claim a refund after a campaign has Failed or been Cancelled.
/// Each backer may only claim once.
pub fn claim_refund(env: &Env, campaign_id: u64, backer: &Address) -> Result<(), ContractError> {
    emergency::require_not_paused(env)?;
    circuit_breaker::require_open(env, ProtocolModule::Crowdfund)?;
    crate::reentrancy::protect(env)?;
    let campaign = Storage::get_crowdfund_campaign(env, campaign_id)
        .ok_or(ContractError::CrowdfundNotFound)?;

    if campaign.status != CrowdfundStatus::Failed && campaign.status != CrowdfundStatus::Cancelled {
        return Err(ContractError::CrowdfundNotActive);
    }

    let mut pledge = Storage::get_crowdfund_pledge(env, campaign_id, backer)
        .ok_or(ContractError::NoRefundableAmount)?;

    if pledge.refunded {
        return Err(ContractError::NoRefundableAmount);
    }
    if pledge.amount <= 0 {
        return Err(ContractError::ZeroAmount);
    }

    let refund_amount = pledge.amount;
    crate::reentrancy::protect_external_call(env, || {
        token::Client::new(env, &campaign.token).transfer(
            &env.current_contract_address(),
            backer,
            &refund_amount,
        );
        Ok(())
    })?;

    pledge.refunded = true;
    Storage::set_crowdfund_pledge(env, &pledge);

    Events::emit_crowdfund_refunded(env, campaign_id, backer.clone(), refund_amount);

    Ok(())
}

/// Cancel an Active campaign. Only the campaign owner may call this.
/// After cancellation, all backers may call `claim_refund` individually.
pub fn cancel(env: &Env, campaign_id: u64, caller: &Address) -> Result<(), ContractError> {
    emergency::require_not_paused(env)?;
    circuit_breaker::require_open(env, ProtocolModule::Crowdfund)?;

    let mut campaign = Storage::get_crowdfund_campaign(env, campaign_id)
        .ok_or(ContractError::CrowdfundNotFound)?;

    if campaign.owner != *caller {
        return Err(ContractError::Unauthorized);
    }
    if campaign.status != CrowdfundStatus::Active {
        return Err(ContractError::CrowdfundAlreadyFinalized);
    }

    campaign.status = CrowdfundStatus::Cancelled;
    Storage::set_crowdfund_campaign(env, &campaign);

    Events::emit_crowdfund_cancelled(env, campaign_id, caller.clone(), campaign.total_pledged);

    Ok(())
}

pub fn get_campaign(env: &Env, campaign_id: u64) -> Option<CrowdfundCampaign> {
    Storage::get_crowdfund_campaign(env, campaign_id)
}

pub fn get_pledge(env: &Env, campaign_id: u64, backer: &Address) -> Option<CrowdfundPledge> {
    Storage::get_crowdfund_pledge(env, campaign_id, backer)
}

pub fn list_backers(env: &Env, campaign_id: u64) -> Vec<Address> {
    Storage::get_crowdfund_backers(env, campaign_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::testutils::{Address as _, Ledger};
    use soroban_sdk::token;

    fn make_campaign(env: &Env, owner: &Address, token: &Address) -> u64 {
        let id = Storage::next_crowdfund_id(env);
        let campaign = CrowdfundCampaign {
            id,
            owner: owner.clone(),
            title: String::from_str(env, "Test Campaign"),
            description: String::from_str(env, "desc"),
            token: token.clone(),
            target_amount: 1_000,
            total_pledged: 0,
            deadline: env.ledger().timestamp() + 1_000,
            status: CrowdfundStatus::Active,
            created_at: env.ledger().timestamp(),
        };
        Storage::set_crowdfund_campaign(env, &campaign);
        id
    }

    #[test]
    fn test_pledge_to_unknown_campaign_rejected() {
        let env = Env::default();
        env.mock_all_auths();
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            let backer = Address::generate(&env);
            let result = pledge(&env, 999, &backer, 100);
            assert_eq!(result, Err(ContractError::CrowdfundNotFound));
        });
    }

    #[test]
    fn test_pledge_after_deadline_rejected() {
        let env = Env::default();
        env.mock_all_auths();
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            let backer = Address::generate(&env);
            let id = make_campaign(&env, &owner, &token);

            env.ledger().with_mut(|l| l.timestamp += 2_000);
            let result = pledge(&env, id, &backer, 100);
            assert_eq!(result, Err(ContractError::DeadlinePassed));
        });
    }

    #[test]
    fn test_finalize_before_deadline_rejected() {
        let env = Env::default();
        env.mock_all_auths();
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            let id = make_campaign(&env, &owner, &token);

            let result = finalize(&env, id);
            assert_eq!(result, Err(ContractError::CrowdfundDeadlineNotReached));
        });
    }

    #[test]
    fn test_finalize_underfunded_marks_failed() {
        let env = Env::default();
        env.mock_all_auths();
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            let id = make_campaign(&env, &owner, &token);

            env.ledger().with_mut(|l| l.timestamp += 2_000);
            let status = finalize(&env, id).unwrap();
            assert_eq!(status, CrowdfundStatus::Failed);
            let campaign = get_campaign(&env, id).unwrap();
            assert_eq!(campaign.status, CrowdfundStatus::Failed);
        });
    }

    #[test]
    fn test_double_finalize_rejected() {
        let env = Env::default();
        env.mock_all_auths();
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            let id = make_campaign(&env, &owner, &token);

            env.ledger().with_mut(|l| l.timestamp += 2_000);
            finalize(&env, id).unwrap();
            let result = finalize(&env, id);
            assert_eq!(result, Err(ContractError::CrowdfundAlreadyFinalized));
        });
    }

    #[test]
    fn test_claim_refund_on_active_campaign_rejected() {
        let env = Env::default();
        env.mock_all_auths();
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            let backer = Address::generate(&env);
            let id = make_campaign(&env, &owner, &token);

            let result = claim_refund(&env, id, &backer);
            assert_eq!(result, Err(ContractError::CrowdfundNotActive));
        });
    }

    #[test]
    fn test_claim_refund_with_no_pledge_rejected() {
        let env = Env::default();
        env.mock_all_auths();
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            let backer = Address::generate(&env);
            let id = make_campaign(&env, &owner, &token);

            env.ledger().with_mut(|l| l.timestamp += 2_000);
            finalize(&env, id).unwrap();

            let result = claim_refund(&env, id, &backer);
            assert_eq!(result, Err(ContractError::NoRefundableAmount));
        });
    }

    #[test]
    fn test_underfunded_campaign_finalizes_failed_after_deadline_and_refunds_backers() {
        let env = Env::default();
        env.mock_all_auths_allowing_non_root_auth();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        let token_admin = Address::generate(&env);
        let token_id = env
            .register_stellar_asset_contract_v2(token_admin)
            .address();
        let stellar_asset = token::StellarAssetClient::new(&env, &token_id);
        let token_client = token::Client::new(&env, &token_id);
        let owner = Address::generate(&env);
        let backer_a = Address::generate(&env);
        let backer_b = Address::generate(&env);

        stellar_asset.mint(&backer_a, &400);
        stellar_asset.mint(&backer_b, &300);

        let campaign_id = env.as_contract(&contract_id, || {
            let id = make_campaign(&env, &owner, &token_id);
            let mut campaign = Storage::get_crowdfund_campaign(&env, id).unwrap();
            campaign.target_amount = 1_000;
            Storage::set_crowdfund_campaign(&env, &campaign);
            pledge(&env, id, &backer_a, 400).unwrap();
            pledge(&env, id, &backer_b, 300).unwrap();
            id
        });

        env.ledger().with_mut(|l| l.timestamp += 2_000);
        env.as_contract(&contract_id, || {
            assert_eq!(
                finalize(&env, campaign_id).unwrap(),
                CrowdfundStatus::Failed
            );

            claim_refund(&env, campaign_id, &backer_a).unwrap();
            claim_refund(&env, campaign_id, &backer_b).unwrap();

            assert!(get_pledge(&env, campaign_id, &backer_a).unwrap().refunded);
            assert!(get_pledge(&env, campaign_id, &backer_b).unwrap().refunded);
        });

        assert_eq!(token_client.balance(&backer_a), 400);
        assert_eq!(token_client.balance(&backer_b), 300);
        assert_eq!(token_client.balance(&contract_id), 0);
    }

    #[test]
    fn test_cancel_by_non_owner_rejected() {
        let env = Env::default();
        env.mock_all_auths();
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            let stranger = Address::generate(&env);
            let id = make_campaign(&env, &owner, &token);

            let result = cancel(&env, id, &stranger);
            assert_eq!(result, Err(ContractError::Unauthorized));
        });
    }

    #[test]
    fn test_cancel_marks_status() {
        let env = Env::default();
        env.mock_all_auths();
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            let id = make_campaign(&env, &owner, &token);

            cancel(&env, id, &owner).unwrap();
            let campaign = get_campaign(&env, id).unwrap();
            assert_eq!(campaign.status, CrowdfundStatus::Cancelled);
        });
    }

    #[test]
    fn test_list_backers_empty_initially() {
        let env = Env::default();
        env.mock_all_auths();
        crate::test_utils::register_contract(&env);
        crate::test_utils::in_contract(&env, || {
            let owner = Address::generate(&env);
            let token = Address::generate(&env);
            let id = make_campaign(&env, &owner, &token);

            let backers = list_backers(&env, id);
            assert_eq!(backers.len(), 0);
        });
    }

    // ── emergency pause / circuit breaker integration ───────────────────────
    //
    // These run inside a registered contract (via `env.as_contract`) rather
    // than the direct-storage style used by the tests above, since
    // `emergency::pause` and `circuit_breaker::trip` require `require_auth`
    // and contract-scoped storage access.

    struct PauseFixture {
        env: Env,
        contract_id: Address,
        admin: Address,
        owner: Address,
        campaign_id: u64,
    }

    fn setup_pause_fixture() -> PauseFixture {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        let admin = Address::generate(&env);
        let owner = Address::generate(&env);
        let token = Address::generate(&env);

        let campaign_id = env.as_contract(&contract_id, || {
            Storage::set_global_admin(&env, &admin);
            make_campaign(&env, &owner, &token)
        });

        PauseFixture {
            env,
            contract_id,
            admin,
            owner,
            campaign_id,
        }
    }

    #[test]
    fn test_finalize_blocked_by_emergency_pause() {
        let f = setup_pause_fixture();
        f.env.ledger().with_mut(|l| l.timestamp += 2_000);

        let result = f.env.as_contract(&f.contract_id, || {
            crate::emergency::pause(&f.env, &f.admin, String::from_str(&f.env, "test")).unwrap();
            finalize(&f.env, f.campaign_id)
        });
        assert_eq!(result, Err(ContractError::ContractPaused));
    }

    #[test]
    fn test_finalize_blocked_by_circuit_breaker() {
        let f = setup_pause_fixture();
        f.env.ledger().with_mut(|l| l.timestamp += 2_000);

        let result = f.env.as_contract(&f.contract_id, || {
            circuit_breaker::trip(
                &f.env,
                &f.admin,
                ProtocolModule::Crowdfund,
                String::from_str(&f.env, "test"),
                None,
            )
            .unwrap();
            finalize(&f.env, f.campaign_id)
        });
        assert_eq!(result, Err(ContractError::ModuleTripped));
    }

    #[test]
    fn test_claim_refund_blocked_by_emergency_pause() {
        let f = setup_pause_fixture();
        let backer = Address::generate(&f.env);

        let result = f.env.as_contract(&f.contract_id, || {
            crate::emergency::pause(&f.env, &f.admin, String::from_str(&f.env, "test")).unwrap();
            claim_refund(&f.env, f.campaign_id, &backer)
        });
        assert_eq!(result, Err(ContractError::ContractPaused));
    }

    #[test]
    fn test_claim_refund_blocked_by_circuit_breaker() {
        let f = setup_pause_fixture();
        let backer = Address::generate(&f.env);

        let result = f.env.as_contract(&f.contract_id, || {
            circuit_breaker::trip(
                &f.env,
                &f.admin,
                ProtocolModule::Crowdfund,
                String::from_str(&f.env, "test"),
                None,
            )
            .unwrap();
            claim_refund(&f.env, f.campaign_id, &backer)
        });
        assert_eq!(result, Err(ContractError::ModuleTripped));
    }

    #[test]
    fn test_cancel_blocked_by_emergency_pause() {
        let f = setup_pause_fixture();

        let result = f.env.as_contract(&f.contract_id, || {
            crate::emergency::pause(&f.env, &f.admin, String::from_str(&f.env, "test")).unwrap();
            cancel(&f.env, f.campaign_id, &f.owner)
        });
        assert_eq!(result, Err(ContractError::ContractPaused));
    }

    #[test]
    fn test_cancel_blocked_by_circuit_breaker() {
        let f = setup_pause_fixture();

        let result = f.env.as_contract(&f.contract_id, || {
            circuit_breaker::trip(
                &f.env,
                &f.admin,
                ProtocolModule::Crowdfund,
                String::from_str(&f.env, "test"),
                None,
            )
            .unwrap();
            cancel(&f.env, f.campaign_id, &f.owner)
        });
        assert_eq!(result, Err(ContractError::ModuleTripped));
    }
}
