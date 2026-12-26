//! A deliberately small reader for the shape of kotatsu-parsers subclasses. It is
//! not a Kotlin parser: anything outside the expected shape is rejected.

use std::sync::LazyLock;

use regex::Regex;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    Bool(bool),
    Int(i64),
    SortOrders(Vec<String>),
    /// BCP-47 tag (`""` for `Locale.ROOT`).
    Locale(String),
    Domains(Vec<String>),
    FilterCapabilities(Vec<(String, bool)>),
}

#[derive(Debug)]
pub struct SourceFile {
    pub name: String,
    pub title: String,
    pub locale: String,
    pub content_type: Option<String>,
    pub broken: bool,
    pub domain: String,
    pub page_size: Option<u32>,
    pub search_page_size: Option<u32>,
    pub overrides: Vec<(String, Value)>,
}

static ANNOTATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?s)@MangaSourceParser\(\s*"([^"]+)"\s*,\s*"((?:[^"\\]|\\.)*)"\s*(?:,\s*"([^"]*)"\s*)?(?:,\s*(?:type\s*=\s*)?ContentType\.(\w+)\s*)?\)"#,
    )
    .expect("regex")
});

pub fn parse_source_file(text: &str, base_class: &str) -> Result<SourceFile, String> {
    let text = strip_comments(text);
    let ann = ANNOTATION
        .captures(&text)
        .ok_or("no @MangaSourceParser annotation")?;
    let header_re = Regex::new(&format!(
        r"(?s)class\s+\w+\s*\(\s*context\s*:\s*MangaLoaderContext\s*\)\s*:\s*{base_class}\s*\("
    ))
    .expect("regex");
    let header = header_re
        .find(&text)
        .ok_or_else(|| format!("does not extend {base_class} directly"))?;
    let args_end = matching(&text, header.end() - 1, '(', ')').ok_or("unbalanced constructor call")?;
    let args = split_top_level(&text[header.end()..args_end]);
    let (domain, page_size, search_page_size) = constructor_args(&args)?;

    let after = text[args_end + 1..].trim_start();
    let overrides = if after.starts_with('{') {
        let open = text.len() - after.len();
        let close = matching(&text, open, '{', '}').ok_or("unbalanced class body")?;
        parse_body(&text[open + 1..close])?
    } else {
        Vec::new()
    };
    Ok(SourceFile {
        name: ann[1].to_owned(),
        title: unescape(&ann[2])?,
        locale: ann.get(3).map_or("", |m| m.as_str()).to_owned(),
        content_type: ann.get(4).map(|m| m.as_str().to_owned()),
        broken: text[..ann.get(0).expect("match").start()].contains("@Broken")
            || text[..header.start()].contains("@Broken"),
        domain,
        page_size,
        search_page_size,
        overrides,
    })
}

fn constructor_args(args: &[String]) -> Result<(String, Option<u32>, Option<u32>), String> {
    let positional: Vec<&str> = args.iter().map(|a| a.trim()).filter(|a| !a.is_empty()).collect();
    if positional.len() < 3
        || !matches!(positional[0], "context" | "context = context")
        || !positional[1]
            .strip_prefix("source = ")
            .unwrap_or(positional[1])
            .starts_with("MangaParserSource.")
    {
        return Err(format!("unexpected constructor arguments {positional:?}"));
    }
    let domain = match parse_value(positional[2].strip_prefix("domain = ").unwrap_or(positional[2]))? {
        Value::Str(s) => s,
        other => return Err(format!("domain is not a string literal: {other:?}")),
    };
    if positional.len() > 5 {
        return Err("extra constructor arguments".into());
    }
    let mut sizes = [None, None];
    let mut next_positional = 0;
    for arg in positional.iter().skip(3) {
        let (index, raw) = if let Some((name, value)) = arg.split_once('=') {
            let index = match name.trim() {
                "pageSize" => 0,
                "searchPageSize" => 1,
                other => return Err(format!("unknown constructor argument `{other}`")),
            };
            (index, value.trim())
        } else {
            let index = next_positional;
            next_positional += 1;
            (index, *arg)
        };
        if index >= sizes.len() || sizes[index].is_some() {
            return Err("duplicate or extra constructor argument".into());
        }
        sizes[index] = Some(match parse_value(raw)? {
            Value::Int(n) => u32::try_from(n).map_err(|e| e.to_string())?,
            other => return Err(format!("page size is not an integer: {other:?}")),
        });
    }
    Ok((domain, sizes[0], sizes[1]))
}

