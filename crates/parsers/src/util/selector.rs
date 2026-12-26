//! CSS selectors with Jsoup's extra pseudo-classes.
//!
//! `scraper` supports standard CSS (including `:has`). Jsoup adds text-based
//! pseudo-classes that kotatsu-parsers relies on heavily (`:contains` alone appears in
//! 133 parser files). A selector that uses any of them is split into compounds and
//! evaluated left to right: each compound's standard part is matched by `scraper`,
//! then the Jsoup filters are applied. Selectors without extensions take the plain
//! `scraper` path.
//!
//! Supported: `:contains(text)`, `:containsOwn(text)`, `:containsData(text)`,
//! `:matches(regex)`, `:matchesOwn(regex)`, `:eq(n)`, `:lt(n)`, `:gt(n)`.
//! `:has(...)` and `:not(...)` whose argument uses any of these are evaluated here too.
//! Combinators: descendant, `>`, `+`, `~`.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

use ego_tree::NodeId;
use regex::Regex;
use scraper::{ElementRef, Node, Selector};

const EXTENSIONS: &[&str] = &[
    "contains",
    "containsOwn",
    "containsData",
    "matches",
    "matchesOwn",
    "eq",
    "lt",
    "gt",
];

/// A parsed selector group, with Jsoup extensions.
#[derive(Debug)]
pub struct Query {
    /// Set when no alternative uses Jsoup extensions.
    plain: Option<Selector>,
    alternatives: Vec<Complex>,
}

#[derive(Debug)]
struct Complex {
    first: Compound,
    rest: Vec<(Combinator, Compound)>,
}

#[derive(Debug)]
struct Compound {
    css: Option<Selector>,
    filters: Vec<Filter>,
    /// The scope element itself, for selectors starting with a combinator (`> a`).
    scope: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Combinator {
    Descendant,
    Child,
    Next,
    Subsequent,
}

#[derive(Debug)]
enum Filter {
    Contains(String),
    ContainsOwn(String),
    ContainsData(String),
    Matches(Regex),
    MatchesOwn(Regex),
    Eq(usize),
    Lt(usize),
    Gt(usize),
    /// `:has(...)` with Jsoup extensions in its argument.
    Has(Query),
    /// `:not(...)`, likewise.
    Not(Query),
}

static CACHE: LazyLock<Mutex<HashMap<String, Arc<Query>>>> = LazyLock::new(Default::default);

/// Parses (and caches) a selector.
pub fn query(css: &str) -> Result<Arc<Query>, String> {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(q) = cache.get(css) {
        return Ok(Arc::clone(q));
    }
    let q = Arc::new(Query::parse(css)?);
    cache.insert(css.to_owned(), Arc::clone(&q));
    Ok(q)
}

impl Query {
    pub fn parse(css: &str) -> Result<Self, String> {
        let err = |e: String| format!("invalid selector {css:?}: {e}");
        let alternatives = split_top_level(css, |c| c == ',')
            .into_iter()
            .map(|alt| parse_complex(alt.trim()).map_err(err))
            .collect::<Result<Vec<_>, _>>()?;
        let uses_extensions = alternatives
            .iter()
            .any(|c| c.first.scope || c.compounds().any(|compound| !compound.filters.is_empty()));
        let plain = if uses_extensions {
            None
        } else {
            Some(Selector::parse(css).map_err(|e| err(e.to_string()))?)
        };
        Ok(Self { plain, alternatives })
    }

    /// The `scraper` selector, if it gives Jsoup's result for this scope.
    ///
    /// `scraper` also matches ancestors outside the scope: `a.select("div.x span")` finds
    /// spans whose `div.x` is around the `a`. Jsoup stops at the scope, so selectors with
    /// combinators are evaluated here unless the scope is the whole document.
    fn plain_for(&self, scope: ElementRef<'_>) -> Option<&Selector> {
        let is_document = parent_element(scope).is_none();
        self.plain
            .as_ref()
            .filter(|_| is_document || self.alternatives.iter().all(|c| c.rest.is_empty()))
    }

