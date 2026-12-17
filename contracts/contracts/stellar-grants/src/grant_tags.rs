use crate::events::Events;
use crate::storage::Storage;
use crate::types::{ContractError, GrantCategory, GrantTag};
use soroban_sdk::{Address, Bytes, Env, String, Vec};

/// Maximum number of freeform tags allowed per grant.
pub const MAX_FREEFORM_TAGS: u32 = 10;
/// Maximum length (in bytes) of a single freeform tag string.
pub const MAX_TAG_LENGTH: u32 = 32;

/// Validate the tag count and per-tag length bounds.
fn validate_freeform_tags(tags: &Vec<String>) -> Result<(), ContractError> {
    if tags.len() > MAX_FREEFORM_TAGS {
        return Err(ContractError::TooManyTags);
    }
    for tag in tags.iter() {
        if tag.len() > MAX_TAG_LENGTH {
            return Err(ContractError::TagTooLong);
        }
    }
    Ok(())
}

pub fn create_category(
    env: &Env,
    admin: &Address,
    name: String,
    subcategories: Vec<String>,
) -> Result<u32, ContractError> {
    admin.require_auth();

    if let Some(current_admin) = crate::Storage::get_global_admin(env) {
        if current_admin != *admin {
            return Err(ContractError::Unauthorized);
        }
    }

    let mut categories = Storage::get_category_list(env);
    let id = categories.len();

    let category = GrantCategory {
        id,
        name: name.clone(),
        subcategories,
    };

    categories.push_back(category);
    Storage::set_category_list(env, &categories);
    Events::emit_category_created(env, id, admin.clone(), name);
    Ok(id)
}

pub fn tag_grant(
    env: &Env,
    owner: &Address,
    grant_id: u64,
    category_id: Option<u32>,
    subcategory: Option<String>,
    freeform_tags: Vec<String>,
) -> Result<(), ContractError> {
    owner.require_auth();

    let grant = Storage::get_grant_v(env, grant_id);
    if grant.owner != *owner {
        return Err(ContractError::Unauthorized);
    }

    validate_freeform_tags(&freeform_tags)?;

    if let Some(cat_id) = category_id {
        let categories = Storage::get_category_list(env);
        if !categories.iter().any(|c| c.id == cat_id) {
            return Err(ContractError::InvalidInput);
        }
    }

    let tag = GrantTag {
        grant_id,
        category_id,
        subcategory,
        freeform_tags: freeform_tags.clone(),
        tagged_by: owner.clone(),
        tagged_at: env.ledger().timestamp(),
    };

    // Clean up old indices if re-tagging
    if let Some(existing) = Storage::get_grant_tags(env, grant_id) {
        for old_tag in existing.freeform_tags.iter() {
            let hash = hash_tag(env, &old_tag);
            let index = Storage::get_tag_index(env, hash);
            let mut filtered = Vec::new(env);
            for idx_grant_id in index.iter() {
                if idx_grant_id != grant_id {
                    filtered.push_back(idx_grant_id);
                }
            }
            Storage::set_tag_index(env, hash, &filtered);
        }
        if let Some(old_cat) = existing.category_id {
            let mut cat_index = Storage::get_category_index(env, old_cat);
            let mut filtered = Vec::new(env);
            for idx_grant_id in cat_index.iter() {
                if idx_grant_id != grant_id {
                    filtered.push_back(idx_grant_id);
                }
            }
            Storage::set_category_index(env, old_cat, &filtered);
        }
    }

    Storage::set_grant_tags(env, &tag);

    if let Some(cat_id) = category_id {
        let mut cat_index = Storage::get_category_index(env, cat_id);
        let has_grant = cat_index.iter().any(|id| id == grant_id);
        if !has_grant {
            cat_index.push_back(grant_id);
            Storage::set_category_index(env, cat_id, &cat_index);
        }
    }

    for tag_str in freeform_tags.iter() {
        let hash = hash_tag(env, &tag_str);
        let mut index = Storage::get_tag_index(env, hash);
        let has_grant = index.iter().any(|id| id == grant_id);
        if !has_grant {
            index.push_back(grant_id);
            Storage::set_tag_index(env, hash, &index);
        }
    }

    Events::emit_grant_tagged(env, grant_id, owner.clone(), category_id);
    Ok(())
}

