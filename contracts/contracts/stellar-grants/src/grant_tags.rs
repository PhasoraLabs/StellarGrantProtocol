//! Grant categories and freeform tags, with lookup indexes.
//!
//! Two independent ways to classify a grant, both set by the grant's owner and
//! both searchable:
//!
//! * **Category** - one entry from a protocol-wide list. Categories are created
//!   by the global admin ([`create_category`]) and are never renamed or deleted.
//!   A grant has at most one category, plus an optional `subcategory` string.
//! * **Freeform tags** - up to [`MAX_FREEFORM_TAGS`] short strings chosen by the
//!   owner, each at most [`MAX_TAG_LENGTH`] bytes.
//!
//! | Function | Contract entrypoint | Who may call it |
//! |----------|---------------------|-----------------|
//! | [`create_category`] | `tags_create_category` | the global admin |
//! | [`tag_grant`] | `tags_tag_grant` | the grant's owner |
//! | [`update_tags`] | `tags_update_tags` | the grant's owner |
//! | [`remove_tag`] | `tags_remove_tag` | the grant's owner |
//! | [`get_tags`] | `tags_get_tags` | anyone |
//! | [`find_by_tag`] | `tags_find_by_tag` | anyone |
//! | [`find_by_category`] | `tags_find_by_category` | anyone |
//! | [`list_categories`] | `tags_list_categories` | anyone |
//!
//! # Storage and indexes
//!
//! * `GrantKey::CategoryList` - the ordered list of every [`GrantCategory`]. A
//!   category's `id` is its position in this list, starting at `0`.
//! * `GrantKey::Tags(grant_id)` - the grant's single [`GrantTag`] record.
//! * `GrantKey::CategoryIndex(category_id)` - grant ids carrying that category,
//!   in the order they were tagged.
//! * `GrantKey::TagIndex(hash)` - grant ids carrying a freeform tag, in the order
//!   they were tagged. The key is a **32-bit hash of the tag text** (the first
//!   four bytes of its keccak256), not the text itself.
//!
//! The write functions keep these indexes in step with the grant's record: tagging
//! again, updating, or removing a tag first removes the grant from the buckets it
//! no longer belongs to. All entries are persistent and have their TTL extended
//! whenever they are read or written.
//!
//! # Things to know
//!
//! * Because tag lookups go through a 32-bit hash, two different tags can in
//!   principle share a bucket, and [`find_by_tag`] would then return grants for
//!   both. Treat results as candidates if exactness matters.
//! * `subcategory` is stored as given. It is not checked against the category's
//!   `subcategories` and has no index of its own.
//! * Duplicate strings in a tag list are allowed. They count toward the limit but
//!   the grant appears in that tag's index only once.
//! * [`create_category`] only restricts callers once a global admin has been set.
//!   Before that, any address that authorizes the call can create a category.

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

/// Adds a category to the protocol-wide category list.
///
/// The new category's `id` is the current length of the list, so ids are
/// sequential from `0` and never reused. Names are not checked for uniqueness
/// and `subcategories` has no size limit. Categories cannot be renamed or
/// removed afterwards.
///
/// Only the global admin may create categories **once one has been set**. While
/// no global admin exists, the admin check is skipped and any address that
/// authorizes the call can create a category.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `admin` - Address creating the category; must authorize the call and, when
///   a global admin is set, must be that admin
/// * `name` - Display name of the category
/// * `subcategories` - Suggested subcategory names for this category
///
/// # Returns
/// The new category's ID. Publishes `CategoryCreated`.
///
/// # Errors
/// * `ContractError::Unauthorized` - if a global admin is set and `admin` is
///   not that address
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

