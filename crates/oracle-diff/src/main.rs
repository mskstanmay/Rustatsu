//! `oracle-diff`: structural comparison of Kotlin-oracle and Rust parser output.
//!
//! ```text
//! oracle-diff kotlin.json rust.json [--ignore uploadDate] [--max 50]
//! ```
//!
//! Exits 0 when equivalent, 1 when they differ. Numbers are compared numerically
//! (the JVM prints `-1.0` where serde prints `-1.0` or `-1`). Arrays are compared in
//! order, except fields that are `Set<...>` in the Kotlin model ([`SET_FIELDS`]):
//! upstream builds most of those with androidx `ArraySet`, which iterates in hash
//! order, so their order carries no meaning.

use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;
use serde_json::Value;

/// Fields declared as `Set<...>` in kotatsu-parsers' model classes.
const SET_FIELDS: &[&str] = &[
    "altTitles",
    "tags",
    "authors",
    "availableTags",
    "availableStates",
    "availableContentRating",
    "availableContentTypes",
    "availableDemographics",
    "availableLocales",
];

#[derive(Parser)]
#[command(about = "Diff Kotlin oracle JSON against Rustatsu JSON")]
struct Args {
    /// Output of the Kotlin oracle (expected).
    expected: std::path::PathBuf,
    /// Output of `rustatsu --json` (actual).
    actual: std::path::PathBuf,
    /// Object keys to skip anywhere in the tree (repeatable).
    #[arg(long)]
    ignore: Vec<String>,
    /// Maximum number of differences to print.
    #[arg(long, default_value_t = 50)]
    max: usize,
}

fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let read = |p: &std::path::Path| -> Result<Value> {
        let text = std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parsing {}", p.display()))
    };
    let expected = read(&args.expected)?;
    let actual = read(&args.actual)?;

    let mut diffs = Vec::new();
    compare("$", &expected, &actual, &args.ignore, &mut diffs);
    if diffs.is_empty() {
        println!("OK: outputs match ({})", summarize(&expected));
        return Ok(ExitCode::SUCCESS);
    }
    println!("{} difference(s):", diffs.len());
    for d in diffs.iter().take(args.max) {
        println!("  {d}");
    }
    if diffs.len() > args.max {
        println!("  ... and {} more", diffs.len() - args.max);
    }
    Ok(ExitCode::FAILURE)
}

fn compare(path: &str, expected: &Value, actual: &Value, ignore: &[String], out: &mut Vec<String>) {
    match (expected, actual) {
        (Value::Object(e), Value::Object(a)) => {
            for (k, ev) in e {
                if ignore.contains(k) {
                    continue;
                }
                let child = format!("{path}.{k}");
                match a.get(k) {
                    Some(av) => compare(&child, ev, av, ignore, out),
                    None => out.push(format!("{child}: missing in rust (expected {})", short(ev))),
                }
            }
            for k in a.keys().filter(|k| !e.contains_key(*k) && !ignore.contains(k)) {
                out.push(format!("{path}.{k}: unexpected in rust ({})", short(&a[k])));
            }
        }
        (Value::Array(e), Value::Array(a)) if is_set_field(path) => {
            let sorted = |v: &[Value]| {
                let mut v = v.to_vec();
                v.sort_by_cached_key(Value::to_string);
                Value::Array(v)
            };
            let (e, a) = (sorted(e), sorted(a));
            // Compare the sorted copies as ordinary arrays (path tagged to avoid recursion).
            compare(&format!("{path}{{set}}"), &e, &a, ignore, out);
        }
        (Value::Array(e), Value::Array(a)) => {
            if e.len() != a.len() {
                out.push(format!(
                    "{path}: length {} (kotlin) vs {} (rust)",
                    e.len(),
                    a.len()
                ));
            }
            for (i, (ev, av)) in e.iter().zip(a).enumerate() {
                compare(&format!("{path}[{i}]"), ev, av, ignore, out);
            }
        }
        (Value::Number(e), Value::Number(a)) => {
            let (e, a) = (e.as_f64().unwrap_or(f64::NAN), a.as_f64().unwrap_or(f64::NAN));
            if (e - a).abs() > 1e-6 * e.abs().max(1.0) {
                out.push(format!("{path}: {e} (kotlin) vs {a} (rust)"));
            }
        }
        (e, a) if e == a => {}
        (e, a) => out.push(format!("{path}: {} (kotlin) vs {} (rust)", short(e), short(a))),
    }
}

fn is_set_field(path: &str) -> bool {
    path.rsplit('.')
        .next()
        .is_some_and(|key| SET_FIELDS.contains(&key))
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 120 {
        format!("{}…", s.chars().take(120).collect::<String>())
    } else {
        s
    }
}

fn summarize(v: &Value) -> String {
    match v {
        Value::Array(a) => format!("{} items", a.len()),
        Value::Object(o) => match o.get("chapters").and_then(Value::as_array) {
            Some(ch) => format!("1 object, {} chapters", ch.len()),
            None => format!("1 object, {} keys", o.len()),
        },
        _ => "scalar".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn diff(e: Value, a: Value, ignore: &[&str]) -> Vec<String> {
        let ignore: Vec<String> = ignore.iter().map(|s| (*s).to_owned()).collect();
        let mut out = Vec::new();
        compare("$", &e, &a, &ignore, &mut out);
        out
    }

    #[test]
    fn numbers_compare_numerically_and_order_matters() {
        assert!(
            diff(
                json!({"rating": -1.0, "n": 1}),
                json!({"rating": -1, "n": 1.0}),
                &[]
            )
            .is_empty()
        );
        assert_eq!(diff(json!([1, 2]), json!([2, 1]), &[]).len(), 2);
        assert_eq!(diff(json!({"a": 1}), json!({"a": 1, "b": 2}), &[]).len(), 1);
        assert!(diff(json!({"t": 1, "x": "a"}), json!({"t": 2, "x": "a"}), &["t"]).is_empty());
    }

    #[test]
    fn set_fields_ignore_order_but_not_content() {
        let e = json!({"tags": [{"key": "a"}, {"key": "b"}], "chapters": [1, 2]});
        assert!(
            diff(
                e.clone(),
                json!({"tags": [{"key": "b"}, {"key": "a"}], "chapters": [1, 2]}),
                &[]
            )
            .is_empty()
        );
        assert_eq!(
            diff(
                e.clone(),
                json!({"tags": [{"key": "a"}, {"key": "c"}], "chapters": [1, 2]}),
                &[]
            )
            .len(),
            1
        );
        assert_eq!(
            diff(
                e,
                json!({"tags": [{"key": "a"}, {"key": "b"}], "chapters": [2, 1]}),
                &[]
            )
            .len(),
            2
        );
    }
}