    /// All matches within `scope`, including `scope` itself (Jsoup semantics), in
    /// document order.
    pub fn select<'a>(&self, scope: ElementRef<'a>) -> Vec<ElementRef<'a>> {
        if let Some(sel) = self.plain_for(scope) {
            let own = sel.matches(&scope).then_some(scope);
            return own.into_iter().chain(scope.select(sel)).collect();
        }
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        for complex in &self.alternatives {
            for el in complex.select(scope) {
                if seen.insert(el.id()) {
                    found.push(el);
                }
            }
        }
        if self.alternatives.len() > 1 {
            sort_document_order(scope, &mut found);
        }
        found
    }

    pub fn select_first<'a>(&self, scope: ElementRef<'a>) -> Option<ElementRef<'a>> {
        if let Some(sel) = self.plain_for(scope) {
            if sel.matches(&scope) {
                return Some(scope);
            }
            return scope.select(sel).next();
        }
        self.select(scope).into_iter().next()
    }

    pub fn matches(&self, el: ElementRef<'_>) -> bool {
        match &self.plain {
            Some(sel) => sel.matches(&el),
            None => self.alternatives.iter().any(|c| c.matches(el)),
        }
    }
}

impl Complex {
    fn compounds(&self) -> impl Iterator<Item = &Compound> {
        std::iter::once(&self.first).chain(self.rest.iter().map(|(_, c)| c))
    }

    fn select<'a>(&self, scope: ElementRef<'a>) -> Vec<ElementRef<'a>> {
        let mut current: Vec<ElementRef<'a>> = if self.first.scope {
            vec![scope]
        } else {
            self_and_descendants(scope)
                .filter(|el| self.first.matches(*el))
                .collect()
        };
        for (combinator, compound) in &self.rest {
            let mut seen = HashSet::new();
            let mut next = Vec::new();
            for el in &current {
                // Siblings of the scope are outside of it.
                if el.id() == scope.id()
                    && !self.first.scope
                    && matches!(combinator, Combinator::Next | Combinator::Subsequent)
                {
                    continue;
                }
                for candidate in related(*el, *combinator) {
                    if compound.matches(candidate) && seen.insert(candidate.id()) {
                        next.push(candidate);
                    }
                }
            }
            sort_document_order(scope, &mut next);
            current = next;
        }
        current
    }

    /// Right-to-left check that `el` matches this complex selector.
    fn matches(&self, el: ElementRef<'_>) -> bool {
        let compounds: Vec<&Compound> = self.compounds().collect();
        let combinators: Vec<Combinator> = self.rest.iter().map(|(c, _)| *c).collect();
        matches_from(el, &compounds, &combinators)
    }
}

fn matches_from(el: ElementRef<'_>, compounds: &[&Compound], combinators: &[Combinator]) -> bool {
    let (last, prefix) = compounds.split_last().expect("at least one compound");
    if !last.matches(el) {
        return false;
    }
    let Some((combinator, combinators)) = combinators.split_last() else {
        return true;
    };
    let candidates: Vec<ElementRef<'_>> = match combinator {
        Combinator::Child => parent_element(el).into_iter().collect(),
        Combinator::Descendant => ancestors(el).collect(),
        Combinator::Next => prev_element_sibling(el).into_iter().collect(),
        Combinator::Subsequent => prev_element_siblings(el).collect(),
    };
    candidates
        .into_iter()
        .any(|c| matches_from(c, prefix, combinators))
}

impl Compound {
    fn matches(&self, el: ElementRef<'_>) -> bool {
        if self.scope {
            return true; // only reachable when matching without a known scope
        }
        if let Some(css) = &self.css
            && !css.matches(&el)
        {
            return false;
        }
        self.filters.iter().all(|f| f.matches(el))
    }
}

impl Filter {
    fn matches(&self, el: ElementRef<'_>) -> bool {
        match self {
            Self::Contains(s) => lower(&text(el)).contains(s.as_str()),
            Self::ContainsOwn(s) => lower(&own_text(el)).contains(s.as_str()),
            Self::ContainsData(s) => data(el).contains(s.as_str()),
            Self::Matches(re) => re.is_match(&text(el)),
            Self::MatchesOwn(re) => re.is_match(&own_text(el)),
            Self::Eq(i) => sibling_index(el) == *i,
            Self::Lt(i) => sibling_index(el) < *i,
            Self::Gt(i) => sibling_index(el) > *i,
            Self::Has(query) => query.select(el).iter().any(|found| found.id() != el.id()),
            Self::Not(query) => !query.matches(el),
        }
    }
}

// ---- parsing ----