/// Sets a grant's category, subcategory and freeform tags, replacing any earlier
/// tagging.
///
/// Writes one [`GrantTag`] record for the grant and updates the lookup indexes.
/// If the grant was tagged before, the old record is replaced as a whole and the
/// grant is first removed from its previous category index and from the index of
/// every previous tag, so [`find_by_category`] and [`find_by_tag`] never return a
/// stale match. To change only the freeform tags, use [`update_tags`].
///
/// Validation, in order: the caller must own the grant, the tag list must be
/// within [`MAX_FREEFORM_TAGS`] / [`MAX_TAG_LENGTH`], then the category must
/// exist. Nothing is written if any check fails.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `owner` - Owner of the grant; must authorize the call
/// * `grant_id` - ID of the grant to tag
/// * `category_id` - Category from [`list_categories`], or `None` for no category
/// * `subcategory` - Free text stored alongside the category; not validated
///   against the category's `subcategories`
/// * `freeform_tags` - Up to [`MAX_FREEFORM_TAGS`] tags of at most
///   [`MAX_TAG_LENGTH`] bytes each
///
/// # Returns
/// `Ok(())` once the record and indexes are written. Publishes `GrantTagged`
/// with the category id.
///
/// # Errors
/// * `ContractError::Unauthorized` - if `owner` does not own the grant
/// * `ContractError::TooManyTags` - if `freeform_tags` has more than
///   [`MAX_FREEFORM_TAGS`] entries
/// * `ContractError::TagTooLong` - if any tag is longer than [`MAX_TAG_LENGTH`]
///   bytes
/// * `ContractError::InvalidInput` - if `category_id` does not exist
///
/// Panics with `ContractError::GrantNotFound` if `grant_id` does not exist.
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

/// Replaces a grant's freeform tags, leaving its category and subcategory alone.
///
/// The grant must already have been tagged with [`tag_grant`]; this function
/// does not create a record. Every previous tag is removed from the search index
/// and the new ones are added, so the indexes match the new list exactly. The
/// category index is untouched. The same limits as [`tag_grant`] apply.
///
/// Passing an empty list clears all freeform tags while keeping the record.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `owner` - Owner of the grant; must authorize the call
/// * `grant_id` - ID of the grant whose tags are being replaced
/// * `freeform_tags` - The complete new tag list (not a delta)
///
/// # Returns
/// `Ok(())` once the record and indexes are updated. Publishes
/// `GrantTagsUpdated`.
///
/// # Errors
/// * `ContractError::Unauthorized` - if `owner` does not own the grant
/// * `ContractError::TooManyTags` - if the list is over [`MAX_FREEFORM_TAGS`]
/// * `ContractError::TagTooLong` - if any tag is over [`MAX_TAG_LENGTH`] bytes
/// * `ContractError::InvalidState` - if the grant has never been tagged
///
/// Panics with `ContractError::GrantNotFound` if `grant_id` does not exist.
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

/// Reads a grant's tag record.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `grant_id` - ID of the grant
///
/// # Returns
/// `Some(GrantTag)` with the category, subcategory, freeform tags, who tagged it
/// and when; `None` if the grant has never been tagged (or does not exist).
///
/// # Errors
/// None.
pub fn get_tags(env: &Env, grant_id: u64) -> Option<GrantTag> {
    Storage::get_grant_tags(env, grant_id)
}

/// Lists the grants carrying a freeform tag, one page at a time.
///
/// The tag is matched through its 32-bit hash (see the module docs), so the match
/// is exact for the same text but a hash collision with a different tag is
/// possible in principle. Results are grant ids in the order they were tagged.
/// A tag nobody uses returns an empty list.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `tag` - The tag text to look up; case-sensitive
/// * `offset` - Number of matches to skip
/// * `limit` - Maximum matches to return; values above `50` are treated as `50`
///
/// # Returns
/// Up to `min(limit, 50)` grant ids starting at `offset`; empty if `offset` is
/// past the end.
///
/// # Errors
/// None.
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

