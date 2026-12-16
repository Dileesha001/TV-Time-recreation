//! Custom list management helpers and standalone JSON list sharing (`cue-list` v1).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::export::ExportError;
use crate::model::{CustomList, Title, TitleId};

pub const CUE_LIST_FORMAT: &str = "cue-list";
pub const CUE_LIST_VERSION: u32 = 1;

/// Portable single-list JSON envelope for sharing custom lists between Cue users.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomListShare {
    pub format: String,
    pub version: u32,
    pub exported_at: DateTime<Utc>,
    pub list: CustomList,
    #[serde(default)]
    pub titles: Vec<Title>,
}

/// Creates a slug-safe unique custom list ID and initializes a [`CustomList`].
pub fn create_custom_list(
    name: &str,
    description: Option<&str>,
    existing_ids: &[String],
    now: DateTime<Utc>,
) -> Option<CustomList> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return None;
    }
    let clean_desc = description
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let base_slug: String = clean_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let prefix = if base_slug.is_empty() {
        "list".to_string()
    } else {
        base_slug
    };
    let ts_suffix = now.timestamp().max(0);
    let mut id = format!("{prefix}-{ts_suffix}");
    let mut counter = 1_u32;
    while existing_ids.contains(&id) {
        counter += 1;
        id = format!("{prefix}-{ts_suffix}-{counter}");
    }

    Some(CustomList {
        id,
        name: clean_name.to_string(),
        description: clean_desc,
        items: Vec::new(),
        created_at: now,
        updated_at: now,
    })
}

/// Renames `list` cleanly, returning `true` when changed.
pub fn rename_custom_list(list: &mut CustomList, new_name: &str, now: DateTime<Utc>) -> bool {
    let trimmed = new_name.trim();
    if trimmed.is_empty() || list.name == trimmed {
        return false;
    }
    list.name = trimmed.to_string();
    list.updated_at = now;
    true
}

/// Appends `title_id` to `list` if not already included.
pub fn add_title_to_list(list: &mut CustomList, title_id: TitleId, now: DateTime<Utc>) -> bool {
    if list.items.contains(&title_id) {
        return false;
    }
    list.items.push(title_id);
    list.updated_at = now;
    true
}

/// Removes `title_id` from `list`, returning `true` if removed.
pub fn remove_title_from_list(
    list: &mut CustomList,
    title_id: TitleId,
    now: DateTime<Utc>,
) -> bool {
    let before = list.items.len();
    list.items.retain(|&id| id != title_id);
    if list.items.len() != before {
        list.updated_at = now;
        true
    } else {
        false
    }
}

/// Reorders an item within `list.items` safely.
pub fn move_list_item(
    list: &mut CustomList,
    from_idx: usize,
    to_idx: usize,
    now: DateTime<Utc>,
) -> bool {
    if from_idx >= list.items.len() || to_idx >= list.items.len() || from_idx == to_idx {
        return false;
    }
    let item = list.items.remove(from_idx);
    list.items.insert(to_idx, item);
    list.updated_at = now;
    true
}

/// Builds a downloadable `cue-list` v1 JSON payload including metadata for listed titles.
pub fn export_custom_list_json(
    list: &CustomList,
    titles: &BTreeMap<TitleId, Title>,
    exported_at: DateTime<Utc>,
) -> Result<String, ExportError> {
    let referenced_titles = list
        .items
        .iter()
        .filter_map(|id| titles.get(id).cloned())
        .collect();
    let payload = CustomListShare {
        format: CUE_LIST_FORMAT.to_string(),
        version: CUE_LIST_VERSION,
        exported_at,
        list: list.clone(),
        titles: referenced_titles,
    };
    serde_json::to_string_pretty(&payload).map_err(|err| ExportError::InvalidJson(err.to_string()))
}

/// Parses and validates a shared `cue-list` v1 JSON payload.
pub fn parse_custom_list_json(input: &str) -> Result<CustomListShare, ExportError> {
    let parsed: CustomListShare =
        serde_json::from_str(input).map_err(|err| ExportError::InvalidJson(err.to_string()))?;
    if parsed.format != CUE_LIST_FORMAT {
        return Err(ExportError::InvalidFormat(parsed.format));
    }
    if parsed.version != CUE_LIST_VERSION {
        return Err(ExportError::UnsupportedVersion(parsed.version));
    }
    if parsed.list.name.trim().is_empty() {
        return Err(ExportError::InvalidJson("list name is empty".to_string()));
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use crate::model::{TitleDetails, TitleKind, TitleStatus};

    use super::*;

    fn ts(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).expect("valid ts")
    }

    #[test]
    fn custom_list_crud_reorder_and_share_round_trip() {
        let now = ts(1_765_800_000);
        let mut list = create_custom_list("Weekend Queue", Some("Short shows"), &[], now)
            .expect("create list");
        assert!(!list.id.is_empty());

        let tv = TitleId::tv(95396);
        let movie = TitleId::movie(550);
        assert!(add_title_to_list(&mut list, tv, now));
        assert!(!add_title_to_list(&mut list, tv, now));
        assert!(add_title_to_list(&mut list, movie, now));
        assert!(move_list_item(&mut list, 1, 0, now));
        assert_eq!(list.items, vec![movie, tv]);

        assert!(rename_custom_list(&mut list, "Top Picks", now));
        assert_eq!(list.name, "Top Picks");

        let mut titles = BTreeMap::new();
        titles.insert(
            tv,
            Title {
                tmdb_id: 95396,
                kind: TitleKind::Tv,
                name: "Severance".to_string(),
                poster_path: None,
                status: TitleStatus::ReturningSeries,
                first_air_date: NaiveDate::from_ymd_opt(2022, 2, 18),
                tint: None,
                details: TitleDetails::default(),
            },
        );

        let json = export_custom_list_json(&list, &titles, now).expect("export list json");
        let parsed = parse_custom_list_json(&json).expect("parse shared list json");
        assert_eq!(parsed.list, list);
        assert_eq!(parsed.titles.len(), 1);

        assert!(remove_title_from_list(&mut list, movie, now));
        assert_eq!(list.items, vec![tv]);
    }
}
