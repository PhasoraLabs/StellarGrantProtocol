use crate::pagination;
use crate::storage::keys::{DataKey, ProvenanceKey};
use crate::types::{ContributionType, ProvenanceRecord};
use soroban_sdk::{Address, Bytes, Env, Vec};

const PERSISTENT_TTL_THRESHOLD: u32 = 100_000;
const PERSISTENT_TTL_EXTEND_TO: u32 = 1_000_000;

/// Record a new provenance entry. Append-only, never fails.
pub fn record(
    env: &Env,
    contribution_type: ContributionType,
    actor: &Address,
    grant_id: u64,
    milestone_idx: Option<u32>,
    amount: Option<i128>,
    token: Option<Address>,
    co_contributors: Vec<Address>,
) {
    let counter_key = DataKey::Provenance(ProvenanceKey::Counter);
    let mut counter: u32 = env.storage().persistent().get(&counter_key).unwrap_or(0);
    counter = counter.saturating_add(1);

    let record_id = counter;
    let timestamp = env.ledger().timestamp();
    let ledger_sequence = env.ledger().sequence();
    let tags = Vec::new(env);

    let record = ProvenanceRecord {
        id: record_id,
        contribution_type,
        actor: actor.clone(),
        grant_id,
        milestone_idx,
        amount,
        token,
        timestamp,
        ledger_sequence,
        co_contributors,
        tags,
    };

    // Store record by ID
    let record_key = DataKey::Provenance(ProvenanceKey::Record(record_id));
    env.storage().persistent().set(&record_key, &record);
    env.storage().persistent().extend_ttl(
        &record_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );

    // Update counter
    env.storage().persistent().set(&counter_key, &counter);

    // Update per-address index
    let index_key = DataKey::Provenance(ProvenanceKey::Index(actor.clone()));
    let mut address_records: Vec<u32> = env
        .storage()
        .persistent()
        .get(&index_key)
        .unwrap_or_else(|| Vec::new(env));
    address_records.push_back(record_id);
    env.storage().persistent().set(&index_key, &address_records);
    env.storage().persistent().extend_ttl(
        &index_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );

    // Update by-grant index
    let grant_key = DataKey::Provenance(ProvenanceKey::ByGrant(grant_id));
    let mut grant_records: Vec<u32> = env
        .storage()
        .persistent()
        .get(&grant_key)
        .unwrap_or_else(|| Vec::new(env));
    grant_records.push_back(record_id);
    env.storage().persistent().set(&grant_key, &grant_records);
    env.storage().persistent().extend_ttl(
        &grant_key,
        PERSISTENT_TTL_THRESHOLD,
        PERSISTENT_TTL_EXTEND_TO,
    );
}

/// Return all provenance records for an address, paginated.
pub fn get_by_address(
    env: &Env,
    address: &Address,
    offset: u32,
    limit: u32,
) -> Vec<ProvenanceRecord> {
    let index_key = DataKey::Provenance(ProvenanceKey::Index(address.clone()));
    let record_ids: Vec<u32> = env
        .storage()
        .persistent()
        .get(&index_key)
        .unwrap_or_else(|| Vec::new(env));

    let page_ids = pagination::paginate(env, &record_ids, offset, limit);

    let mut result = Vec::new(env);
    for record_id in page_ids.iter() {
        if let Some(record) = get_record(env, record_id) {
            result.push_back(record);
        }
    }

    result
}

/// Return a specific provenance record by global ID.
pub fn get_record(env: &Env, record_id: u32) -> Option<ProvenanceRecord> {
    let key = DataKey::Provenance(ProvenanceKey::Record(record_id));
    env.storage().persistent().get(&key)
}

/// Return all provenance records for a grant.
pub fn get_by_grant(env: &Env, grant_id: u64, offset: u32, limit: u32) -> Vec<ProvenanceRecord> {
    let grant_key = DataKey::Provenance(ProvenanceKey::ByGrant(grant_id));
    let record_ids: Vec<u32> = env
        .storage()
        .persistent()
        .get(&grant_key)
        .unwrap_or_else(|| Vec::new(env));

    let page_ids = pagination::paginate(env, &record_ids, offset, limit);
    let mut result = Vec::new(env);
    for record_id in page_ids.iter() {
        if let Some(record) = get_record(env, record_id) {
            result.push_back(record);
        }
    }

    result
}

