//! Lenient JSON accessors. Port of kotatsu-parsers' `JsonExt.kt`.
//!
//! The Kotlin helpers coerce between strings and numbers (`"12"` reads as `12`) and
//! treat `null`/missing alike; these do the same so ported parsers behave the same.

use serde_json::{Map, Value};

/// Parses JSON the way `org.json` does where sites depend on it: a trailing comma before
/// `]` or `}` is allowed, and so are the minified booleans `!0` and `!1` (`org.json` reads
/// them as bare strings; here they become booleans). Valid JSON takes the strict path.
pub fn parse_lenient(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str(text).or_else(|e| {
        let mut out = String::with_capacity(text.len());
        let (mut in_string, mut escaped) = (false, false);
        let mut chars = text.char_indices();
        while let Some((i, c)) = chars.next() {
            if in_string {
                in_string = escaped || c != '"';
                escaped = c == '\\' && !escaped;
            } else if c == '"' {
                in_string = true;
            } else if c == ',' && text[i + 1..].trim_start().starts_with([']', '}']) {
                continue;
            } else if c == '!' && text[i + 1..].starts_with(['0', '1']) {
                let is_true = chars.next().is_some_and(|(_, digit)| digit == '0');
                out.push_str(if is_true { "true" } else { "false" });
                continue;
            }
            out.push(c);
        }
        serde_json::from_str(&out).map_err(|_| e)
    })
}

pub trait JsonExt {
    fn field(&self, key: &str) -> Option<&Value>;

    /// Port of `getStringOrNull`: non-null value as a string, `None` if empty.
    fn str_or_null(&self, key: &str) -> Option<String> {
        let s = match self.field(key)? {
            Value::Null => return None,
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        (!s.is_empty()).then_some(s)
    }

    fn float_or(&self, key: &str, default: f32) -> f32 {
        match self.field(key) {
            Some(Value::Number(n)) => n.as_f64().map_or(default, |f| f as f32),
            Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
            _ => default,
        }
    }

    fn int_or(&self, key: &str, default: i32) -> i32 {
        match self.field(key) {
            Some(Value::Number(n)) => n
                .as_i64()
                .or_else(|| n.as_f64().map(|f| f as i64))
                .map_or(default, |i| i as i32),
            Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
            _ => default,
        }
    }

    fn long_or(&self, key: &str, default: i64) -> i64 {
        match self.field(key) {
            Some(Value::Number(n)) => n
                .as_i64()
                .or_else(|| n.as_f64().map(|f| f as i64))
                .unwrap_or(default),
            Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
            _ => default,
        }
    }

    fn bool_or(&self, key: &str, default: bool) -> bool {
        match self.field(key) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_i64().map_or(default, |i| i != 0),
            Some(Value::String(s)) => match s.to_ascii_lowercase().as_str() {
                "true" => true,
                "false" => false,
                _ => default,
            },
            _ => default,
        }
    }

    fn obj(&self, key: &str) -> Option<&Map<String, Value>> {
        self.field(key)?.as_object()
    }

    fn arr(&self, key: &str) -> Option<&Vec<Value>> {
        self.field(key)?.as_array()
    }

    /// Kotlin `isNull(key)`: missing or JSON null.
    fn is_null_at(&self, key: &str) -> bool {
        matches!(self.field(key), None | Some(Value::Null))
    }
}

impl JsonExt for Value {
    fn field(&self, key: &str) -> Option<&Value> {
        self.get(key)
    }
}

impl JsonExt for Map<String, Value> {
    fn field(&self, key: &str) -> Option<&Value> {
        self.get(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lenient_accessors() {
        let v = json!({"s": "12.5", "n": 3, "e": "", "z": null, "b": "TRUE"});
        assert_eq!(v.float_or("s", 0.0), 12.5);
        assert_eq!(v.int_or("n", 0), 3);
        assert_eq!(v.int_or("s", -1), -1);
        assert_eq!(v.str_or_null("n").as_deref(), Some("3"));
        assert_eq!(v.str_or_null("e"), None);
        assert_eq!(v.str_or_null("z"), None);
        assert!(v.bool_or("b", false));
        assert!(v.is_null_at("z") && v.is_null_at("missing") && !v.is_null_at("e"));
    }

    #[test]
    fn lenient_parse_allows_trailing_commas_and_minified_booleans() {
        let v = parse_lenient(r#"{"a": ["x,]", "q\",}", ], }"#).unwrap();
        assert_eq!(v, serde_json::json!({"a": ["x,]", "q\",}"]}));
        let v = parse_lenient(r#"{"lazyload":!1,"b":!0,"c":"!1"}"#).unwrap();
        assert_eq!(v, serde_json::json!({"lazyload": false, "b": true, "c": "!1"}));
        assert!(parse_lenient("[1 2]").is_err());
    }
}
