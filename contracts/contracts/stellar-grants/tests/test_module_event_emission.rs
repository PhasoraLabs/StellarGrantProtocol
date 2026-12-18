//! Event emission tests for evidence schemas (#1563), grant renewals (#1564),
//! grant tags (#1565) and grant transfers (#1566).

use soroban_sdk::testutils::{Address as _, Events};
use soroban_sdk::{Address, Env, Map, String, Vec};
use stellar_grants::{
    EvidenceField, EvidenceFieldType, StellarGrantsContract, StellarGrantsContractClient,
    TransferableRole,
};

struct Setup<'a> {
    env: Env,
    client: StellarGrantsContractClient<'a>,
    owner: Address,
    reviewer: Address,
    grant_id: u64,
}

fn setup<'a>() -> Setup<'a> {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(StellarGrantsContract, ());
    let client = StellarGrantsContractClient::new(&env, &contract_id);
    let owner = Address::generate(&env);
    let reviewer = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(Address::generate(&env))
        .address();
    let reviewers = Vec::from_array(&env, [reviewer.clone()]);
    let grant_id = client.grant_create(
        &owner,
        &String::from_str(&env, "Event Grant"),
        &String::from_str(&env, "Testing module events"),
        &token,
        &100,
        &100,
        &1,
        &reviewers,
    );
    Setup {
        env,
        client,
        owner,
        reviewer,
        grant_id,
    }
}

/// Number of events in the last invocation whose first topic is `name`.
fn count_events(env: &Env, name: &str) -> usize {
    let needle = format!("({})", name);
    env.events()
        .all()
        .events()
        .iter()
        .filter(|e| format!("{:?}", e).contains(&needle))
        .count()
}

fn assert_emitted(env: &Env, name: &str) {
    assert_eq!(count_events(env, name), 1, "expected one `{}` event", name);
}

// ── #1563: evidence_schema.rs ───────────────────────────────────────────────

#[test]
fn set_evidence_schema_emits_event() {
    let s = setup();
    let fields = Vec::from_array(
        &s.env,
        [EvidenceField {
            name: String::from_str(&s.env, "repo"),
            field_type: EvidenceFieldType::Url,
            required: true,
        }],
    );
    s.client
        .set_evidence_schema(&s.owner, &s.grant_id, &0, &fields);
    assert_emitted(&s.env, "evidence_schema_set");
}

#[test]
fn submit_structured_evidence_emits_event() {
    let s = setup();
    let mut values = Map::new(&s.env);
    values.set(
        String::from_str(&s.env, "repo"),
        String::from_str(&s.env, "https://example.com"),
    );
    s.client
        .submit_structured_evidence(&s.owner, &s.grant_id, &0, &values);
    assert_emitted(&s.env, "evidence_submitted");
}

#[test]
fn rejected_evidence_does_not_emit_event() {
    let s = setup();
    let stranger = Address::generate(&s.env);
    let values = Map::new(&s.env);
    let res = s
        .client
        .try_submit_structured_evidence(&stranger, &s.grant_id, &0, &values);
    assert!(res.is_err());
    assert_eq!(count_events(&s.env, "evidence_submitted"), 0);
}

// ── #1564: grant_renewal.rs ─────────────────────────────────────────────────

fn propose_renewal(s: &Setup) {
    s.client.renewal_propose(
        &s.owner,
        &s.grant_id,
        &String::from_str(&s.env, "Renewed"),
        &String::from_str(&s.env, "Round two"),
        &200,
        &2,
        &true,
        &true,
        &1000,
    );
}

#[test]
fn renewal_propose_emits_event() {
    let s = setup();
    propose_renewal(&s);
    assert_emitted(&s.env, "renewal_proposed");
}

#[test]
fn renewal_approve_and_activate_emit_events() {
    let s = setup();
    propose_renewal(&s);
    s.client.renewal_approve(&s.reviewer, &s.grant_id);
    assert_emitted(&s.env, "renewal_approved");

    let new_grant_id = s.client.renewal_activate(&s.owner, &s.grant_id);
    assert_ne!(new_grant_id, s.grant_id);
    assert_emitted(&s.env, "renewal_activated");
}

#[test]
fn renewal_decline_emits_event() {
    let s = setup();
    propose_renewal(&s);
    s.client.renewal_decline(&s.owner, &s.grant_id);
    assert_emitted(&s.env, "renewal_declined");
}

// ── #1565: grant_tags.rs ────────────────────────────────────────────────────

#[test]
fn create_category_emits_event() {
    let s = setup();
    let admin = Address::generate(&s.env);
    s.client.tags_create_category(
        &admin,
        &String::from_str(&s.env, "Infrastructure"),
        &Vec::new(&s.env),
    );
    assert_emitted(&s.env, "category_created");
}

#[test]
fn tag_update_and_remove_emit_events() {
    let s = setup();
    let tags = Vec::from_array(
        &s.env,
        [
            String::from_str(&s.env, "defi"),
            String::from_str(&s.env, "tooling"),
        ],
    );
    s.client
        .tags_tag_grant(&s.owner, &s.grant_id, &None, &None, &tags);
    assert_emitted(&s.env, "grant_tagged");

    let updated = Vec::from_array(&s.env, [String::from_str(&s.env, "defi")]);
    s.client.tags_update_tags(&s.owner, &s.grant_id, &updated);
    assert_emitted(&s.env, "grant_tags_updated");

    s.client
        .tags_remove_tag(&s.owner, &s.grant_id, &String::from_str(&s.env, "defi"));
    assert_emitted(&s.env, "grant_tag_removed");
}

// ── #1566: grant_transfer.rs ────────────────────────────────────────────────

#[test]
fn grant_transfer_propose_and_accept_emit_events() {
    let s = setup();
    let new_owner = Address::generate(&s.env);
    s.client.propose_grant_transfer(
        &s.owner,
        &s.grant_id,
        &new_owner,
        &TransferableRole::Owner,
        &None,
    );
    assert_emitted(&s.env, "transfer_proposed");

    s.client.accept_grant_transfer(&new_owner, &s.grant_id);
    assert_emitted(&s.env, "transfer_accepted");
}

#[test]
fn unauthorized_transfer_proposal_does_not_emit_event() {
    let s = setup();
    let stranger = Address::generate(&s.env);
    let res = s.client.try_propose_grant_transfer(
        &stranger,
        &s.grant_id,
        &stranger,
        &TransferableRole::Owner,
        &None,
    );
    assert!(res.is_err());
    assert_eq!(count_events(&s.env, "transfer_proposed"), 0);
}