/// Return total number of provenance records.
pub fn total_records(env: &Env) -> u32 {
    let counter_key = DataKey::Provenance(ProvenanceKey::Counter);
    env.storage().persistent().get(&counter_key).unwrap_or(0)
}

/// Compute a cryptographic proof-of-contribution hash for a specific record.
/// hash = SHA-256(grant_id || milestone_idx || amount || timestamp || record_id)
pub fn proof_hash(env: &Env, record_id: u32) -> Option<Bytes> {
    let record = get_record(env, record_id)?;

    let mut data = Bytes::new(env);

    // Add grant_id (8 bytes, little-endian)
    data.append(&Bytes::from_slice(env, &record.grant_id.to_le_bytes()));

    // Add milestone_idx if present (4 bytes)
    if let Some(idx) = record.milestone_idx {
        data.append(&Bytes::from_slice(env, &idx.to_le_bytes()));
    }

    // Add amount if present (16 bytes)
    if let Some(amt) = record.amount {
        data.append(&Bytes::from_slice(env, &amt.to_le_bytes()));
    }

    // Add timestamp (8 bytes)
    data.append(&Bytes::from_slice(env, &record.timestamp.to_le_bytes()));

    // Add record ID for uniqueness (4 bytes)
    data.append(&Bytes::from_slice(env, &record.id.to_le_bytes()));

    // Compute SHA-256 hash
    Some(env.crypto().sha256(&data).into())
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    extern crate std;

    use super::*;
    use crate::types::ContributionType;
    use soroban_sdk::testutils::Address as _;

    fn with_contract(env: &soroban_sdk::Env, f: impl FnOnce()) {
        let contract_id = env.register(crate::StellarGrantsContract, ());
        env.as_contract(&contract_id, f);
    }

    #[test]
    fn test_record_append_and_retrieve() {
        let env = soroban_sdk::Env::default();
        let actor = Address::generate(&env);
        let co_contributors = Vec::new(&env);

        with_contract(&env, || {
            record(
                &env,
                ContributionType::GrantCreated,
                &actor,
                1,
                None,
                Some(1000),
                None,
                co_contributors,
            );

            let total = total_records(&env);
            assert_eq!(total, 1);

            let record = get_record(&env, 1).expect("Record should exist");
            assert_eq!(record.id, 1);
            assert_eq!(record.grant_id, 1);
            assert_eq!(record.contribution_type, ContributionType::GrantCreated);
        });
    }

    #[test]
    fn test_address_index_updated() {
        let env = soroban_sdk::Env::default();
        let actor = Address::generate(&env);
        let co_contributors = Vec::new(&env);

        with_contract(&env, || {
            record(
                &env,
                ContributionType::GrantCreated,
                &actor,
                1,
                None,
                Some(1000),
                None,
                co_contributors.clone(),
            );

            record(
                &env,
                ContributionType::MilestoneDelivered,
                &actor,
                1,
                Some(0),
                Some(500),
                None,
                co_contributors,
            );

            let records = get_by_address(&env, &actor, 0, 10);
            assert_eq!(records.len(), 2);
        });
    }

    #[test]
    fn test_get_by_grant() {
        let env = soroban_sdk::Env::default();
        let actor1 = Address::generate(&env);
        let actor2 = Address::generate(&env);
        let co_contributors = Vec::new(&env);

        with_contract(&env, || {
            record(
                &env,
                ContributionType::GrantCreated,
                &actor1,
                1,
                None,
                Some(1000),
                None,
                co_contributors.clone(),
            );

            record(
                &env,
                ContributionType::MilestoneReviewed,
                &actor2,
                1,
                Some(0),
                None,
                None,
                co_contributors,
            );

            let records = get_by_grant(&env, 1, 0, 10);
            assert_eq!(records.len(), 2);
        });
    }

    #[test]
    fn test_get_by_grant_pagination() {
        let env = soroban_sdk::Env::default();
        let actor = Address::generate(&env);
        let co_contributors = Vec::new(&env);

        with_contract(&env, || {
            for i in 0..5 {
                record(
                    &env,
                    ContributionType::GrantFunded,
                    &actor,
                    1,
                    None,
                    Some((i * 100) as i128),
                    None,
                    co_contributors.clone(),
                );
            }

            let page1 = get_by_grant(&env, 1, 0, 2);
            let page2 = get_by_grant(&env, 1, 2, 2);
            let page3 = get_by_grant(&env, 1, 4, 2);

            assert_eq!(page1.len(), 2);
            assert_eq!(page2.len(), 2);
            assert_eq!(page3.len(), 1);
        });
    }

    #[test]
    fn test_proof_hash_consistency() {
        let env = soroban_sdk::Env::default();
        let actor = Address::generate(&env);
        let co_contributors = Vec::new(&env);

        with_contract(&env, || {
            record(
                &env,
                ContributionType::GrantCreated,
                &actor,
                1,
                None,
                Some(1000),
                None,
                co_contributors,
            );

            let hash1 = proof_hash(&env, 1).expect("Hash should be generated");
            let hash2 = proof_hash(&env, 1).expect("Hash should be generated");

            assert_eq!(hash1, hash2);
        });
    }

    #[test]
    fn test_proof_hash_changes_with_different_data() {
        let env = soroban_sdk::Env::default();
        let actor = Address::generate(&env);
        let co_contributors = Vec::new(&env);

        with_contract(&env, || {
            record(
                &env,
                ContributionType::GrantCreated,
                &actor,
                1,
                None,
                Some(1000),
                None,
                co_contributors.clone(),
            );

            record(
                &env,
                ContributionType::GrantFunded,
                &actor,
                2,
                None,
                Some(2000),
                None,
                co_contributors,
            );

            let hash1 = proof_hash(&env, 1).expect("Hash should be generated");
            let hash2 = proof_hash(&env, 2).expect("Hash should be generated");

            assert_ne!(hash1, hash2);
        });
    }

    #[test]
    fn test_pagination() {
        let env = soroban_sdk::Env::default();
        let actor = Address::generate(&env);
        let co_contributors = Vec::new(&env);

        with_contract(&env, || {
            for i in 0..5 {
                record(
                    &env,
                    ContributionType::GrantCreated,
                    &actor,
                    i as u64,
                    None,
                    Some(1000),
                    None,
                    co_contributors.clone(),
                );
            }

            let page1 = get_by_address(&env, &actor, 0, 2);
            let page2 = get_by_address(&env, &actor, 2, 2);
            let page3 = get_by_address(&env, &actor, 4, 2);

            assert_eq!(page1.len(), 2);
            assert_eq!(page2.len(), 2);
            assert_eq!(page3.len(), 1);
        });
    }

    #[test]
    fn test_get_by_address_near_u32_max_does_not_panic() {
        let env = soroban_sdk::Env::default();
        let actor = Address::generate(&env);
        let co_contributors = Vec::new(&env);

        with_contract(&env, || {
            record(
                &env,
                ContributionType::GrantCreated,
                &actor,
                1,
                None,
                Some(1000),
                None,
                co_contributors,
            );

            // offset + limit would overflow u32 with plain addition.
            let records = get_by_address(&env, &actor, u32::MAX - 1, u32::MAX - 1);
            assert_eq!(records.len(), 0);

            let records = get_by_address(&env, &actor, 0, u32::MAX);
            assert_eq!(records.len(), 1);
        });
    }

    // ── Issue #1550: record indexing, total_records and proof_hash ──────────

    fn record_simple(env: &Env, actor: &Address, grant_id: u64, amount: Option<i128>) {
        record(
            env,
            ContributionType::GrantFunded,
            actor,
            grant_id,
            None,
            amount,
            None,
            Vec::new(env),
        );
    }

    fn ids(records: &Vec<ProvenanceRecord>) -> std::vec::Vec<u32> {
        records.iter().map(|r| r.id).collect()
    }

    /// Independently rebuild the documented preimage
    /// `grant_id || milestone_idx? || amount? || timestamp || record_id`
    /// (all little-endian) and hash it.
    fn expected_proof_hash(
        env: &Env,
        grant_id: u64,
        milestone_idx: Option<u32>,
        amount: Option<i128>,
        timestamp: u64,
        record_id: u32,
    ) -> Bytes {
        let mut preimage: std::vec::Vec<u8> = std::vec::Vec::new();
        preimage.extend_from_slice(&grant_id.to_le_bytes());
        if let Some(idx) = milestone_idx {
            preimage.extend_from_slice(&idx.to_le_bytes());
        }
        if let Some(amt) = amount {
            preimage.extend_from_slice(&amt.to_le_bytes());
        }
        preimage.extend_from_slice(&timestamp.to_le_bytes());
        preimage.extend_from_slice(&record_id.to_le_bytes());
        env.crypto()
            .sha256(&Bytes::from_slice(env, &preimage))
            .into()
    }

    #[test]
    fn test_total_records_starts_at_zero_and_increments_per_record() {
        let env = Env::default();
        let actor = Address::generate(&env);

        with_contract(&env, || {
            assert_eq!(total_records(&env), 0);
            assert!(get_record(&env, 1).is_none());

            for expected in 1..=4u32 {
                record_simple(&env, &actor, expected as u64, Some(10));
                assert_eq!(total_records(&env), expected);
                // Ids are 1-based and equal to the counter after the write.
                assert_eq!(get_record(&env, expected).unwrap().id, expected);
            }

            assert!(get_record(&env, 0).is_none());
            assert!(get_record(&env, 5).is_none());
        });
    }

    #[test]
    fn test_record_captures_all_fields_and_ledger_info() {
        use soroban_sdk::testutils::Ledger;

        let env = Env::default();
        env.ledger().with_mut(|li| {
            li.timestamp = 1_700_000_000;
            li.sequence_number = 4_242;
        });
        let actor = Address::generate(&env);
        let token = Address::generate(&env);
        let co = Address::generate(&env);

        with_contract(&env, || {
            record(
                &env,
                ContributionType::MilestoneDelivered,
                &actor,
                7,
                Some(3),
                Some(250),
                Some(token.clone()),
                Vec::from_array(&env, [co.clone()]),
            );

            let r = get_record(&env, 1).unwrap();
            assert_eq!(r.id, 1);
            assert_eq!(r.contribution_type, ContributionType::MilestoneDelivered);
            assert_eq!(r.actor, actor);
            assert_eq!(r.grant_id, 7);
            assert_eq!(r.milestone_idx, Some(3));
            assert_eq!(r.amount, Some(250));
            assert_eq!(r.token, Some(token));
            assert_eq!(r.timestamp, 1_700_000_000);
            assert_eq!(r.ledger_sequence, 4_242);
            assert_eq!(r.co_contributors, Vec::from_array(&env, [co]));
            assert!(r.tags.is_empty());
        });
    }

    #[test]
    fn test_get_by_grant_isolates_grants_and_preserves_insertion_order() {
        let env = Env::default();
        let alice = Address::generate(&env);
        let bob = Address::generate(&env);

        with_contract(&env, || {
            record_simple(&env, &alice, 1, Some(1)); // id 1
            record_simple(&env, &bob, 2, Some(2)); // id 2
            record_simple(&env, &bob, 1, Some(3)); // id 3
            record_simple(&env, &alice, 1, None); // id 4

            let grant_1 = get_by_grant(&env, 1, 0, 10);
            assert_eq!(ids(&grant_1), [1, 3, 4]);
            assert!(grant_1.iter().all(|r| r.grant_id == 1));

            let grant_2 = get_by_grant(&env, 2, 0, 10);
            assert_eq!(ids(&grant_2), [2]);
            assert_eq!(grant_2.get(0).unwrap().actor, bob);

            assert!(get_by_grant(&env, 99, 0, 10).is_empty());

            // Paging over the grant index keeps the same order.
            assert_eq!(ids(&get_by_grant(&env, 1, 1, 1)), [3]);
            assert!(get_by_grant(&env, 1, 3, 10).is_empty());
        });
    }

    #[test]
    fn test_get_by_address_isolates_actors_and_ignores_co_contributors() {
        let env = Env::default();
        let alice = Address::generate(&env);
        let bob = Address::generate(&env);
        let carol = Address::generate(&env);

        with_contract(&env, || {
            record_simple(&env, &alice, 1, Some(1)); // id 1
            record(
                &env,
                ContributionType::BountyDelivered,
                &bob,
                2,
                None,
                None,
                None,
                Vec::from_array(&env, [carol.clone()]),
            ); // id 2
            record_simple(&env, &alice, 3, Some(3)); // id 3

            let alice_records = get_by_address(&env, &alice, 0, 10);
            assert_eq!(ids(&alice_records), [1, 3]);
            assert!(alice_records.iter().all(|r| r.actor == alice));

            assert_eq!(ids(&get_by_address(&env, &bob, 0, 10)), [2]);

            // Only the primary actor is indexed; co-contributors are stored on
            // the record but get no per-address index entry.
            assert!(get_by_address(&env, &carol, 0, 10).is_empty());
            assert_eq!(
                get_record(&env, 2).unwrap().co_contributors,
                Vec::from_array(&env, [carol])
            );
        });
    }

    #[test]
    fn test_lookups_clamp_limit_to_max_page_size() {
        let env = Env::default();
        let actor = Address::generate(&env);
        let max = crate::constants::MAX_PAGE_SIZE;

        crate::test_utils::register_contract(&env);
        // Write in small batches: each contract frame is metered like a
        // single transaction and has a ledger-entry write limit.
        for _ in 0..((max + 5) / 5) {
            crate::test_utils::in_contract(&env, || {
                for _ in 0..5 {
                    record_simple(&env, &actor, 1, Some(1));
                }
            });
        }

        crate::test_utils::in_contract(&env, || {
            assert_eq!(total_records(&env), max + 5);

            assert_eq!(get_by_grant(&env, 1, 0, max + 5).len(), max);
            assert_eq!(get_by_address(&env, &actor, 0, max + 5).len(), max);

            let tail = get_by_grant(&env, 1, max, max);
            assert_eq!(ids(&tail), [max + 1, max + 2, max + 3, max + 4, max + 5]);
            assert!(get_by_grant(&env, 1, 0, 0).is_empty());
        });
    }

    #[test]
    fn test_proof_hash_matches_documented_preimage() {
        use soroban_sdk::testutils::Ledger;

        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 123_456);
        let actor = Address::generate(&env);

        with_contract(&env, || {
            // All optional fields present.
            record(
                &env,
                ContributionType::MilestoneDelivered,
                &actor,
                42,
                Some(2),
                Some(-5_000),
                None,
                Vec::new(&env),
            );
            // Both optional fields absent.
            record(
                &env,
                ContributionType::MilestoneReviewed,
                &actor,
                42,
                None,
                None,
                None,
                Vec::new(&env),
            );

            let full = proof_hash(&env, 1).unwrap();
            assert_eq!(full.len(), 32);
            assert_eq!(
                full,
                expected_proof_hash(&env, 42, Some(2), Some(-5_000), 123_456, 1)
            );

            let bare = proof_hash(&env, 2).unwrap();
            assert_eq!(bare, expected_proof_hash(&env, 42, None, None, 123_456, 2));
            assert_ne!(full, bare);
        });
    }

    #[test]
    fn test_proof_hash_is_deterministic_across_environments() {
        use soroban_sdk::testutils::Ledger;

        fn hash_in_fresh_env() -> std::vec::Vec<u8> {
            let env = Env::default();
            env.ledger().with_mut(|li| li.timestamp = 99);
            let actor = Address::generate(&env);
            let mut out = std::vec::Vec::new();
            with_contract(&env, || {
                record(
                    &env,
                    ContributionType::GrantFunded,
                    &actor,
                    5,
                    Some(1),
                    Some(777),
                    None,
                    Vec::new(&env),
                );
                out = proof_hash(&env, 1).unwrap().iter().collect();
            });
            out
        }

        // Two independent environments fed identical inputs must agree.
        assert_eq!(hash_in_fresh_env(), hash_in_fresh_env());
    }

    #[test]
    fn test_proof_hash_binds_record_id_and_ignores_actor_and_type() {
        let env = Env::default();
        let alice = Address::generate(&env);
        let bob = Address::generate(&env);

        with_contract(&env, || {
            record(
                &env,
                ContributionType::GrantFunded,
                &alice,
                1,
                Some(0),
                Some(100),
                None,
                Vec::new(&env),
            );
            record(
                &env,
                ContributionType::DisputeResolved,
                &bob,
                1,
                Some(0),
                Some(100),
                None,
                Vec::new(&env),
            );

            let h1 = proof_hash(&env, 1).unwrap();
            let h2 = proof_hash(&env, 2).unwrap();
            // Same grant/milestone/amount/timestamp: only the record id
            // differs in the preimage, which is enough to make hashes unique.
            assert_ne!(h1, h2);
            assert_eq!(h2, expected_proof_hash(&env, 1, Some(0), Some(100), 0, 2));
        });
    }

    #[test]
    fn test_proof_hash_returns_none_for_unknown_record() {
        let env = Env::default();
        let actor = Address::generate(&env);

        with_contract(&env, || {
            assert!(proof_hash(&env, 1).is_none());
            record_simple(&env, &actor, 1, Some(1));
            assert!(proof_hash(&env, 0).is_none());
            assert!(proof_hash(&env, 1).is_some());
            assert!(proof_hash(&env, 2).is_none());
        });
    }
}
