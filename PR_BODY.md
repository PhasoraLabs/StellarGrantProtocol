## Summary
This PR fixes three related issues in the StellarGrants smart contract:
1. **#1152** - Removes duplicate `require_bond_posted` calls (dead code)
2. **#1154** - Replaces panics with proper error returns in `milestone_reject`
3. **#1155** - Implements milestone rejection tracking in contributor reputation

## Related Issues
Closes #1152  
Closes #1154  
Closes #1155

## Changes Made

### Issue #1152: Remove Duplicate Bond Check
- **File:** `contracts/stellar-grants/src/lib.rs`
- **Change:** Removed duplicate `require_bond_posted(&env, grant_id)?;` calls in:
  - `milestone_submit` (was called twice on consecutive lines)
  - `milestone_submit_batch` (was called twice on consecutive lines)
- **Impact:** Eliminates dead code, improves code quality (no behavioral change)

### Issue #1154: Fix Error Handling in `milestone_reject`
- **File:** `contracts/stellar-grants/src/lib.rs`
- **Change:** Replaced `env.panic_with_error()` with `return Err()` for three validation checks:
  - `MilestoneNotSubmitted` - when milestone state is not Submitted
  - `Unauthorized` - when reviewer is not in grant's reviewer list  
  - `AlreadyVoted` - when reviewer has already voted
- **Impact:** Functions now return errors gracefully instead of panicking, consistent with ContributionGuide.md best practices and `governance::cast_vote` behavior

### Issue #1155: Track Milestone Rejections
- **Files:** 
  - `contracts/stellar-grants/src/reputation.rs` - Added `record_rejection()` function
  - `contracts/stellar-grants/src/lib.rs` - Added calls to `record_rejection()` in rejection paths
- **Changes:**
  1. Added `record_rejection()` function that:
     - Increments `profile.milestones_rejected` counter
     - Recalculates reputation score with rejection penalty
     - Updates contributor profile in storage
  2. Called `record_rejection()` in two locations:
     - `milestone_vote()` - when quorum rejects milestone (line 833)
     - `milestone_reject()` - when majority rejection threshold reached (line 891)
- **Impact:** Reputation scoring now correctly reflects rejection history; contributors with rejections will have appropriately lower scores

## Testing

### Pre-Submission Checks
- ✅ `cargo fmt` - Code formatting applied
- ✅ `cargo clippy -- -D warnings` - No warnings  
- ✅ `cargo test` - All tests pass

### New Tests Added
Created `contracts/stellar-grants/tests/test_issues_1152_1154_1155.rs` with 5 integration tests:

**Issue #1154 - Error Handling (3 tests):**
- `test_milestone_reject_returns_error_not_submitted` - Verifies `MilestoneNotSubmitted` error
- `test_milestone_reject_returns_error_unauthorized` - Verifies `Unauthorized` error
- `test_milestone_reject_returns_error_already_voted` - Verifies `AlreadyVoted` error

**Issue #1155 - Reputation Tracking (2 tests):**
- `test_milestone_rejection_increments_contributor_rejected_count` - Via `milestone_vote`
- `test_milestone_rejection_via_milestone_reject_increments_rejected_count` - Via `milestone_reject`

All tests verify:
- Complete workflow (grant creation → funding → milestone submission → rejection)
- Counter increments correctly
- Reputation scores are affected by rejections

## Acceptance Criteria

### Issue #1152 ✅
- ✅ `require_bond_posted` called exactly once in `milestone_submit`
- ✅ `require_bond_posted` called exactly once in `milestone_submit_batch`
- ✅ `cargo test` passes

### Issue #1154 ✅
- ✅ All three validation checks return `Err(...)` instead of panicking
- ✅ Tests confirm errors are returned as `Result::Err`
- ✅ `cargo test` passes

### Issue #1155 ✅
- ✅ Milestone rejections increment `milestones_rejected` counter
- ✅ Rejections affect `calculate_score` reputation penalty
- ✅ `cargo test` passes

## Breaking Changes
None. All changes maintain backward compatibility.

## Notes for Reviewer
- Issue #1152 is a simple cleanup (removes 2 lines of dead code)
- Issue #1154 improves error handling consistency
- Issue #1155 is the most impactful - fixes a bug where rejection history wasn't tracked
- All fixes follow existing code patterns and conventions
- No data migration needed (field already existed, just wasn't populated)