/// Lists the grants filed under a category, one page at a time.
///
/// Results are grant ids in the order they were tagged. Pagination works as in
/// [`find_by_tag`]: `limit` is capped at `50` and an `offset` past the end gives
/// an empty list.
///
/// A `category_id` that does not exist returns an empty list rather than an
/// error, so "no such category" and "category with no grants" look the same. Use
/// [`list_categories`] to tell them apart.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `category_id` - ID of the category to look up
/// * `offset` - Number of matches to skip
/// * `limit` - Maximum matches to return; values above `50` are treated as `50`
///
/// # Returns
/// Up to `min(limit, 50)` grant ids starting at `offset`.
///
/// # Errors
/// None.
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

/// Lists every category, in creation order.
///
/// A category's `id` equals its position in the returned list. Returns an empty
/// list before any category has been created. Not paginated.
///
/// # Arguments
/// * `env` - The Soroban environment
///
/// # Returns
/// All [`GrantCategory`] entries.
///
/// # Errors
/// None.
pub fn list_categories(env: &Env) -> Vec<GrantCategory> {
    Storage::get_category_list(env)
}

/// Removes one freeform tag from a grant.
///
/// Drops every occurrence of `tag` from the grant's record and removes the grant
/// from that tag's search index. The category and subcategory are untouched.
///
/// The grant must already have a tag record. The tag does not need to be on the
/// grant: removing one it does not carry leaves the record unchanged and still
/// succeeds, and `GrantTagRemoved` is still published. Callers who care should
/// check [`get_tags`] first.
///
/// # Arguments
/// * `env` - The Soroban environment
/// * `owner` - Owner of the grant; must authorize the call
/// * `grant_id` - ID of the grant
/// * `tag` - The tag text to remove; case-sensitive
///
/// # Returns
/// `Ok(())`. Publishes `GrantTagRemoved` with the tag text.
///
/// # Errors
/// * `ContractError::Unauthorized` - if `owner` does not own the grant
/// * `ContractError::InvalidState` - if the grant has never been tagged
///
/// Panics with `ContractError::GrantNotFound` if `grant_id` does not exist.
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