fn parse_complex(s: &str) -> Result<Complex, String> {
    let mut compounds = Vec::new();
    let mut combinators = Vec::new();
    let mut buf = String::new();
    let mut pending: Option<Combinator> = None;
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for c in s.chars() {
        if let Some(q) = quote {
            buf.push(c);
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                buf.push(c);
            }
            '(' | '[' => {
                depth += 1;
                buf.push(c);
            }
            ')' | ']' => {
                depth -= 1;
                buf.push(c);
            }
            _ if depth > 0 => buf.push(c),
            '>' | '+' | '~' => {
                flush(&mut buf, &mut compounds, &mut combinators, &mut pending)?;
                pending = Some(match c {
                    '>' => Combinator::Child,
                    '+' => Combinator::Next,
                    _ => Combinator::Subsequent,
                });
            }
            c if c.is_whitespace() => {
                flush(&mut buf, &mut compounds, &mut combinators, &mut pending)?;
                if pending.is_none() && !compounds.is_empty() {
                    pending = Some(Combinator::Descendant);
                }
            }
            _ => buf.push(c),
        }
    }
    flush(&mut buf, &mut compounds, &mut combinators, &mut pending)?;
    if compounds.is_empty() {
        return Err("empty selector".into());
    }
    if pending.is_some_and(|p| p != Combinator::Descendant) {
        return Err("dangling combinator".into());
    }
    let mut iter = compounds.into_iter();
    let first = iter.next().expect("non-empty");
    Ok(Complex {
        first,
        rest: combinators.into_iter().zip(iter).collect(),
    })
}

fn flush(
    buf: &mut String,
    compounds: &mut Vec<Compound>,
    combinators: &mut Vec<Combinator>,
    pending: &mut Option<Combinator>,
) -> Result<(), String> {
    if buf.is_empty() {
        return Ok(());
    }
    let compound = parse_compound(buf)?;
    buf.clear();
    if !compounds.is_empty() {
        combinators.push(pending.take().unwrap_or(Combinator::Descendant));
    } else if pending.is_some() {
        // A leading combinator (`> a`) is relative to the scope element.
        compounds.push(Compound {
            css: None,
            filters: vec![],
            scope: true,
        });
        combinators.push(pending.take().expect("checked"));
    }
    compounds.push(compound);
    Ok(())
}

fn parse_compound(s: &str) -> Result<Compound, String> {
    let mut css = String::new();
    let mut filters = Vec::new();
    let mut rest = s;
    while let Some(pos) = find_extension(rest) {
        css.push_str(&rest[..pos.start]);
        let args = &rest[pos.args_start..pos.end - 1];
        filters.push(make_filter(pos.name, args)?);
        rest = &rest[pos.end..];
    }
    css.push_str(rest);
    let css = css.trim();
    let css = if css.is_empty() {
        None
    } else {
        Some(Selector::parse(css).map_err(|e| format!("{css:?}: {e}"))?)
    };
    Ok(Compound {
        css,
        filters,
        scope: false,
    })
}

struct ExtensionPos<'a> {
    name: &'a str,
    start: usize,
    args_start: usize,
    end: usize,
}

