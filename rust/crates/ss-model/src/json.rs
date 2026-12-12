//! Helpers to read 3.x JSON values with the same tolerance as the Python code,
//! and to write JSON with the same layout (4-space indent, UTF-8 text).

use serde::Serialize;
use serde_json::{Map, Value};

use crate::ModelError;

/// Python truthiness of an optional JSON value, as in `bool(data.get(key))`.
pub(crate) fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(fields)) => !fields.is_empty(),
    }
}

/// A JSON integer, the way 3.x checks `isinstance(value, int)` (floats and
/// strings are not integers).
pub(crate) fn strict_int(value: Option<&Value>) -> Option<i64> {
    value.and_then(Value::as_i64)
}

/// The result of Python's `int(value)`: integers, floats (truncated), booleans
/// and numeric strings are accepted.
pub(crate) fn python_int(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64().or_else(|| {
            let float = number.as_f64()?;
            // `as` saturates for huge values, which is fine for the small numbers in settings.
            #[allow(clippy::cast_possible_truncation)]
            float.is_finite().then(|| float.trunc() as i64)
        }),
        Value::Bool(flag) => Some(i64::from(*flag)),
        Value::String(text) => text.trim().parse().ok(),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

/// A non-empty JSON string.
pub(crate) fn non_empty_str(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// Copies every field whose key is not in `known` into a new map, in file order.
/// This is how unknown fields survive a read/write round trip.
pub(crate) fn unknown_fields(object: &Map<String, Value>, known: &[&str]) -> Map<String, Value> {
    object
        .iter()
        .filter(|(key, _)| !known.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// Serializes `value` like Python's `json.dump(..., indent=4, ensure_ascii=False)`,
/// plus a final newline.
pub(crate) fn to_pretty_json(value: &Value) -> Result<String, ModelError> {
    let mut bytes = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut bytes, formatter);
    value
        .serialize(&mut serializer)
        .map_err(ModelError::Serialize)?;
    let mut text = String::from_utf8(bytes).map_err(|_| ModelError::NotUtf8)?;
    text.push('\n');
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn truthy_matches_python_bool() {
        let cases = [
            (json!(null), false),
            (json!(false), false),
            (json!(true), true),
            (json!(0), false),
            (json!(0.0), false),
            (json!(2), true),
            (json!(""), false),
            (json!("no"), true),
            (json!([]), false),
            (json!([0]), true),
            (json!({}), false),
            (json!({"a": 1}), true),
        ];
        for (value, expected) in cases {
            assert_eq!(truthy(Some(&value)), expected, "value {value}");
        }
        assert!(!truthy(None));
    }

    #[test]
    fn python_int_matches_python_int() {
        assert_eq!(python_int(Some(&json!(60))), Some(60));
        assert_eq!(python_int(Some(&json!(1.9))), Some(1));
        assert_eq!(python_int(Some(&json!(-1.9))), Some(-1));
        assert_eq!(python_int(Some(&json!(" 30 "))), Some(30));
        assert_eq!(python_int(Some(&json!(true))), Some(1));
        assert_eq!(python_int(Some(&json!("abc"))), None);
        assert_eq!(python_int(Some(&json!(null))), None);
        assert_eq!(python_int(None), None);
    }

    #[test]
    fn strict_int_rejects_floats_and_strings() {
        assert_eq!(strict_int(Some(&json!(5))), Some(5));
        assert_eq!(strict_int(Some(&json!(5.0))), None);
        assert_eq!(strict_int(Some(&json!("5"))), None);
    }

    #[test]
    fn pretty_json_uses_four_spaces_and_raw_unicode() {
        let text = to_pretty_json(&json!({"name": "ゲーム", "list": [1]})).unwrap();
        assert_eq!(
            text,
            "{\n    \"name\": \"ゲーム\",\n    \"list\": [\n        1\n    ]\n}\n"
        );
    }
}