/// Statements in the class body: only `override val name(: T)? = literal` (possibly
/// spanning lines via `+`) or with a `get() = literal` getter.
fn parse_body(body: &str) -> Result<Vec<(String, Value)>, String> {
    static PROP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?s)^override\s+val\s+(\w+)\s*(?::\s*[\w.<>?]+\s*)?(?:=\s*(.*)|get\s*\(\s*\)\s*=\s*(.*))$",
        )
        .expect("regex")
    });
    let mut statements: Vec<String> = Vec::new();
    for line in body.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let continues = statements.last().is_some_and(|prev| {
            let p = prev.trim_end();
            p.ends_with('+')
                || p.ends_with('=')
                || unbalanced(p)
                || t.starts_with('+')
                || t.starts_with('.')
                || t.starts_with("get(")
        });
        if continues {
            let last = statements.last_mut().expect("checked");
            last.push(' ');
            last.push_str(t);
        } else {
            statements.push(t.to_owned());
        }
    }
    static FUN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"override\s+(?:suspend\s+)?fun\s+(\w+)").expect("regex"));
    let mut out = Vec::new();
    for stmt in statements {
        // Only this exact initializer is data; other init side effects must be ported.
        if stmt.split_whitespace().collect::<Vec<_>>().join(" ")
            == "init { paginator.firstPage = 1 searchPaginator.firstPage = 1 }"
        {
            out.push(("firstPage".into(), Value::Int(1)));
            continue;
        }
        if let Some(fun) = FUN.captures(&stmt) {
            return Err(format!("overrides function `{}`", &fun[1]));
        }
        let caps = PROP
            .captures(&stmt)
            .ok_or_else(|| format!("unsupported statement `{}`", shorten(&stmt)))?;
        let expr = caps.get(2).or_else(|| caps.get(3)).map_or("", |m| m.as_str());
        let value = parse_value(expr.trim()).map_err(|e| format!("`{}`: {e}", &caps[1]))?;
        out.push((caps[1].to_owned(), value));
    }
    Ok(out)
}