pub fn update_tags(
    env: &Env,
    owner: &Address,
    grant_id: u64,
    freeform_tags: Vec<String>,
) -> Result<(), ContractError> {
    owner.require_auth();

    let grant = Storage::get_grant_v(env, grant_id);
    if grant.owner != *owner {
        return Err(ContractError::Unauthorized);
    }

    validate_freeform_tags(&freeform_tags)?;

    let mut tag = Storage::get_grant_tags(env, grant_id).ok_or(ContractError::InvalidState)?;

    // Remove the old tags from the search index before updating, keeping the
    // index consistent with the tag data we are about to write.
    for old_tag in tag.freeform_tags.iter() {
        let hash = hash_tag(env, &old_tag);
        let index = Storage::get_tag_index(env, hash);
        let mut filtered = Vec::new(env);
        for idx_grant_id in index.iter() {
            if idx_grant_id != grant_id {
                filtered.push_back(idx_grant_id);
            }
        }
        Storage::set_tag_index(env, hash, &filtered);
    }

    for tag_str in freeform_tags.iter() {
        let hash = hash_tag(env, &tag_str);
        let mut index = Storage::get_tag_index(env, hash);
        let has_grant = index.iter().any(|id| id == grant_id);
        if !has_grant {
            index.push_back(grant_id);
            Storage::set_tag_index(env, hash, &index);
        }
    }

    tag.freeform_tags = freeform_tags;
    Storage::set_grant_tags(env, &tag);
    Events::emit_grant_tags_updated(env, grant_id, owner.clone());
    Ok(())
}

pub fn get_tags(env: &Env, grant_id: u64) -> Option<GrantTag> {
    Storage::get_grant_tags(env, grant_id)
}

pub fn find_by_tag(env: &Env, tag: &String, offset: u32, limit: u32) -> Vec<u64> {
    let hash = hash_tag(env, tag);
    let index = Storage::get_tag_index(env, hash);
    let limit = (limit as usize).min(50);
    let offset = offset as usize;
    let mut result = Vec::new(env);

    for i in offset..offset + limit {
        if (i as u32) < index.len() {
            result.push_back(index.get(i as u32).unwrap());
        } else {
            break;
        }
    }

    result
}

pub fn find_by_category(env: &Env, category_id: u32, offset: u32, limit: u32) -> Vec<u64> {
    let categories = Storage::get_category_list(env);
    if !categories.iter().any(|c| c.id == category_id) {
        return Vec::new(env);
    }

    let index = Storage::get_category_index(env, category_id);
    let limit = (limit as usize).min(50);
    let offset = offset as usize;
    let mut result = Vec::new(env);

    for i in offset..offset + limit {
        if (i as u32) < index.len() {
            result.push_back(index.get(i as u32).unwrap());
        } else {
            break;
        }
    }

    result
}

pub fn list_categories(env: &Env) -> Vec<GrantCategory> {
    Storage::get_category_list(env)
}

pub fn remove_tag(
    env: &Env,
    owner: &Address,
    grant_id: u64,
    tag: &String,
) -> Result<(), ContractError> {
    owner.require_auth();

    let grant = Storage::get_grant_v(env, grant_id);
    if grant.owner != *owner {
        return Err(ContractError::Unauthorized);
    }

    let mut tag_obj = Storage::get_grant_tags(env, grant_id).ok_or(ContractError::InvalidState)?;

    let mut filtered_tags = Vec::new(env);
    for existing_tag in tag_obj.freeform_tags.iter() {
        if existing_tag != *tag {
            filtered_tags.push_back(existing_tag);
        }
    }
    tag_obj.freeform_tags = filtered_tags;
    Storage::set_grant_tags(env, &tag_obj);

    let hash = hash_tag(env, tag);
    let index = Storage::get_tag_index(env, hash);
    let mut filtered_index = Vec::new(env);
    for idx_grant_id in index.iter() {
        if idx_grant_id != grant_id {
            filtered_index.push_back(idx_grant_id);
        }
    }
    Storage::set_tag_index(env, hash, &filtered_index);
    Events::emit_grant_tag_removed(env, grant_id, owner.clone(), tag.clone());

    Ok(())
}

