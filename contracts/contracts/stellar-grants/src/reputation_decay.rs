//! Reputation decay: lower a contributor's score the longer they stay inactive.
//!
//! Decay is applied **on read**. The stored score is never reduced by this
//! module; [`apply_decay`] / [`effective_score`] compute what the score is worth
//! now, given when the contributor last acted. Recording new activity
//! ([`record_activity`]) restarts the clock.
//!
//! # Configuration
//!
//! All behaviour comes from the protocol's [`DecayConfig`]:
//!
//! | Field | Meaning |
//! |-------|---------|
//! | `enabled` | master switch; when `false` the score is returned unchanged |
//! | `decay_type` | `None`, `Linear` or `Exponential` |
//! | `inactivity_threshold_ledgers` | idle time that must pass before any decay starts |
//! | `linear_decay_per_day` | points lost per full idle day (`Linear`) |
//! | `half_life_ledgers` | idle ledgers per halving (`Exponential`) |
//! | `decay_floor` | the lowest score decay may produce |
//!
//! # Formulas
//!
//! All arithmetic is integer; there is no floating point and no fractional
//! score. Results round down.
//!
//! ```text
//! idle_days    = floor((now - last_action_at) / 86_400)
//! idle_ledgers = floor((now - last_action_at) / 5)        (5 s per ledger)
//!
//! linear:       max(raw - idle_days * linear_decay_per_day, decay_floor)
//! exponential:  max(raw >> floor(idle_ledgers / half_life_ledgers), decay_floor)
//! ```
//!
//! The exponential curve is a **step function**: the score halves once per
//! *completed* half-life and is flat in between. Example with a half-life of 100
//! ledgers and a raw score of 1000: 99 idle ledgers gives 1000, 100 gives 500,
//! 300 gives 125, 400 gives 62 (rounded down).
//!
//! # Gates, in order
//!
//! 1. `enabled == false` returns the raw score.
//! 2. `idle_ledgers < inactivity_threshold_ledgers` returns the raw score. Reaching
//!    the threshold exactly starts decay.
//! 3. The formula for `decay_type` runs. The idle time it uses is measured from
//!    `last_action_at`, **not** from the end of the threshold, so crossing the
//!    threshold applies all the accumulated decay at once.
//!
//! # Clamps and edge cases
//!
//! * `decay_floor` is applied unconditionally by both formulas, so a raw score
//!   **below** the floor is raised to the floor, not left alone.
//! * [`exponential_decay`] returns the raw score untouched (floor not applied) if
//!   `half_life_ledgers == 0` or `inactive_ledgers == 0`.
//! * An idle clock that is not positive (`now <= last_action_at`) counts as `0`.
//! * Shifts of 32 or more are treated as a score of `0` before the floor, which
//!   avoids an invalid shift on a `u32`.
//! * [`linear_decay`] uses saturating arithmetic, so extreme inputs clamp rather
//!   than overflow.

use soroban_sdk::{Address, Env};

use crate::events::ReputationDecayed;
use crate::storage::Storage;
use crate::types::{ContributorProfile, DecayConfig, DecayType};

/// Whole days since the contributor's last action.
///
/// Computed as `floor((now - last_action_at) / 86_400)` from the ledger
/// timestamp. Partial days are dropped, so 23 hours idle is `0`. Returns `0` when
/// `last_action_at` is in the future or equal to now.
///
/// # Arguments
/// * `env` - The Soroban environment (supplies the ledger timestamp)
/// * `last_action_at` - Unix timestamp, in seconds, of the last action
///
/// # Returns
/// The number of full idle days.
///
/// # Errors
/// None.
pub fn days_inactive(env: &Env, last_action_at: u64) -> u32 {
    let now = env.ledger().timestamp();
    if now <= last_action_at {
        return 0;
    }
    let secs_inactive = now - last_action_at;
    (secs_inactive / 86400) as u32
}

/// Ledgers elapsed since the contributor's last action, estimated from time.
///
/// Computed as `floor((now - last_action_at) / 5)`, assuming 5 seconds per ledger;
/// it does not read ledger sequence numbers. Returns `0` when `last_action_at` is
/// in the future or equal to now. The result is cast to `u32`, which only
/// truncates after roughly 680 years of inactivity.
///
/// # Arguments
/// * `env` - The Soroban environment (supplies the ledger timestamp)
/// * `last_action_at` - Unix timestamp, in seconds, of the last action
///
/// # Returns
/// The estimated number of idle ledgers.
///
/// # Errors
/// None.
pub fn ledgers_inactive(env: &Env, last_action_at: u64) -> u32 {
    let now = env.ledger().timestamp();
    if now <= last_action_at {
        return 0;
    }
    let secs_inactive = now - last_action_at;
    (secs_inactive / 5) as u32
}