/// Literal expressions: `"a" + "b"`, `true`, `42`, `Locale.X`, `Locale("x"[, "Y"])`,
/// `ConfigKey.Domain("a", "b")`.
pub fn parse_value(expr: &str) -> Result<Value, String> {
    let expr = expr.trim();
    match expr {
        "true" => return Ok(Value::Bool(true)),
        "false" => return Ok(Value::Bool(false)),
        _ => {}
    }
    if let Ok(n) = expr.parse::<i64>() {
        return Ok(Value::Int(n));
    }
    if let Some(name) = expr.strip_prefix("Locale.") {
        let tag = match name {
            "ENGLISH" => "en",
            "FRENCH" => "fr",
            "GERMAN" => "de",
            "ITALIAN" => "it",
            "JAPANESE" => "ja",
            "KOREAN" => "ko",
            "CHINESE" => "zh",
            "SIMPLIFIED_CHINESE" | "PRC" | "CHINA" => "zh-CN",
            "TRADITIONAL_CHINESE" | "TAIWAN" => "zh-TW",
            "US" => "en-US",
            "UK" => "en-GB",
            "ROOT" => "",
            other => return Err(format!("unknown Locale.{other}")),
        };
        return Ok(Value::Locale(tag.to_owned()));
    }
    if let Some(args) = call_args(expr, "Locale") {
        let parts = string_args(&args)?;
        return Ok(Value::Locale(parts.join("-")));
    }
    if let Some(args) = call_args(expr, "ConfigKey.Domain") {
        return Ok(Value::Domains(string_args(&args)?));
    }
    if let Some(args) = call_args(expr, "EnumSet.of") {
        let mut orders = Vec::new();
        for arg in args.iter().filter(|a| !a.trim().is_empty()) {
            let name = arg
                .trim()
                .strip_prefix("SortOrder.")
                .ok_or("expected SortOrder constant")?;
            let order = rustatsu_model::SortOrder::ALL
                .iter()
                .copied()
                .find(|o| o.as_str() == name)
                .ok_or("unknown SortOrder constant")?;
            orders.push(order);
        }
        if orders.is_empty() {
            return Err("empty EnumSet.of".into());
        }
        // Java EnumSet iterates in declaration order, regardless of argument order.
        orders.sort();
        orders.dedup();
        return Ok(Value::SortOrders(
            orders.iter().map(ToString::to_string).collect(),
        ));
    }
    if let Some(args) = call_args(expr, "super.filterCapabilities.copy") {
        let mut values = Vec::new();
        for arg in args.iter().filter(|a| !a.trim().is_empty()) {
            let (name, raw) = arg
                .split_once('=')
                .ok_or("filterCapabilities.copy needs named arguments")?;
            let name = name.trim();
            if !matches!(
                name,
                "isMultipleTagsSupported"
                    | "isTagsExclusionSupported"
                    | "isSearchSupported"
                    | "isSearchWithFiltersSupported"
            ) || values.iter().any(|(n, _)| n == name)
            {
                return Err(format!("unsupported or duplicate filter capability `{name}`"));
            }
            match parse_value(raw.trim())? {
                Value::Bool(b) => values.push((name.to_owned(), b)),
                _ => return Err(format!("filter capability `{name}` is not a boolean")),
            }
        }
        return Ok(Value::FilterCapabilities(values));
    }
    // String concatenation.
    let parts = split_top_level_on(expr, '+');
    let mut s = String::new();
    for part in parts {
        let part = part.trim();
        if part.starts_with("\"\"\"") || !(part.starts_with('"') && part.ends_with('"') && part.len() >= 2) {
            return Err(format!("not a literal: `{}`", shorten(expr)));
        }
        s.push_str(&unescape(&part[1..part.len() - 1])?);
    }
    Ok(Value::Str(s))
}

fn call_args(expr: &str, name: &str) -> Option<Vec<String>> {
    let rest = expr.strip_prefix(name)?.trim_start();
    if !rest.starts_with('(') || !rest.ends_with(')') {
        return None;
    }
    if matching(rest, 0, '(', ')') != Some(rest.len() - 1) {
        return None;
    }
    Some(split_top_level(&rest[1..rest.len() - 1]))
}

fn string_args(args: &[String]) -> Result<Vec<String>, String> {
    args.iter()
        .filter(|a| !a.trim().is_empty())
        .map(|a| match parse_value(a)? {
            Value::Str(s) => Ok(s),
            other => Err(format!("expected a string, got {other:?}")),
        })
        .collect()
}

/// Kotlin string escapes; string templates (`$x`, `${...}`) are rejected.
fn unescape(s: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('"') => out.push('"'),
                Some('\'') => out.push('\''),
                Some('\\') => out.push('\\'),
                Some('$') => out.push('$'),
                Some('u') => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let code = u32::from_str_radix(&hex, 16).map_err(|e| e.to_string())?;
                    out.push(char::from_u32(code).ok_or("invalid \\u escape")?);
                }
                other => return Err(format!("unsupported escape \\{other:?}")),
            },
            '$' if chars
                .peek()
                .is_some_and(|n| *n == '{' || n.is_alphabetic() || *n == '_') =>
            {
                return Err("string template".into());
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('\'', _) => {
                // Char literal such as '"' or '\'': copy it verbatim.
                out.push(c);
                while let Some(n) = chars.next() {
                    out.push(n);
                    if n == '\\' {
                        if let Some(e) = chars.next() {
                            out.push(e);
                        }
                    } else if n == '\'' {
                        break;
                    }
                }
            }
            ('/', Some('/')) => {
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut prev = ' ';
                for n in chars.by_ref() {
                    if prev == '*' && n == '/' {
                        break;
                    }
                    prev = n;
                }
            }
            _ => out.push(c),
        }
    }
    out
}