fn hash_tag(env: &Env, tag: &String) -> u32 {
    let bytes: Bytes = tag.clone().into();
    let hash = env.crypto().keccak256(&bytes);
    let hash_bytes = hash.to_array();
    u32::from_be_bytes([hash_bytes[0], hash_bytes[1], hash_bytes[2], hash_bytes[3]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Grant, GrantStatus};
    use crate::StellarGrantsContract;
    use soroban_sdk::testutils::Address as _;
    use soroban_sdk::{Address, Env, String, Vec};

    fn setup(env: &Env) -> Address {
        env.mock_all_auths();
        env.register(StellarGrantsContract, ())
    }

    fn setup_grant(env: &Env, grant_id: u64, owner: &Address) {
        let grant = Grant {
            id: grant_id,
            owner: owner.clone(),
            title: String::from_str(env, "Test Grant"),
            description: String::from_str(env, "Description"),
            token: Address::generate(env),
            status: GrantStatus::Active,
            total_amount: 1000,
            milestone_amount: 1000,
            reviewers: Vec::new(env),
            total_milestones: 1,
            milestones_paid_out: 0,
            escrow_balance: 1000,
            funders: Vec::new(env),
            reason: None,
            timestamp: 0,
            require_compliance: None,
        };
        Storage::set_grant(env, grant_id, &grant);
    }

    #[test]
    fn test_hash_tag_same_length_different_content_no_collision() {
        let env = Env::default();
        let tag_a = String::from_str(&env, "rust");
        let tag_b = String::from_str(&env, "defi");
        assert_eq!(tag_a.len(), tag_b.len());
        assert_ne!(hash_tag(&env, &tag_a), hash_tag(&env, &tag_b));
    }

    #[test]
    fn test_hash_tag_identical_strings_same_hash() {
        let env = Env::default();
        let tag_a = String::from_str(&env, "soroban");
        let tag_b = String::from_str(&env, "soroban");
        assert_eq!(hash_tag(&env, &tag_a), hash_tag(&env, &tag_b));
    }

    #[test]
    fn test_find_by_tag_no_collision_for_same_length_tags() {
        let env = Env::default();
        let contract_id = setup(&env);
        let owner = Address::generate(&env);
        let mut tags1 = Vec::new(&env);
        tags1.push_back(String::from_str(&env, "rust"));
        let mut tags2 = Vec::new(&env);
        tags2.push_back(String::from_str(&env, "defi"));

        env.as_contract(&contract_id, || {
            setup_grant(&env, 1, &owner);
            setup_grant(&env, 2, &owner);
            tag_grant(&env, &owner, 1, None, None, tags1).unwrap();
        });

        env.as_contract(&contract_id, || {
            tag_grant(&env, &owner, 2, None, None, tags2).unwrap();
        });

        env.as_contract(&contract_id, || {
            let rust_results = find_by_tag(&env, &String::from_str(&env, "rust"), 0, 50);
            let defi_results = find_by_tag(&env, &String::from_str(&env, "defi"), 0, 50);

            assert_eq!(rust_results.len(), 1);
            assert_eq!(rust_results.get(0).unwrap(), 1);
            assert_eq!(defi_results.len(), 1);
            assert_eq!(defi_results.get(0).unwrap(), 2);
        });
    }

    #[test]
    fn test_find_by_category_returns_tagged_grants() {
        let env = Env::default();
        let contract_id = setup(&env);
        let admin = Address::generate(&env);
        let owner = Address::generate(&env);

        let cat_id = env.as_contract(&contract_id, || {
            Storage::set_global_admin(&env, &admin);
            let subs = Vec::new(&env);
            let cat_id =
                create_category(&env, &admin, String::from_str(&env, "Infrastructure"), subs)
                    .unwrap();
            setup_grant(&env, 10, &owner);
            setup_grant(&env, 20, &owner);
            setup_grant(&env, 30, &owner);
            cat_id
        });

        let tags = Vec::new(&env);
        env.as_contract(&contract_id, || {
            tag_grant(&env, &owner, 10, Some(cat_id), None, tags.clone()).unwrap();
        });
        env.as_contract(&contract_id, || {
            tag_grant(&env, &owner, 20, Some(cat_id), None, tags.clone()).unwrap();
        });

        env.as_contract(&contract_id, || {
            let results = find_by_category(&env, cat_id, 0, 50);
            assert_eq!(results.len(), 2);
            assert_eq!(results.get(0).unwrap(), 10);
            assert_eq!(results.get(1).unwrap(), 20);

            let results_30 = find_by_category(&env, cat_id, 0, 50);
            assert!(!results_30.iter().any(|id| id == 30));
        });
    }

    #[test]
    fn test_find_by_category_pagination() {
        let env = Env::default();
        let contract_id = setup(&env);
        let admin = Address::generate(&env);
        let owner = Address::generate(&env);

        let cat_id = env.as_contract(&contract_id, || {
            Storage::set_global_admin(&env, &admin);
            let subs = Vec::new(&env);
            create_category(&env, &admin, String::from_str(&env, "DeFi"), subs).unwrap()
        });

        let tags = Vec::new(&env);
        for i in 0..5u64 {
            env.as_contract(&contract_id, || {
                setup_grant(&env, i, &owner);
                tag_grant(&env, &owner, i, Some(cat_id), None, tags.clone()).unwrap();
            });
        }

        env.as_contract(&contract_id, || {
            let page1 = find_by_category(&env, cat_id, 0, 2);
            assert_eq!(page1.len(), 2);
            assert_eq!(page1.get(0).unwrap(), 0);
            assert_eq!(page1.get(1).unwrap(), 1);

            let page2 = find_by_category(&env, cat_id, 2, 2);
            assert_eq!(page2.len(), 2);
            assert_eq!(page2.get(0).unwrap(), 2);
            assert_eq!(page2.get(1).unwrap(), 3);
        });
    }

    #[test]
    fn test_find_by_category_invalid_category_returns_empty() {
        let env = Env::default();
        let contract_id = setup(&env);

        env.as_contract(&contract_id, || {
            let results = find_by_category(&env, 999, 0, 50);
            assert_eq!(results.len(), 0);
        });
    }

    #[test]
    fn test_category_index_cleaned_on_retag() {
        let env = Env::default();
        let contract_id = setup(&env);
        let admin = Address::generate(&env);
        let owner = Address::generate(&env);
        let subs = Vec::new(&env);

        let cat_a = env.as_contract(&contract_id, || {
            Storage::set_global_admin(&env, &admin);
            create_category(&env, &admin, String::from_str(&env, "CatA"), subs.clone()).unwrap()
        });
        let cat_b = env.as_contract(&contract_id, || {
            create_category(&env, &admin, String::from_str(&env, "CatB"), subs).unwrap()
        });
        env.as_contract(&contract_id, || {
            setup_grant(&env, 1, &owner);
        });
        let tags = Vec::new(&env);
        env.as_contract(&contract_id, || {
            tag_grant(&env, &owner, 1, Some(cat_a), None, tags.clone()).unwrap();
        });
        env.as_contract(&contract_id, || {
            assert_eq!(find_by_category(&env, cat_a, 0, 50).len(), 1);
        });

        env.as_contract(&contract_id, || {
            tag_grant(&env, &owner, 1, Some(cat_b), None, tags).unwrap();
        });
        env.as_contract(&contract_id, || {
            assert_eq!(find_by_category(&env, cat_a, 0, 50).len(), 0);
            assert_eq!(find_by_category(&env, cat_b, 0, 50).len(), 1);
        });
    }

    fn make_tags(env: &Env, count: u32, len: usize) -> Vec<String> {
        let mut tags = Vec::new(env);
        let mut buf = [b'a'; 64];
        for i in 0..count {
            buf[0] = b'a' + (i as u8);
            tags.push_back(String::from_bytes(env, &buf[..len]));
        }
        tags
    }

    #[test]
    fn test_tag_at_max_length_and_count_accepted() {
        let env = Env::default();
        let contract_id = setup(&env);
        let owner = Address::generate(&env);
        let tags = make_tags(&env, MAX_FREEFORM_TAGS, MAX_TAG_LENGTH as usize);
        env.as_contract(&contract_id, || {
            setup_grant(&env, 1, &owner);
            assert_eq!(tag_grant(&env, &owner, 1, None, None, tags), Ok(()));
        });
    }

    #[test]
    fn test_tag_too_long_rejected() {
        let env = Env::default();
        let contract_id = setup(&env);
        let owner = Address::generate(&env);
        let tags = make_tags(&env, 1, MAX_TAG_LENGTH as usize + 1);
        env.as_contract(&contract_id, || {
            setup_grant(&env, 1, &owner);
            assert_eq!(
                tag_grant(&env, &owner, 1, None, None, tags),
                Err(ContractError::TagTooLong)
            );
        });
    }

    #[test]
    fn test_too_many_tags_rejected() {
        let env = Env::default();
        let contract_id = setup(&env);
        let owner = Address::generate(&env);
        let tags = make_tags(&env, MAX_FREEFORM_TAGS + 1, 8);
        env.as_contract(&contract_id, || {
            setup_grant(&env, 1, &owner);
            assert_eq!(
                tag_grant(&env, &owner, 1, None, None, tags),
                Err(ContractError::TooManyTags)
            );
        });
    }

    #[test]
    fn test_update_tags_enforces_bounds() {
        let env = Env::default();
        let contract_id = setup(&env);
        let owner = Address::generate(&env);
        let ok_tags = make_tags(&env, 2, 8);
        let long_tags = make_tags(&env, 1, MAX_TAG_LENGTH as usize + 1);
        let many_tags = make_tags(&env, MAX_FREEFORM_TAGS + 1, 8);
        env.as_contract(&contract_id, || {
            setup_grant(&env, 1, &owner);
            tag_grant(&env, &owner, 1, None, None, ok_tags).unwrap();
        });
        env.as_contract(&contract_id, || {
            assert_eq!(
                update_tags(&env, &owner, 1, long_tags),
                Err(ContractError::TagTooLong)
            );
        });
        env.as_contract(&contract_id, || {
            assert_eq!(
                update_tags(&env, &owner, 1, many_tags),
                Err(ContractError::TooManyTags)
            );
        });
        env.as_contract(&contract_id, || {
            // Original tags untouched after rejected updates.
            assert_eq!(get_tags(&env, 1).unwrap().freeform_tags.len(), 2);
        });
    }
}
