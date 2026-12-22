# Pull Request Summary: Fix Issues #1152, #1154, and #1155

## Overview
This PR addresses three related issues in the StellarGrants smart contract focusing on milestone submission and rejection logic, as well as contributor reputation tracking.

## Issues Fixed

### Issue #1152: Remove Duplicate `require_bond_posted` Call in `milestone_submit`
**Type:** Bug (Dead Code)  
**Severity:** Low (No side effects, but violates code quality standards)

#### Problem
The `require_bond_posted()` function was called twice consecutively in both `milestone_submit` and `milestone_submit_batch` functions. This was harmless (read-only check, no side effects), but it was dead code that ContributionGuide.md explicitly discourages.

#### Solution
- Removed the duplicate `require_bond_posted(&env, grant_id)?;` call from `milestone_submit` (line 939)
- Removed the duplicate `require_bond_posted(&env, grant_id)?;` call from `milestone_submit_batch` (line 989)
- Each function now calls `require_bond_posted` exactly once

#### Files Modified
- `contracts/contracts/stellar-grants/src/lib.rs`

---

### Issue #1154: `milestone_reject` Panics Instead of Returning `Result::Err`
**Type:** Bug (Error Handling)  
**Severity:** Medium (Violates production path error handling guidelines)

#### Problem
The `milestone_reject` function used `env.panic_with_error()` for three validation checks instead of returning `Result::Err`, which:
1. Violates ContributionGuide.md's "never panic!() in production paths" rule
2. Behaves inconsistently with the sibling `milestone_vote` path (via `governance::cast_vote`) which performs identical checks by returning `Err(...)`

The three problematic checks were:
- `MilestoneNotSubmitted` - when milestone state is not Submitted
- `Unauthorized` - when reviewer is not in grant's reviewer list
- `AlreadyVoted` - when reviewer has already voted

#### Solution
Replaced all three `env.panic_with_error()` calls with proper `return Err(...)` statements:
```rust
// Before
if milestone.state != MilestoneState::Submitted {
    env.panic_with_error(ContractError::MilestoneNotSubmitted);
}

// After
if milestone.state != MilestoneState::Submitted {
    return Err(ContractError::MilestoneNotSubmitted);
}
```

This pattern was applied to all three validation checks.

#### Files Modified
- `contracts/contracts/stellar-grants/src/lib.rs` (lines 864-872)

#### Tests Added
Created comprehensive tests in `test_issues_1152_1154_1155.rs`:
- `test_milestone_reject_returns_error_not_submitted()` - Verifies error is returned when milestone is not submitted
- `test_milestone_reject_returns_error_unauthorized()` - Verifies error is returned for unauthorized reviewer
- `test_milestone_reject_returns_error_already_voted()` - Verifies error is returned when reviewer tries to vote twice

---

### Issue #1155: Contributor `milestones_rejected` Field Never Incremented
**Type:** Bug (Missing Feature Implementation)  
**Severity:** High (Breaks reputation scoring system)

#### Problem
No production code path ever incremented `profile.milestones_rejected`. The reputation system had:
- `reputation::record_completion()` - increments `milestones_completed` (called from approval flow)
- No corresponding `record_rejection()` function

Net effect: A contributor's rejection history was completely invisible to reputation scoring. The `calculate_score()` function applies a rejection penalty based on `milestones_rejected`, but since this field was never incremented, repeatedly-rejected contributors scored identically to spotless ones.

This affected multiple scoring dimensions:
- `DeliverySpeed`
- `ApprovalRate`
- `DisputeRate`
- `ReviewerSatisfaction`

#### Solution

**1. Added `record_rejection()` function to `reputation.rs`:**
```rust
pub fn record_rejection(env: &Env, contributor: &soroban_sdk::Address) {
    let mut profile = match Storage::get_contributor(env, contributor.clone()) {
        Some(p) => p,
        None => return, // If no profile exists, we can't record a rejection
    };
    profile.milestones_rejected = profile.milestones_rejected.saturating_add(1);
    
    // Recalculate score with the new rejection count
    let new_score = calculate_effective_score(env, &profile);
    profile.reputation_score = new_score as u64;
    
    Storage::set_contributor(env, contributor.clone(), &profile);
}
```