/// Linear decay: lose a fixed number of points per idle day.
///
/// `max(raw - inactive_days * linear_decay_per_day, decay_floor)`. The
/// multiplication and subtraction saturate, so a huge loss bottoms out at `0` and
/// is then raised to `decay_floor`. The floor is applied even when no decay
/// happened, so a `raw` below `decay_floor` is returned as `decay_floor`.
///
/// Pure function: no storage access and no events.
///
/// # Arguments
/// * `raw` - The undecayed score
/// * `inactive_days` - Full idle days, from [`days_inactive`]
/// * `config` - Supplies `linear_decay_per_day` and `decay_floor`
///
/// # Returns
/// The decayed score, never below `config.decay_floor`.
///
/// # Errors
/// None.
pub fn linear_decay(raw: u32, inactive_days: u32, config: &DecayConfig) -> u32 {
    let loss = inactive_days.saturating_mul(config.linear_decay_per_day);
    let decayed = (raw as u64).saturating_sub(loss as u64);
    decayed.max(config.decay_floor as u64) as u32
}

/// Exponential decay: halve the score once per completed half-life.
///
/// `max(raw >> floor(inactive_ledgers / half_life_ledgers), decay_floor)`. The
/// shift is an integer halving, so each step rounds down (1000 becomes 500, 250,
/// 125, 62). Idle time shorter than one half-life changes nothing. A shift of 32
/// or more is treated as `0` before the floor is applied.
///
/// If `half_life_ledgers == 0` (decay misconfigured) or `inactive_ledgers == 0`,
/// the raw score is returned as-is and the floor is **not** applied.
///
/// Pure function: no storage access and no events.
///
/// # Arguments
/// * `raw` - The undecayed score
/// * `inactive_ledgers` - Idle ledgers, from [`ledgers_inactive`]
/// * `config` - Supplies `half_life_ledgers` and `decay_floor`
///
/// # Returns
/// The decayed score, never below `config.decay_floor` (except in the two
/// passthrough cases above).
///
/// # Errors
/// None.
pub fn exponential_decay(raw: u32, inactive_ledgers: u32, config: &DecayConfig) -> u32 {
    if config.half_life_ledgers == 0 || inactive_ledgers == 0 {
        return raw;
    }
    let shifts = inactive_ledgers / config.half_life_ledgers;
    let decayed = if shifts >= 32 {
        0u64
    } else {
        (raw as u64) >> shifts
    };
    decayed.max(config.decay_floor as u64) as u32
}

/// Applies the configured decay to a raw score, emitting `ReputationDecayed`
/// when the score actually changes.
///
/// Runs the gates described in the module docs (`enabled`, then the inactivity
/// threshold), then picks the formula by `decay_type`: `None` leaves the score
/// alone, `Linear` uses [`days_inactive`] with [`linear_decay`], and `Exponential`
/// uses [`ledgers_inactive`] with [`exponential_decay`].
///
/// The event is published whenever the result differs from `raw_score`, which
/// includes a score being **raised** to `decay_floor`. Nothing is written to
/// storage; the caller's stored score is not modified.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `contributor` - Contributor the score belongs to; used only in the event
/// * `raw_score` - The undecayed score
/// * `last_action_at` - Unix timestamp, in seconds, of the contributor's last
///   recorded action
/// * `config` - The decay configuration
///
/// # Returns
/// The score after decay, or `raw_score` if decay is disabled, not yet due, or
/// `None`.
///
/// # Errors
/// None.
pub fn apply_decay(
    env: &Env,
    contributor: &Address,
    raw_score: u32,
    last_action_at: u64,
    config: &DecayConfig,
) -> u32 {
    if !config.enabled {
        return raw_score;
    }

    let ledgers_idle = ledgers_inactive(env, last_action_at);
    if ledgers_idle < config.inactivity_threshold_ledgers {
        return raw_score;
    }

    let decayed_score = match config.decay_type {
        DecayType::None => raw_score,
        DecayType::Linear => {
            let days_idle = days_inactive(env, last_action_at);
            linear_decay(raw_score, days_idle, config)
        }
        DecayType::Exponential => exponential_decay(raw_score, ledgers_idle, config),
    };

    if decayed_score != raw_score {
        ReputationDecayed {
            contributor: contributor.clone(),
            previous_score: raw_score,
            decayed_score,
        }
        .publish(env);
    }
    decayed_score
}

