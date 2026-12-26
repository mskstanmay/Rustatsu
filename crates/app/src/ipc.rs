//! Safe 64-bit ids across the JavaScript boundary.
//!
//! Kotatsu ids are full 64-bit hashes, but JavaScript numbers lose precision above
//! 2^53, so an id sent as a JSON number comes back as a different title. Every id is
//! therefore a decimal string in the UI; these wrappers convert in both directions.

use serde::de::{DeserializeOwned, Error as _};
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

const ID_KEYS: &[&str] = &["id", "mangaId", "chapterId", "pageId"];

/// A model value whose ids are strings on the JavaScript side.
#[derive(Debug, Clone)]
pub struct Js<T>(pub T);

impl<T: Serialize> Serialize for Js<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Through text, not `to_value`: that keeps the short form of `f32` chapter
        // numbers (`1.1`, not `1.100000023841858`).
        let text = serde_json::to_string(&self.0).map_err(S::Error::custom)?;
        let mut value: Value = serde_json::from_str(&text).map_err(S::Error::custom)?;
        map_ids(&mut value, &|v| {
            v.as_i64().map(|id| Value::String(id.to_string()))
        });
        value.serialize(serializer)
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Js<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut value = Value::deserialize(deserializer)?;
        map_ids(&mut value, &|v| {
            v.as_str().and_then(|s| s.parse::<i64>().ok()).map(Value::from)
        });
        serde_json::from_value(value).map(Self).map_err(D::Error::custom)
    }
}

fn map_ids(value: &mut Value, convert: &impl Fn(&Value) -> Option<Value>) {
    match value {
        Value::Object(map) => {
            for (key, v) in map.iter_mut() {
                if ID_KEYS.contains(&key.as_str())
                    && let Some(converted) = convert(v)
                {
                    *v = converted;
                } else {
                    map_ids(v, convert);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| map_ids(v, convert)),
        _ => {}
    }
}

/// A single id argument, sent as a decimal string.
#[derive(Debug, Clone, Copy)]
pub struct Id(pub i64);

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map(Self).map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustatsu_model::MangaChapter;

    #[test]
    fn ids_survive_the_round_trip_exactly() {
        let chapter = MangaChapter {
            id: -5_973_886_879_234_246_296,
            title: None,
            number: 1.1,
            volume: 0,
            url: "/c/1".into(),
            scanlator: None,
            upload_date: 1_700_000_000_000,
            branch: None,
            source: "TEST".into(),
        };
        let json = serde_json::to_string(&Js(vec![chapter.clone()])).unwrap();
        assert!(json.contains(r#""id":"-5973886879234246296""#), "{json}");
        assert!(json.contains(r#""number":1.1,"#), "{json}");
        let back: Js<Vec<MangaChapter>> = serde_json::from_str(&json).unwrap();
        assert_eq!(back.0, [chapter]);
        let id: Id = serde_json::from_str(r#""-5973886879234246296""#).unwrap();
        assert_eq!(id.0, -5_973_886_879_234_246_296);
    }
}