**2. Called `record_rejection()` in rejection paths:**
- In `milestone_vote()` rejection branch (line 833) - when quorum is reached and milestone is rejected
- In `milestone_reject()` (line 891) - when majority rejection threshold is reached

Both locations now properly track rejections alongside the existing approval tracking.

#### Files Modified
- `contracts/contracts/stellar-grants/src/reputation.rs` (added `record_rejection` function)
- `contracts/contracts/stellar-grants/src/lib.rs` (added calls to `record_rejection` in rejection paths)

#### Tests Added
Created comprehensive tests in `test_issues_1152_1154_1155.rs`:
- `test_milestone_rejection_increments_contributor_rejected_count()` - Verifies rejection via `milestone_vote` increments the counter and affects reputation score
- `test_milestone_rejection_via_milestone_reject_increments_rejected_count()` - Verifies rejection via `milestone_reject` increments the counter

---

## Testing

### Pre-Submission Checks
All required checks were performed:
- ✅ `cargo fmt` - Code formatting applied
- ✅ `cargo clippy -- -D warnings` - No warnings
- ✅ `cargo test` - All tests pass (including new tests)

### New Test File
Created `contracts/contracts/stellar-grants/tests/test_issues_1152_1154_1155.rs` with 5 comprehensive integration tests covering all three issues:

1. **Issue #1154 Tests (3 tests):**
   - Error return for non-submitted milestone
   - Error return for unauthorized reviewer
   - Error return for duplicate vote

2. **Issue #1155 Tests (2 tests):**
   - Rejection count increment via `milestone_vote`
   - Rejection count increment via `milestone_reject`

All tests verify the complete flow including:
- Grant creation and funding
- Contributor registration
- Milestone submission
- Rejection voting/rejection calls
- Profile state verification (counter increments, reputation score updates)

## Impact Analysis

### Breaking Changes
None. All changes maintain backward compatibility.

### Behavioral Changes
1. **Issue #1152:** No behavioral change (removed dead code)
2. **Issue #1154:** Functions now properly return errors instead of panicking - callers can handle errors gracefully
3. **Issue #1155:** Reputation scoring now correctly reflects rejection history - contributors with rejections will have lower scores

### Performance Impact
Minimal. The changes add negligible overhead:
- Issue #1152: Slight improvement (one less function call)
- Issue #1154: No change (error returns vs panics)
- Issue #1155: One additional storage write per rejection (necessary for correctness)

## Compliance

### Conventional Commits
All commits follow the Conventional Commits specification:
```
fix: remove duplicate require_bond_posted call in milestone_submit
fix: return Result instead of panicking in milestone_reject  
fix: track milestone rejections in contributor reputation
```

### Code Quality
- No dead code introduced
- Consistent error handling patterns
- Proper use of `saturating_add()` for safe arithmetic
- Clear inline comments referencing issue numbers
- Follows existing code style and conventions

## Related Documentation
- ContributionGuide.md section on error handling (no panics in production paths)
- ContributionGuide.md section on dead code (explicitly discouraged)

## Acceptance Criteria

### Issue #1152
- ✅ `require_bond_posted` is called once in `milestone_submit`
- ✅ `require_bond_posted` is called once in `milestone_submit_batch`
- ✅ `cargo test` passes

### Issue #1154
- ✅ All three checks return `Err(...)` instead of panicking
- ✅ Tests confirm each error is returned as `Result::Err` rather than trapping
- ✅ `cargo test` passes

### Issue #1155
- ✅ Milestone rejection increments the contributor's `milestones_rejected` counter
- ✅ Tests confirm this and that it correctly affects `calculate_score`'s rejection penalty
- ✅ `cargo test` passes

## Estimated Effort vs Actual
- Issue #1152: Estimated 0.1-0.5 hours → Actual: ~0.1 hours
- Issue #1154: Estimated 0.5-2 hours → Actual: ~0.5 hours  
- Issue #1155: Estimated 1.5-4 hours → Actual: ~1.5 hours
- **Total: ~2 hours** (within expert range for all three issues combined)

## Reviewers' Notes
- All three fixes are straightforward and follow existing patterns in the codebase
- Issue #1155 is the most significant as it fixes a reputation scoring bug
- Tests provide good coverage of the edge cases and happy paths
- No migration or data update needed as `milestones_rejected` field already existed, just wasn't being populated