/// The contributor's current score with decay applied.
///
/// Convenience wrapper over [`apply_decay`] that takes the raw score and
/// `last_action_at` from a stored [`ContributorProfile`]. The profile's
/// `reputation_score` is a `u64` and is cast to `u32`, so a value above
/// `u32::MAX` wraps; scores are expected to stay far below that.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `profile` - The contributor's profile
/// * `config` - The decay configuration
///
/// # Returns
/// The decayed score. Publishes `ReputationDecayed` when it differs from the
/// stored score.
///
/// # Errors
/// None.
pub fn effective_score(env: &Env, profile: &ContributorProfile, config: &DecayConfig) -> u32 {
    apply_decay(
        env,
        &profile.contributor,
        profile.reputation_score as u32,
        profile.last_action_at,
        config,
    )
}

/// Restarts a contributor's inactivity clock.
///
/// Sets `last_action_at` on the stored profile to the current ledger timestamp, so
/// decay is measured from now. Called after a milestone completion. A contributor
/// with no profile is ignored: nothing is written and nothing fails.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `contributor` - Contributor whose activity is being recorded
///
/// # Returns
/// Nothing.
///
/// # Errors
/// None.
pub fn record_activity(env: &Env, contributor: &soroban_sdk::Address) {
    let mut profile = match Storage::get_contributor(env, contributor.clone()) {
        Some(p) => p,
        None => return,
    };
    profile.last_action_at = env.ledger().timestamp();
    Storage::set_contributor(env, contributor.clone(), &profile);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ContributorProfile;
    use soroban_sdk::testutils::{Address as _, Events as _, Ledger as _};
    use soroban_sdk::{Event as _, String, Vec};

    fn cfg(decay_type: DecayType) -> DecayConfig {
        DecayConfig {
            enabled: true,
            decay_type,
            half_life_ledgers: 1,
            linear_decay_per_day: 10,
            decay_floor: 0,
            inactivity_threshold_ledgers: 0,
        }
    }

    #[test]
    fn exponential_decay_shift_boundaries() {
        let mut c = cfg(DecayType::Exponential);
        c.half_life_ledgers = 1;
        let raw: u32 = 1 << 31; // 2_147_483_648

        // shift 31: still a valid `>>`
        assert_eq!(exponential_decay(raw, 31, &c), 1);
        // shift 32: special-cased to 0 to avoid an invalid shift
        assert_eq!(exponential_decay(raw, 32, &c), 0);
        // shift 33: also caught by the `shifts >= 32` guard
        assert_eq!(exponential_decay(raw, 33, &c), 0);
    }

    #[test]
    fn exponential_decay_respects_floor_and_zero_inputs() {
        let mut c = cfg(DecayType::Exponential);
        c.decay_floor = 100;
        // shifted to 0, then clamped up to the floor
        assert_eq!(exponential_decay(1_000, 32, &c), 100);

        // zero half-life or zero inactivity: passthrough
        c.half_life_ledgers = 0;
        assert_eq!(exponential_decay(1_000, 50, &c), 1_000);
        c.half_life_ledgers = 5;
        assert_eq!(exponential_decay(1_000, 0, &c), 1_000);
    }

    #[test]
    fn linear_decay_clamps_to_floor() {
        let mut c = cfg(DecayType::Linear);
        c.linear_decay_per_day = 10;
        c.decay_floor = 25;

        // 100 - 50*10 would saturate to 0; clamp brings it up to the floor
        assert_eq!(linear_decay(100, 50, &c), 25);
        // no floor interaction when the loss is small
        assert_eq!(linear_decay(100, 2, &c), 80);
    }

    #[test]
    fn apply_decay_passthrough_when_disabled() {
        let env = Env::default();
        let mut c = cfg(DecayType::Linear);
        c.enabled = false;
        assert_eq!(apply_decay(&env, &Address::generate(&env), 777, 0, &c), 777);
    }

    #[test]
    fn apply_decay_passthrough_below_inactivity_threshold() {
        let env = Env::default();
        env.ledger().set_timestamp(10);
        let mut c = cfg(DecayType::Linear);
        c.inactivity_threshold_ledgers = 1_000;
        assert_eq!(apply_decay(&env, &Address::generate(&env), 500, 0, &c), 500);
    }

    #[test]
    fn apply_decay_routes_by_decay_type() {
        let env = Env::default();
        env.ledger().set_timestamp(2 * 86_400); // 2 days idle since last_action_at = 0

        let linear = cfg(DecayType::Linear); // per_day 10 -> loss 20
        assert_eq!(
            apply_decay(&env, &Address::generate(&env), 100, 0, &linear),
            80
        );

        let mut exp = cfg(DecayType::Exponential);
        exp.half_life_ledgers = 10; // ledgers idle = 172_800/5 = 34_560 -> shifts huge -> 0
        assert_eq!(apply_decay(&env, &Address::generate(&env), 400, 0, &exp), 0);

        let none = cfg(DecayType::None);
        assert_eq!(
            apply_decay(&env, &Address::generate(&env), 400, 0, &none),
            400
        );
    }

    #[test]
    fn inactivity_helpers_return_zero_when_now_not_after_last_action() {
        let env = Env::default();
        // default ledger timestamp is 0
        assert_eq!(days_inactive(&env, 100), 0);
        assert_eq!(ledgers_inactive(&env, 100), 0);

        env.ledger().set_timestamp(100);
        assert_eq!(days_inactive(&env, 100), 0);
        assert_eq!(ledgers_inactive(&env, 100), 0);

        env.ledger().set_timestamp(100 + 3 * 86_400 + 5);
        assert_eq!(days_inactive(&env, 100), 3);
        assert_eq!(ledgers_inactive(&env, 100), (3 * 86_400 + 5) / 5);
    }

    fn profile(env: &Env, contributor: &Address, reputation_score: u64) -> ContributorProfile {
        ContributorProfile {
            contributor: contributor.clone(),
            name: String::from_str(env, "c"),
            bio: String::from_str(env, ""),
            skills: Vec::new(env),
            github_url: String::from_str(env, ""),
            registration_timestamp: 0,
            reputation_score,
            grants_count: 0,
            total_earned: 0,
            milestones_completed: 0,
            milestones_rejected: 0,
            last_action_at: 0,
        }
    }

    #[test]
    fn effective_score_uses_profile_fields() {
        let env = Env::default();
        let contributor = Address::generate(&env);
        let mut c = cfg(DecayType::Linear);
        c.enabled = false;
        let p = profile(&env, &contributor, 500);
        assert_eq!(effective_score(&env, &p, &c), 500);
    }

    #[test]
    fn record_activity_updates_last_action_at() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        let contributor = Address::generate(&env);

        env.as_contract(&contract_id, || {
            Storage::set_contributor(&env, contributor.clone(), &profile(&env, &contributor, 10));
            env.ledger().set_timestamp(5_000);
            record_activity(&env, &contributor);

            let reloaded = Storage::get_contributor(&env, contributor.clone()).unwrap();
            assert_eq!(reloaded.last_action_at, 5_000);

            // Unknown contributor: no-op, no panic.
            record_activity(&env, &Address::generate(&env));
        });
    }

    // --- Long-inactivity / overflow tests (issue #1372) ---

    #[test]
    fn linear_decay_saturates_at_floor_after_multi_year_inactivity() {
        let mut c = cfg(DecayType::Linear);
        c.decay_floor = 1;
        c.linear_decay_per_day = 10;

        // 5 years = 1_825 days; loss = 18_250 >> raw 1_000 — saturates to floor
        let days_5yr: u32 = 365 * 5;
        assert_eq!(linear_decay(1_000, days_5yr, &c), 1);

        // 10 years — same floor
        let days_10yr: u32 = 365 * 10;
        assert_eq!(linear_decay(1_000, days_10yr, &c), 1);
    }

    #[test]
    fn linear_decay_no_overflow_with_max_u32_days() {
        let mut c = cfg(DecayType::Linear);
        c.decay_floor = 0;
        c.linear_decay_per_day = u32::MAX;

        // saturating_mul prevents overflow: result clamps to 0
        assert_eq!(linear_decay(u32::MAX, u32::MAX, &c), 0);
    }

    #[test]
    fn exponential_decay_saturates_at_floor_after_multi_year_inactivity() {
        let mut c = cfg(DecayType::Exponential);
        c.decay_floor = 5;
        c.half_life_ledgers = 1;

        // multi-year inactivity in ledgers: shifts >>> 32 -> caught by guard -> decayed = 0, clamped to floor
        let ledgers_5yr: u32 = (365u32 * 5 * 86_400) / 5;
        assert_eq!(exponential_decay(1_000_000, ledgers_5yr, &c), 5);
    }

    #[test]
    fn apply_decay_linear_saturates_after_very_long_inactivity() {
        let env = Env::default();
        // 10 years of elapsed time
        let ten_years_secs: u64 = 365 * 10 * 86_400;
        env.ledger().set_timestamp(ten_years_secs);

        let mut c = cfg(DecayType::Linear);
        c.decay_floor = 1;
        c.inactivity_threshold_ledgers = 0;

        // last_action_at = 0, now = 10yr -> reputation must not go below floor
        let result = apply_decay(&env, &Address::generate(&env), 999, 0, &c);
        assert_eq!(result, 1);
    }

    #[test]
    fn apply_decay_emits_event_only_when_score_changes() {
        let env = Env::default();
        let id = crate::test_utils::register_contract(&env);
        env.ledger().set_timestamp(2 * 86_400);
        let contributor = Address::generate(&env);
        let mut c = cfg(DecayType::Linear);

        crate::test_utils::in_contract(&env, || apply_decay(&env, &contributor, 100, 0, &c));
        let expected = ReputationDecayed {
            contributor: contributor.clone(),
            previous_score: 100,
            decayed_score: 80,
        };
        assert_eq!(
            env.events().all(),
            soroban_sdk::vec![&env, (id, expected.topics(&env), expected.data(&env))]
        );

        c.enabled = false;
        crate::test_utils::in_contract(&env, || apply_decay(&env, &contributor, 100, 0, &c));
        assert_eq!(env.events().all().events().len(), 0);
    }

    // ── documented behaviour (#1546) ──────────────────────────────────────
    //
    // Each test pins a claim made in the rustdoc above, so the docs cannot drift
    // from the code.

    #[test]
    fn days_inactive_drops_partial_days() {
        let env = Env::default();
        env.ledger().set_timestamp(86_400 - 1);
        assert_eq!(days_inactive(&env, 0), 0);
        env.ledger().set_timestamp(86_400);
        assert_eq!(days_inactive(&env, 0), 1);
        env.ledger().set_timestamp(2 * 86_400 - 1);
        assert_eq!(days_inactive(&env, 0), 1);
    }

    #[test]
    fn ledgers_inactive_assumes_five_seconds_per_ledger() {
        let env = Env::default();
        env.ledger().set_timestamp(4);
        assert_eq!(ledgers_inactive(&env, 0), 0);
        env.ledger().set_timestamp(5);
        assert_eq!(ledgers_inactive(&env, 0), 1);
        env.ledger().set_timestamp(14);
        assert_eq!(ledgers_inactive(&env, 0), 2);
    }

    #[test]
    fn linear_decay_loses_points_per_full_day() {
        let mut c = cfg(DecayType::Linear);
        c.linear_decay_per_day = 10;
        assert_eq!(linear_decay(100, 0, &c), 100);
        assert_eq!(linear_decay(100, 1, &c), 90);
        assert_eq!(linear_decay(100, 10, &c), 0);
        assert_eq!(linear_decay(100, 11, &c), 0); // saturates at zero
    }

    #[test]
    fn decay_floor_raises_a_score_that_starts_below_it() {
        let mut c = cfg(DecayType::Linear);
        c.decay_floor = 25;
        // No decay at all, yet the floor is applied.
        assert_eq!(linear_decay(10, 0, &c), 25);

        let mut e = cfg(DecayType::Exponential);
        e.decay_floor = 25;
        e.half_life_ledgers = 100;
        assert_eq!(exponential_decay(10, 100, &e), 25);
    }

    #[test]
    fn exponential_decay_is_a_step_function_that_halves_per_completed_half_life() {
        let mut c = cfg(DecayType::Exponential);
        c.half_life_ledgers = 100;
        assert_eq!(exponential_decay(1_000, 99, &c), 1_000);
        assert_eq!(exponential_decay(1_000, 100, &c), 500);
        assert_eq!(exponential_decay(1_000, 199, &c), 500);
        assert_eq!(exponential_decay(1_000, 200, &c), 250);
        assert_eq!(exponential_decay(1_000, 300, &c), 125);
        assert_eq!(exponential_decay(1_000, 400, &c), 62); // rounds down
    }

    #[test]
    fn exponential_passthrough_cases_skip_the_floor() {
        let mut c = cfg(DecayType::Exponential);
        c.decay_floor = 500;
        c.half_life_ledgers = 0;
        assert_eq!(exponential_decay(10, 1_000, &c), 10);
        c.half_life_ledgers = 100;
        assert_eq!(exponential_decay(10, 0, &c), 10);
    }

    #[test]
    fn apply_decay_starts_exactly_at_the_inactivity_threshold() {
        let env = Env::default();
        let who = Address::generate(&env);
        let mut c = cfg(DecayType::Exponential);
        c.half_life_ledgers = 10;
        c.inactivity_threshold_ledgers = 10;

        env.ledger().set_timestamp(9 * 5); // 9 idle ledgers: below threshold
        assert_eq!(apply_decay(&env, &who, 1_000, 0, &c), 1_000);
        env.ledger().set_timestamp(10 * 5); // exactly at threshold
        assert_eq!(apply_decay(&env, &who, 1_000, 0, &c), 500);
    }

    #[test]
    fn apply_decay_measures_idle_time_from_last_action_not_from_the_threshold() {
        let env = Env::default();
        let who = Address::generate(&env);
        let mut c = cfg(DecayType::Linear);
        c.linear_decay_per_day = 10;
        // Threshold of 1 day (17_280 ledgers); at 3 idle days all 3 days count.
        c.inactivity_threshold_ledgers = 17_280;
        env.ledger().set_timestamp(3 * 86_400);
        assert_eq!(apply_decay(&env, &who, 100, 0, &c), 70);
    }

    #[test]
    fn linear_decay_counts_whole_days_even_when_the_threshold_is_in_ledgers() {
        let env = Env::default();
        let who = Address::generate(&env);
        let mut c = cfg(DecayType::Linear);
        c.linear_decay_per_day = 10;
        env.ledger().set_timestamp(86_400 + 86_399); // 1 day and 23h59m59s
        assert_eq!(apply_decay(&env, &who, 100, 0, &c), 90);
    }

    #[test]
    fn apply_decay_does_not_write_the_stored_score() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        let who = Address::generate(&env);
        env.ledger().set_timestamp(2 * 86_400);
        let c = cfg(DecayType::Linear);
        env.as_contract(&contract_id, || {
            Storage::set_contributor(&env, who.clone(), &profile(&env, &who, 100));
            let stored = Storage::get_contributor(&env, who.clone()).unwrap();
            assert_eq!(effective_score(&env, &stored, &c), 80);
            let after = Storage::get_contributor(&env, who.clone()).unwrap();
            assert_eq!(after.reputation_score, 100);
        });
    }

    #[test]
    fn apply_decay_emits_an_event_when_the_floor_raises_the_score() {
        let env = Env::default();
        let id = crate::test_utils::register_contract(&env);
        env.ledger().set_timestamp(86_400);
        let who = Address::generate(&env);
        let mut c = cfg(DecayType::Linear);
        c.decay_floor = 50;

        let out = crate::test_utils::in_contract(&env, || apply_decay(&env, &who, 10, 0, &c));
        assert_eq!(out, 50);
        let expected = ReputationDecayed {
            contributor: who.clone(),
            previous_score: 10,
            decayed_score: 50,
        };
        assert_eq!(
            env.events().all(),
            soroban_sdk::vec![&env, (id, expected.topics(&env), expected.data(&env))]
        );
    }

    #[test]
    fn effective_score_truncates_a_profile_score_above_u32_max() {
        let env = Env::default();
        let who = Address::generate(&env);
        let mut c = cfg(DecayType::Linear);
        c.enabled = false;
        let p = profile(&env, &who, (1u64 << 32) + 5);
        assert_eq!(effective_score(&env, &p, &c), 5);
    }

    #[test]
    fn record_activity_restarts_the_decay_clock() {
        let env = Env::default();
        let contract_id = env.register(crate::StellarGrantsContract, ());
        let who = Address::generate(&env);
        let c = cfg(DecayType::Linear);
        env.ledger().set_timestamp(10 * 86_400);
        env.as_contract(&contract_id, || {
            Storage::set_contributor(&env, who.clone(), &profile(&env, &who, 100));
            let before = Storage::get_contributor(&env, who.clone()).unwrap();
            assert_eq!(effective_score(&env, &before, &c), 0); // 10 days idle

            record_activity(&env, &who);
            let after = Storage::get_contributor(&env, who.clone()).unwrap();
            assert_eq!(effective_score(&env, &after, &c), 100);
        });
    }
}
