//! Port of `MangaLoaderContext.evaluateJs`.
//!
//! Upstream runs scripts from websites in a WebView. The scripts only compute values, so
//! here they run in an interpreter without a page, network or file access, and with limits
//! that stop endless loops. `document` and `window` do not exist.

use boa_engine::{Context, Source, vm::RuntimeLimits};

use crate::{Error, Result};

const MAX_LOOP_ITERATIONS: u64 = 5_000_000;

/// Runs a script and returns its value as JSON text, `None` for `null` and `undefined`
/// (what Android's `evaluateJavascript` reports).
pub async fn evaluate(script: &str) -> Result<Option<String>> {
    let script = script.to_owned();
    tokio::task::spawn_blocking(move || evaluate_blocking(&script))
        .await
        .map_err(|e| Error::Script(e.to_string()))?
}

fn evaluate_blocking(script: &str) -> Result<Option<String>> {
    let mut context = Context::default();
    let mut limits = RuntimeLimits::default();
    limits.set_loop_iteration_limit(MAX_LOOP_ITERATIONS);
    context.set_runtime_limits(limits);
    let failed = |e: boa_engine::JsError| Error::Script(e.to_string());
    let value = context
        .eval(Source::from_bytes(script.as_bytes()))
        .map_err(failed)?;
    if value.is_null_or_undefined() {
        return Ok(None);
    }
    Ok(value
        .to_json(&mut context)
        .map_err(failed)?
        .map(|v| v.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_what_sources_need() {
        let run = |s: &str| evaluate_blocking(s).unwrap();
        // BatoTo's obfuscated password expression is of this kind.
        assert_eq!(run("[+!+[]]+[!+[]+!+[]]+'x'").as_deref(), Some(r#""12x""#));
        assert_eq!(
            run(r#"(function(p){"use strict";return [...Array(p).keys()].map(i=>({y:i*4,h:p}))})(2)"#)
                .as_deref(),
            Some(r#"[{"y":0,"h":2},{"y":4,"h":2}]"#)
        );
        assert_eq!(run("void 0"), None);
    }

    #[test]
    fn scripts_cannot_reach_out_or_run_forever() {
        for script in [
            "while(true){}",
            "fetch('https://a.test')",
            "document.cookie",
            "require('fs')",
        ] {
            assert!(evaluate_blocking(script).is_err(), "{script}");
        }
    }
}
