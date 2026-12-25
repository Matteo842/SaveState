//! Does a Steam game keep its saves in Steam Cloud? (3.x
//! `common/steam_cloud_utils.py`.) The Steam store says it: the
//! `appdetails` answer lists the game's categories, and category 23 is
//! "Steam Cloud". The answers are kept in `steam_cloud_cache.json` in the
//! configuration folder, in the 3.x format, so 3.x and 4.0 share it.
//!
//! This module only reads answers and the cache; asking the store (the
//! network) is `ss-service`'s job.
//!
//! Difference from 3.x (test `differs_from_3x_a_failed_answer_is_asked_again`):
//! 3.x stored a failed question (no network, rate limit, delisted game) as
//! `"has_cloud_saves": null` and never asked again; 4.0 keeps the entry but
//! treats it as not known, so the next look asks the store again.

use serde_json::{Map, Value, json};

/// The address 3.x asks (`STORE_API_URL`).
pub const STORE_API_URL: &str = "https://store.steampowered.com/api/appdetails";
/// The Steam store category "Steam Cloud".
pub const STEAM_CLOUD_CATEGORY_ID: i64 = 23;
/// The cache file in the configuration folder (3.x `CACHE_FILENAME`).
pub const CACHE_FILE_NAME: &str = "steam_cloud_cache.json";
/// `source` written in a cache entry, as 3.x.
const SOURCE_STORE_API: &str = "store_api";

/// What the store answer says about one game: `Some(true)` Steam Cloud,
/// `Some(false)` no Steam Cloud, `None` the answer does not tell (failed
/// request, game not in the store, unexpected shape).
///
/// With `filters=categories` Steam answers `{"<id>": {"success": true,
/// "data": {"categories": [...]}}}`; for some games `data` is the list
/// itself, and a game without categories gets an empty list (no cloud).
pub fn cloud_from_answer(app_id: &str, answer: &Value) -> Option<bool> {
    let app = answer.get(app_id)?;
    if app.get("success").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let categories = match app.get("data")? {
        Value::Array(list) => list,
        Value::Object(data) => match data.get("categories") {
            None => return Some(false),
            Some(Value::Array(list)) => list,
            Some(_) => return None,
        },
        _ => return None,
    };
    Some(categories.iter().any(|category| {
        category.get("id").and_then(Value::as_i64) == Some(STEAM_CLOUD_CATEGORY_ID)
    }))
}

/// `steam_cloud_cache.json`: app id → `{"has_cloud_saves", "source",
/// "checked_at"}`. Unknown entries and keys are kept as they are.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CloudCache {
    entries: Map<String, Value>,
}

impl CloudCache {
    /// Reads the file text. A broken file is an empty cache (3.x does the
    /// same); it is replaced at the next write.
    pub fn parse(text: &str) -> Self {
        match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
            Ok(Value::Object(entries)) => Self { entries },
            _ => Self::default(),
        }
    }

    /// The known answer for a game: `None` when the store must be asked
    /// (no entry, or an entry from a failed question).
    pub fn get(&self, app_id: &str) -> Option<bool> {
        self.entries
            .get(app_id)
            .and_then(|entry| entry.get("has_cloud_saves"))
            .and_then(Value::as_bool)
    }

    /// Stores what the store said; `checked_at` is an ISO 8601 time.
    pub fn set(&mut self, app_id: &str, has_cloud: Option<bool>, checked_at: &str) {
        self.entries.insert(
            app_id.to_owned(),
            json!({
                "has_cloud_saves": has_cloud,
                "source": SOURCE_STORE_API,
                "checked_at": checked_at,
            }),
        );
    }

    /// The file text, indented by 2 as 3.x writes it.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&Value::Object(self.entries.clone())).unwrap_or_default()
    }
}

/// The question for one game (3.x `params={"appids": ..., "filters":
/// "categories"}`). `base` is [`STORE_API_URL`] or a local fake in tests.
/// App ids are numbers; anything else gives `None`.
pub fn store_url(base: &str, app_id: &str) -> Option<String> {
    if app_id.is_empty() || !app_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(format!("{base}?appids={app_id}&filters=categories"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_in_data_or_as_data() {
        let cloud =
            json!({"70": {"success": true, "data": {"categories": [{"id": 2}, {"id": 23}]}}});
        assert_eq!(cloud_from_answer("70", &cloud), Some(true));
        let list = json!({"70": {"success": true, "data": [{"id": 2}]}});
        assert_eq!(cloud_from_answer("70", &list), Some(false));
        let empty = json!({"70": {"success": true, "data": []}});
        assert_eq!(cloud_from_answer("70", &empty), Some(false));
        let no_categories = json!({"70": {"success": true, "data": {}}});
        assert_eq!(cloud_from_answer("70", &no_categories), Some(false));
    }

    #[test]
    fn a_failed_or_strange_answer_tells_nothing() {
        assert_eq!(
            cloud_from_answer("70", &json!({"70": {"success": false}})),
            None
        );
        assert_eq!(
            cloud_from_answer("70", &json!({"80": {"success": true, "data": []}})),
            None
        );
        assert_eq!(cloud_from_answer("70", &json!([])), None);
        let odd = json!({"70": {"success": true, "data": {"categories": "23"}}});
        assert_eq!(cloud_from_answer("70", &odd), None);
    }

    #[test]
    fn differs_from_3x_a_failed_answer_is_asked_again() {
        // 3.x wrote `null` after a failed question and returned it from the
        // cache forever (until a forced refresh).
        let cache = CloudCache::parse(
            r#"{"70": {"has_cloud_saves": null, "source": "store_api", "checked_at": "x"},
                "80": {"has_cloud_saves": true, "source": "store_api", "checked_at": "x"},
                "90": {"has_cloud_saves": false}}"#,
        );
        assert_eq!(cache.get("70"), None);
        assert_eq!(cache.get("80"), Some(true));
        assert_eq!(cache.get("90"), Some(false));
        assert_eq!(cache.get("100"), None);
    }

    #[test]
    fn the_cache_keeps_the_3x_shape() {
        let mut cache = CloudCache::parse("not json");
        cache.set("70", Some(true), "2026-12-21T10:00:00+00:00");
        let written: Value = serde_json::from_str(&cache.to_json()).unwrap();
        assert_eq!(
            written,
            json!({"70": {"has_cloud_saves": true, "source": "store_api", "checked_at": "2026-12-21T10:00:00+00:00"}})
        );
    }

    #[test]
    fn only_number_ids_make_a_question() {
        assert_eq!(
            store_url(STORE_API_URL, "70").as_deref(),
            Some("https://store.steampowered.com/api/appdetails?appids=70&filters=categories")
        );
        assert_eq!(store_url(STORE_API_URL, "70&x=1"), None);
        assert_eq!(store_url(STORE_API_URL, ""), None);
    }
}