fn matching(text: &str, open_idx: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_string: Option<char> = None;
    let mut escaped = false;
    for (i, c) in text[open_idx..].char_indices() {
        if let Some(q) = in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                in_string = None;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            in_string = Some(c);
        } else if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(open_idx + i);
            }
        }
    }
    None
}

fn split_top_level(s: &str) -> Vec<String> {
    split_top_level_on(s, ',')
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn split_top_level_on(s: &str, sep: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut in_string: Option<char> = None;
    let mut escaped = false;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        if let Some(q) = in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                in_string = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => in_string = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            c if c == sep && depth == 0 => {
                parts.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

fn unbalanced(s: &str) -> bool {
    let mut depth = 0i32;
    let mut in_string: Option<char> = None;
    let mut escaped = false;
    for c in s.chars() {
        if let Some(q) = in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                in_string = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => in_string = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    depth != 0 || in_string.is_some()
}

fn shorten(s: &str) -> String {
    if s.chars().count() > 80 {
        format!("{}…", s.chars().take(80).collect::<String>())
    } else {
        s.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_values() {
        assert_eq!(
            parse_value(r#""a\"b" + "c""#).unwrap(),
            Value::Str("a\"bc".into())
        );
        assert_eq!(
            parse_value("Locale(\"pt\", \"BR\")").unwrap(),
            Value::Locale("pt-BR".into())
        );
        assert_eq!(parse_value("Locale.ROOT").unwrap(), Value::Locale(String::new()));
        assert_eq!(
            parse_value(r#"ConfigKey.Domain("a.com", "b.com")"#).unwrap(),
            Value::Domains(vec!["a.com".into(), "b.com".into()])
        );
        assert!(parse_value(r#""$domain/x""#).is_err());
        assert_eq!(
            parse_value("EnumSet.of(SortOrder.UPDATED)").unwrap(),
            Value::SortOrders(vec!["UPDATED".into()])
        );
        assert!(parse_value("EnumSet.of(SortOrder.NOT_A_REAL_ORDER)").is_err());
        assert_eq!(
            parse_value(r#""price: \$5""#).unwrap(),
            Value::Str("price: $5".into())
        );
    }

    #[test]
    fn char_literals_do_not_open_strings() {
        let body = "class X {\n    val a = s.filterNot { c -> c == '\"' || c == '{' }\n}";
        let open = body.find('{').unwrap();
        assert_eq!(matching(body, open, '{', '}'), Some(body.len() - 1));
        assert!(!unbalanced("x == '\"'"));
    }

    #[test]
    fn comments_are_ignored() {
        assert_eq!(
            strip_comments("a // x \"y\"\nb /* c */ d \"//e\""),
            "a \nb  d \"//e\""
        );
    }

    #[test]
    fn rejects_unsupported_filter_copies() {
        for expr in [
            "super.filterCapabilities.copy(isUnknown = false)",
            "super.filterCapabilities.copy(isSearchSupported = enabled)",
            "super.filterCapabilities.copy(isSearchSupported = true, isSearchSupported = false)",
            "super.filterCapabilities.copy(isSearchSupported = true).copy(isSearchSupported = false)",
        ] {
            assert!(parse_value(expr).is_err(), "accepted {expr}");
        }
    }

    #[test]
    fn initializer_only_accepts_known_paginator_assignments() {
        assert_eq!(
            parse_body("init {\n paginator.firstPage = 1\n searchPaginator.firstPage = 1\n}").unwrap(),
            vec![("firstPage".into(), Value::Int(1))]
        );
        assert!(parse_body("init { paginator.firstPage = 1 }").is_err());
        assert!(parse_body("init { context.cookieJar.clear() }").is_err());
        assert!(parse_body("init {\n paginator.firstPage = 1\n searchPaginator.firstPage = 1\n}\noverride fun getPages() = TODO()").is_err());
    }
}