/// Finds the next Jsoup pseudo-class at nesting depth 0.
fn find_extension(s: &str) -> Option<ExtensionPos<'_>> {
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else {
            match b {
                b'"' | b'\'' => quote = Some(b),
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                b':' if depth == 0 => {
                    let name_end = s[i + 1..]
                        .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                        .map_or(s.len(), |n| i + 1 + n);
                    let name = &s[i + 1..name_end];
                    if (EXTENSIONS.contains(&name) || matches!(name, "has" | "not"))
                        && bytes.get(name_end) == Some(&b'(')
                    {
                        let end = matching_paren(s, name_end)?;
                        if matches!(name, "has" | "not") && !uses_extension(&s[name_end + 1..end]) {
                            // Plain CSS: leave it to `scraper`.
                            i = end + 1;
                            continue;
                        }
                        return Some(ExtensionPos {
                            name,
                            start: i,
                            args_start: name_end + 1,
                            end: end + 1,
                        });
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn uses_extension(css: &str) -> bool {
    EXTENSIONS.iter().any(|name| css.contains(&format!(":{name}(")))
}

fn matching_paren(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in s[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

fn make_filter(name: &str, args: &str) -> Result<Filter, String> {
    let text = unquote(args.trim());
    let index = || {
        text.trim()
            .parse::<usize>()
            .map_err(|_| format!(":{name}() needs a number, got {text:?}"))
    };
    let regex = || Regex::new(text).map_err(|e| format!(":{name}(): {e}"));
    Ok(match name {
        "contains" => Filter::Contains(lower(&normalize(text))),
        "containsOwn" => Filter::ContainsOwn(lower(&normalize(text))),
        "containsData" => Filter::ContainsData(text.to_owned()),
        "matches" => Filter::Matches(regex()?),
        "matchesOwn" => Filter::MatchesOwn(regex()?),
        "has" => Filter::Has(Query::parse(args.trim())?),
        "not" => Filter::Not(Query::parse(args.trim())?),
        "eq" => Filter::Eq(index()?),
        "lt" => Filter::Lt(index()?),
        "gt" => Filter::Gt(index()?),
        _ => return Err(format!("unsupported pseudo-class :{name}")),
    })
}

fn unquote(s: &str) -> &str {
    let b = s.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

/// Splits on `sep` outside of parentheses, brackets and quotes.
fn split_top_level(s: &str, sep: impl Fn(char) -> bool) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            c if depth == 0 && sep(c) => {
                parts.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts.into_iter().filter(|p| !p.trim().is_empty()).collect()
}

// ---- tree helpers ----

fn self_and_descendants(scope: ElementRef<'_>) -> impl Iterator<Item = ElementRef<'_>> {
    scope.descendants().filter_map(ElementRef::wrap)
}

fn related<'a>(el: ElementRef<'a>, combinator: Combinator) -> Vec<ElementRef<'a>> {
    match combinator {
        Combinator::Descendant => el.descendants().skip(1).filter_map(ElementRef::wrap).collect(),
        Combinator::Child => el.children().filter_map(ElementRef::wrap).collect(),
        Combinator::Next => el
            .next_siblings()
            .find_map(ElementRef::wrap)
            .into_iter()
            .collect(),
        Combinator::Subsequent => el.next_siblings().filter_map(ElementRef::wrap).collect(),
    }
}

fn parent_element(el: ElementRef<'_>) -> Option<ElementRef<'_>> {
    el.parent().and_then(ElementRef::wrap)
}

fn ancestors(el: ElementRef<'_>) -> impl Iterator<Item = ElementRef<'_>> {
    el.ancestors().filter_map(ElementRef::wrap)
}

fn prev_element_sibling(el: ElementRef<'_>) -> Option<ElementRef<'_>> {
    el.prev_siblings().find_map(ElementRef::wrap)
}

fn prev_element_siblings(el: ElementRef<'_>) -> impl Iterator<Item = ElementRef<'_>> {
    el.prev_siblings().filter_map(ElementRef::wrap)
}

/// Jsoup `elementSiblingIndex()`.
fn sibling_index(el: ElementRef<'_>) -> usize {
    el.prev_siblings().filter(|n| n.value().is_element()).count()
}

fn sort_document_order(scope: ElementRef<'_>, list: &mut [ElementRef<'_>]) {
    if list.len() < 2 {
        return;
    }
    // Everything found is inside the scope, except siblings for a leading `+` or `~`,
    // which already are in order.
    let order: HashMap<NodeId, usize> = scope
        .descendants()
        .enumerate()
        .map(|(i, n)| (n.id(), i))
        .collect();
    list.sort_by_key(|el| order.get(&el.id()).copied().unwrap_or(usize::MAX));
}

// ---- text helpers (Jsoup semantics, shared with html.rs) ----

pub(crate) fn text(el: ElementRef<'_>) -> String {
    fn collect(el: ElementRef<'_>, out: &mut String) {
        for child in el.children() {
            match child.value() {
                Node::Text(t) => out.push_str(t),
                Node::Element(e) => {
                    // Jsoup separates block elements (and <br>) from surrounding text.
                    let spaced = e.name() == "br" || is_block(e.name());
                    if spaced {
                        out.push(' ');
                    }
                    if let Some(child_el) = ElementRef::wrap(child) {
                        collect(child_el, out);
                    }
                    if spaced {
                        out.push(' ');
                    }
                }
                _ => {}
            }
        }
    }
    let mut raw = String::new();
    collect(el, &mut raw);
    normalize(&raw)
}

pub(crate) fn own_text(el: ElementRef<'_>) -> String {
    let mut raw = String::new();
    for child in el.children() {
        match child.value() {
            Node::Text(t) => raw.push_str(t),
            Node::Element(e) if e.name() == "br" => raw.push(' '),
            _ => {}
        }
    }
    normalize(&raw)
}

/// Jsoup `data()`: contents of `<script>`/`<style>` (and comments) in the subtree.
pub(crate) fn data(el: ElementRef<'_>) -> String {
    let mut out = String::new();
    for node in el.descendants() {
        match node.value() {
            Node::Text(t) => {
                let in_data_element = node
                    .parent()
                    .and_then(|p| {
                        p.value()
                            .as_element()
                            .map(|e| matches!(e.name(), "script" | "style"))
                    })
                    .unwrap_or(false);
                if in_data_element {
                    out.push_str(t);
                }
            }
            Node::Comment(c) => out.push_str(c),
            _ => {}
        }
    }
    out
}

pub(crate) fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn lower(s: &str) -> String {
    s.to_lowercase()
}

fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "dd"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hr"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "table"
            | "td"
            | "th"
            | "tr"
            | "ul"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use scraper::Html;

    const HTML: &str = r#"<html><body>
      <div class="post-content_item" id="alt"><h5>Alternative</h5><div class="summary-content">Alt name</div></div>
      <div class="post-content_item" id="status"><h5>Status</h5><div class="summary-content">OnGoing</div></div>
      <table class="infotable"><tr><td>Statut</td><td>En cours</td></tr></table>
      <ul><li>a</li><li class="x">b</li><li>c</li></ul>
      <script>var chapter_data = {"x":1};</script>
    </body></html>"#;

    fn ids(html: &Html, css: &str) -> Vec<String> {
        let q = Query::parse(css).unwrap();
        q.select(html.root_element())
            .into_iter()
            .map(|e| e.value().id().map(str::to_owned).unwrap_or_else(|| text(e)))
            .collect()
    }

    #[test]
    fn has_with_leading_space() {
        let html = Html::parse_fragment("<a><div><div><u id=t></u><s>x</s></div></div></a>");
        let query = Query::parse("i, div:has( #t) s").unwrap();
        assert_eq!(query.select(html.root_element()).len(), 1);
    }

    #[test]
    fn ancestors_outside_the_scope_do_not_match() {
        let html = Html::parse_fragment(
            "<div class=x><a><b>1</b><p class=x><b>2</b></p></a><i>3</i><a class=y></a><i>4</i></div>",
        );
        let a = Query::parse("a")
            .unwrap()
            .select_first(html.root_element())
            .unwrap();
        let texts = |css: &str| -> Vec<String> {
            Query::parse(css)
                .unwrap()
                .select(a)
                .into_iter()
                .map(text)
                .collect()
        };
        assert_eq!(texts(".x b"), ["2"]);
        assert_eq!(texts("a b"), ["1", "2"], "the scope itself counts");
        assert!(texts("a + i").is_empty());
    }

    #[test]
    fn extensions_inside_has_and_not() {
        let html = Html::parse_fragment("<p><b>new</b></p><p id=x><b>old</b></p><p id=y><i>old</i></p>");
        let ids = |css: &str| -> Vec<Option<&str>> {
            let found = Query::parse(css).unwrap().select(html.root_element());
            found.iter().map(|e| e.value().attr("id")).collect()
        };
        assert_eq!(ids("p:has(b:contains(old))"), [Some("x")]);
        assert_eq!(ids("p:not(:has(b:contains(old)))"), [None, Some("y")]);
        assert_eq!(ids("p:not(:contains(new))"), [Some("x"), Some("y")]);
    }

    #[test]
    fn contains_is_case_insensitive_and_in_groups() {
        let html = Html::parse_document(HTML);
        assert_eq!(ids(&html, "div.post-content_item:contains(status)"), ["status"]);
        // Madara-style group: document order, no duplicates.
        assert_eq!(
            ids(
                &html,
                "div.post-content_item:contains(Status), div.post-content_item:contains(Alt)"
            ),
            ["alt", "status"]
        );
        assert_eq!(
            ids(&html, ".post-content_item:contains(Alt) .summary-content"),
            ["Alt name"]
        );
        assert_eq!(ids(&html, ".infotable td:contains(Statut)"), ["Statut"]);
    }

    #[test]
    fn index_data_and_regex_pseudos() {
        let html = Html::parse_document(HTML);
        assert_eq!(ids(&html, "ul li:eq(1)"), ["b"]);
        assert_eq!(ids(&html, "ul > li:gt(0)"), ["b", "c"]);
        assert_eq!(ids(&html, "li:lt(1)"), ["a"]);
        assert_eq!(ids(&html, "script:containsData(chapter_data)").len(), 1);
        assert_eq!(ids(&html, "h5:matches(^Stat)"), ["Status"]);
        assert_eq!(ids(&html, "h5:contains(Status) + div"), ["OnGoing"]);
    }

    #[test]
    fn plain_selectors_and_matches() {
        let html = Html::parse_document(HTML);
        assert_eq!(ids(&html, "li.x, div#status"), ["status", "b"]);
        let q = Query::parse("div:contains(OnGoing) > .summary-content").unwrap();
        let target = Query::parse("#status .summary-content")
            .unwrap()
            .select(html.root_element())[0];
        assert!(q.matches(target));
        assert!(Query::parse("div:contains(").is_err());
    }
}