/// Maps a tag to its index bucket: the first four bytes of its keccak256 hash,
/// read big-endian. Equal text always gives the same bucket; different text can
/// collide in principle because only 32 bits are kept.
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

    // ── documented behaviour (#1544) ───────────────────────────────────────
    //
    // Each test pins a claim made in the rustdoc above, so the docs cannot drift
    // from the code.

    fn tag_list(env: &Env, tags: &[&str]) -> Vec<String> {
        let mut out = Vec::new(env);
        for tag in tags {
            out.push_back(String::from_str(env, tag));
        }
        out
    }

    /// A contract with a global admin, one grant (id 1) owned by `owner`.
    fn tagged_setup() -> (Env, Address, Address, Address) {
        let env = Env::default();
        let contract_id = setup(&env);
        let admin = Address::generate(&env);
        let owner = Address::generate(&env);
        env.as_contract(&contract_id, || {
            Storage::set_global_admin(&env, &admin);
            setup_grant(&env, 1, &owner);
        });
        (env, contract_id, admin, owner)
    }

    fn category(env: &Env, cid: &Address, admin: &Address, name: &str) -> u32 {
        env.as_contract(cid, || {
            create_category(env, admin, String::from_str(env, name), Vec::new(env)).unwrap()
        })
    }

    fn tag(
        env: &Env,
        cid: &Address,
        owner: &Address,
        grant_id: u64,
        category_id: Option<u32>,
        tags: &[&str],
    ) -> Result<(), ContractError> {
        env.as_contract(cid, || {
            tag_grant(env, owner, grant_id, category_id, None, tag_list(env, tags))
        })
    }

    fn by_tag(env: &Env, cid: &Address, text: &str) -> Vec<u64> {
        env.as_contract(cid, || {
            find_by_tag(env, &String::from_str(env, text), 0, 50)
        })
    }

    fn record(env: &Env, cid: &Address, grant_id: u64) -> Option<GrantTag> {
        env.as_contract(cid, || get_tags(env, grant_id))
    }

    #[test]
    fn create_category_ids_are_sequential_and_listed_in_creation_order() {
        let (env, cid, admin, _) = tagged_setup();
        assert_eq!(category(&env, &cid, &admin, "Infra"), 0);
        assert_eq!(category(&env, &cid, &admin, "DeFi"), 1);
        // Names are not required to be unique.
        assert_eq!(category(&env, &cid, &admin, "DeFi"), 2);

        env.as_contract(&cid, || {
            let list = list_categories(&env);
            assert_eq!(list.len(), 3);
            for (position, category) in list.iter().enumerate() {
                assert_eq!(category.id, position as u32);
            }
            assert_eq!(list.get(0).unwrap().name, String::from_str(&env, "Infra"));
        });
    }

    #[test]
    fn list_categories_is_empty_before_any_category_exists() {
        let env = Env::default();
        let cid = setup(&env);
        env.as_contract(&cid, || assert_eq!(list_categories(&env).len(), 0));
    }

    #[test]
    fn create_category_rejects_a_non_admin_once_an_admin_is_set() {
        let (env, cid, _admin, _) = tagged_setup();
        let stranger = Address::generate(&env);
        let result = env.as_contract(&cid, || {
            create_category(&env, &stranger, String::from_str(&env, "X"), Vec::new(&env))
        });
        assert_eq!(result, Err(ContractError::Unauthorized));
        env.as_contract(&cid, || assert_eq!(list_categories(&env).len(), 0));
    }

    #[test]
    fn create_category_is_open_to_any_caller_until_an_admin_is_set() {
        let env = Env::default();
        let cid = setup(&env);
        let anyone = Address::generate(&env);
        let id = env.as_contract(&cid, || {
            assert!(Storage::get_global_admin(&env).is_none());
            create_category(
                &env,
                &anyone,
                String::from_str(&env, "Open"),
                Vec::new(&env),
            )
        });
        assert_eq!(id, Ok(0));
    }

    #[test]
    fn tag_grant_rejects_a_caller_who_does_not_own_the_grant() {
        let (env, cid, _, _owner) = tagged_setup();
        let stranger = Address::generate(&env);
        assert_eq!(
            tag(&env, &cid, &stranger, 1, None, &["rust"]),
            Err(ContractError::Unauthorized)
        );
        assert!(record(&env, &cid, 1).is_none());
    }

    #[test]
    fn tag_grant_enforces_the_tag_count_and_length_limits() {
        let (env, cid, _, owner) = tagged_setup();

        // Exactly the maximum count is allowed...
        let ten = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];
        assert_eq!(ten.len() as u32, MAX_FREEFORM_TAGS);
        assert_eq!(tag(&env, &cid, &owner, 1, None, &ten), Ok(()));

        // ...one more is not, and the existing record is left alone.
        let eleven = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"];
        assert_eq!(
            tag(&env, &cid, &owner, 1, None, &eleven),
            Err(ContractError::TooManyTags)
        );
        assert_eq!(record(&env, &cid, 1).unwrap().freeform_tags.len(), 10);

        // Exactly the maximum length is allowed, one byte more is not.
        let max_len = "x".repeat(MAX_TAG_LENGTH as usize);
        assert_eq!(
            tag(&env, &cid, &owner, 1, None, &[max_len.as_str()]),
            Ok(())
        );
        let too_long = "x".repeat(MAX_TAG_LENGTH as usize + 1);
        assert_eq!(
            tag(&env, &cid, &owner, 1, None, &[too_long.as_str()]),
            Err(ContractError::TagTooLong)
        );
        assert_eq!(record(&env, &cid, 1).unwrap().freeform_tags.len(), 1);
    }

    #[test]
    fn tag_grant_rejects_an_unknown_category_and_writes_nothing() {
        let (env, cid, _, owner) = tagged_setup();
        assert_eq!(
            tag(&env, &cid, &owner, 1, Some(7), &["rust"]),
            Err(ContractError::InvalidInput)
        );
        assert!(record(&env, &cid, 1).is_none());
        assert_eq!(by_tag(&env, &cid, "rust").len(), 0);
    }

    #[test]
    fn tag_grant_stores_the_subcategory_without_validating_it() {
        let (env, cid, admin, owner) = tagged_setup();
        let cat = category(&env, &cid, &admin, "Infra"); // has no subcategories
        env.as_contract(&cid, || {
            tag_grant(
                &env,
                &owner,
                1,
                Some(cat),
                Some(String::from_str(&env, "not-a-real-subcategory")),
                Vec::new(&env),
            )
        })
        .unwrap();
        assert_eq!(
            record(&env, &cid, 1).unwrap().subcategory,
            Some(String::from_str(&env, "not-a-real-subcategory"))
        );
    }

    #[test]
    fn tag_grant_replaces_a_previous_tagging_and_cleans_the_old_indexes() {
        let (env, cid, admin, owner) = tagged_setup();
        let cat_a = category(&env, &cid, &admin, "A");
        tag(&env, &cid, &owner, 1, Some(cat_a), &["rust", "defi"]).unwrap();
        assert_eq!(by_tag(&env, &cid, "rust").len(), 1);

        // Re-tag with a different set and no category.
        tag(&env, &cid, &owner, 1, None, &["soroban"]).unwrap();

        assert_eq!(by_tag(&env, &cid, "rust").len(), 0);
        assert_eq!(by_tag(&env, &cid, "defi").len(), 0);
        assert_eq!(by_tag(&env, &cid, "soroban").len(), 1);
        env.as_contract(&cid, || {
            assert_eq!(find_by_category(&env, cat_a, 0, 50).len(), 0)
        });

        let stored = record(&env, &cid, 1).unwrap();
        assert_eq!(stored.category_id, None);
        assert_eq!(stored.freeform_tags.len(), 1);
        assert_eq!(stored.tagged_by, owner);
    }

    #[test]
    fn duplicate_tags_count_toward_the_limit_but_are_indexed_once() {
        let (env, cid, _, owner) = tagged_setup();
        tag(&env, &cid, &owner, 1, None, &["rust", "rust", "rust"]).unwrap();
        assert_eq!(record(&env, &cid, 1).unwrap().freeform_tags.len(), 3);
        assert_eq!(by_tag(&env, &cid, "rust").len(), 1);
    }

    #[test]
    fn tags_are_case_sensitive() {
        let (env, cid, _, owner) = tagged_setup();
        tag(&env, &cid, &owner, 1, None, &["Rust"]).unwrap();
        assert_eq!(by_tag(&env, &cid, "Rust").len(), 1);
        assert_eq!(by_tag(&env, &cid, "rust").len(), 0);
    }

    #[test]
    fn update_tags_needs_an_existing_record() {
        let (env, cid, _, owner) = tagged_setup();
        let result = env.as_contract(&cid, || {
            update_tags(&env, &owner, 1, tag_list(&env, &["rust"]))
        });
        assert_eq!(result, Err(ContractError::InvalidState));
    }

    #[test]
    fn update_tags_replaces_the_tags_and_keeps_the_category() {
        let (env, cid, admin, owner) = tagged_setup();
        let cat = category(&env, &cid, &admin, "A");
        tag(&env, &cid, &owner, 1, Some(cat), &["rust", "defi"]).unwrap();

        env.as_contract(&cid, || {
            update_tags(&env, &owner, 1, tag_list(&env, &["soroban"]))
        })
        .unwrap();

        assert_eq!(by_tag(&env, &cid, "rust").len(), 0);
        assert_eq!(by_tag(&env, &cid, "defi").len(), 0);
        assert_eq!(by_tag(&env, &cid, "soroban").len(), 1);
        let stored = record(&env, &cid, 1).unwrap();
        assert_eq!(stored.category_id, Some(cat));
        assert_eq!(stored.freeform_tags.len(), 1);
        // The category index is untouched.
        env.as_contract(&cid, || {
            assert_eq!(find_by_category(&env, cat, 0, 50).len(), 1)
        });
    }

    #[test]
    fn update_tags_with_an_empty_list_clears_the_tags_but_keeps_the_record() {
        let (env, cid, _, owner) = tagged_setup();
        tag(&env, &cid, &owner, 1, None, &["rust"]).unwrap();
        env.as_contract(&cid, || update_tags(&env, &owner, 1, Vec::new(&env)))
            .unwrap();
        assert_eq!(record(&env, &cid, 1).unwrap().freeform_tags.len(), 0);
        assert_eq!(by_tag(&env, &cid, "rust").len(), 0);
    }

    #[test]
    fn update_tags_rejects_non_owners_and_over_limit_lists() {
        let (env, cid, _, owner) = tagged_setup();
        tag(&env, &cid, &owner, 1, None, &["rust"]).unwrap();
        let stranger = Address::generate(&env);

        let result = env.as_contract(&cid, || {
            update_tags(&env, &stranger, 1, tag_list(&env, &["x"]))
        });
        assert_eq!(result, Err(ContractError::Unauthorized));

        let too_many = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"];
        let result = env.as_contract(&cid, || {
            update_tags(&env, &owner, 1, tag_list(&env, &too_many))
        });
        assert_eq!(result, Err(ContractError::TooManyTags));

        let too_long = "y".repeat(MAX_TAG_LENGTH as usize + 1);
        let result = env.as_contract(&cid, || {
            update_tags(&env, &owner, 1, tag_list(&env, &[too_long.as_str()]))
        });
        assert_eq!(result, Err(ContractError::TagTooLong));

        // The original tags survive every rejected update.
        assert_eq!(by_tag(&env, &cid, "rust").len(), 1);
    }

    #[test]
    fn get_tags_is_none_for_a_grant_that_was_never_tagged() {
        let (env, cid, _, _) = tagged_setup();
        assert!(record(&env, &cid, 1).is_none());
    }

    #[test]
    fn find_by_tag_returns_grants_in_tagging_order() {
        let (env, cid, _, owner) = tagged_setup();
        env.as_contract(&cid, || {
            setup_grant(&env, 2, &owner);
            setup_grant(&env, 3, &owner);
        });
        for id in [3u64, 1, 2] {
            tag(&env, &cid, &owner, id, None, &["rust"]).unwrap();
        }
        let found = by_tag(&env, &cid, "rust");
        assert_eq!(
            (
                found.get(0).unwrap(),
                found.get(1).unwrap(),
                found.get(2).unwrap()
            ),
            (3, 1, 2)
        );
    }

    #[test]
    fn find_by_tag_caps_the_page_at_fifty_and_paginates_with_an_offset() {
        let (env, cid, _, owner) = tagged_setup();
        for id in 2..=55u64 {
            env.as_contract(&cid, || setup_grant(&env, id, &owner));
        }
        for id in 1..=55u64 {
            tag(&env, &cid, &owner, id, None, &["popular"]).unwrap();
        }
        env.as_contract(&cid, || {
            let tag_text = String::from_str(&env, "popular");
            // Asking for 1000 still returns only 50.
            assert_eq!(find_by_tag(&env, &tag_text, 0, 1_000).len(), 50);
            // The remainder is reachable through the offset.
            let rest = find_by_tag(&env, &tag_text, 50, 1_000);
            assert_eq!(rest.len(), 5);
            assert_eq!(rest.get(0).unwrap(), 51);
            // Past the end, and a limit of zero, are empty.
            assert_eq!(find_by_tag(&env, &tag_text, 55, 10).len(), 0);
            assert_eq!(find_by_tag(&env, &tag_text, 0, 0).len(), 0);
            // A tag nobody uses is empty, not an error.
            assert_eq!(
                find_by_tag(&env, &String::from_str(&env, "nobody"), 0, 10).len(),
                0
            );
        });
    }

    #[test]
    fn find_by_category_caps_the_page_at_fifty() {
        let (env, cid, admin, owner) = tagged_setup();
        let cat = category(&env, &cid, &admin, "Big");
        for id in 2..=51u64 {
            env.as_contract(&cid, || setup_grant(&env, id, &owner));
        }
        for id in 1..=51u64 {
            tag(&env, &cid, &owner, id, Some(cat), &[]).unwrap();
        }
        env.as_contract(&cid, || {
            assert_eq!(find_by_category(&env, cat, 0, 1_000).len(), 50);
            assert_eq!(find_by_category(&env, cat, 50, 1_000).len(), 1);
        });
    }

    #[test]
    fn remove_tag_drops_it_from_the_record_and_index_but_keeps_the_category() {
        let (env, cid, admin, owner) = tagged_setup();
        let cat = category(&env, &cid, &admin, "A");
        tag(&env, &cid, &owner, 1, Some(cat), &["rust", "defi"]).unwrap();

        env.as_contract(&cid, || {
            remove_tag(&env, &owner, 1, &String::from_str(&env, "rust"))
        })
        .unwrap();

        assert_eq!(by_tag(&env, &cid, "rust").len(), 0);
        assert_eq!(by_tag(&env, &cid, "defi").len(), 1);
        let stored = record(&env, &cid, 1).unwrap();
        assert_eq!(stored.freeform_tags.len(), 1);
        assert_eq!(
            stored.freeform_tags.get(0).unwrap(),
            String::from_str(&env, "defi")
        );
        assert_eq!(stored.category_id, Some(cat));
        env.as_contract(&cid, || {
            assert_eq!(find_by_category(&env, cat, 0, 50).len(), 1)
        });
    }

    #[test]
    fn remove_tag_removes_every_duplicate_occurrence() {
        let (env, cid, _, owner) = tagged_setup();
        tag(&env, &cid, &owner, 1, None, &["rust", "defi", "rust"]).unwrap();
        env.as_contract(&cid, || {
            remove_tag(&env, &owner, 1, &String::from_str(&env, "rust"))
        })
        .unwrap();
        assert_eq!(record(&env, &cid, 1).unwrap().freeform_tags.len(), 1);
    }

    #[test]
    fn remove_tag_the_grant_does_not_carry_succeeds_and_changes_nothing() {
        let (env, cid, _, owner) = tagged_setup();
        tag(&env, &cid, &owner, 1, None, &["rust"]).unwrap();
        let before = record(&env, &cid, 1).unwrap();

        let result = env.as_contract(&cid, || {
            remove_tag(&env, &owner, 1, &String::from_str(&env, "absent"))
        });

        assert_eq!(result, Ok(()));
        assert_eq!(record(&env, &cid, 1).unwrap(), before);
        assert_eq!(by_tag(&env, &cid, "rust").len(), 1);
    }

    #[test]
    fn remove_tag_requires_a_record_and_the_owner() {
        let (env, cid, _, owner) = tagged_setup();
        let rust = String::from_str(&env, "rust");

        // Never tagged.
        let result = env.as_contract(&cid, || remove_tag(&env, &owner, 1, &rust));
        assert_eq!(result, Err(ContractError::InvalidState));

        tag(&env, &cid, &owner, 1, None, &["rust"]).unwrap();
        let stranger = Address::generate(&env);
        let result = env.as_contract(&cid, || remove_tag(&env, &stranger, 1, &rust));
        assert_eq!(result, Err(ContractError::Unauthorized));
        assert_eq!(by_tag(&env, &cid, "rust").len(), 1);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")]
    fn tag_grant_panics_with_grant_not_found_for_a_missing_grant() {
        let (env, cid, _, owner) = tagged_setup();
        let _ = tag(&env, &cid, &owner, 999, None, &["rust"]);
    }
}
