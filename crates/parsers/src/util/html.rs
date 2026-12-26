//! A small Jsoup-flavored layer over `scraper`.
//!
//! [`Element`] carries the document's base URL so the URL helpers
//! (`attr_as_relative_url`, `src`, ...) work like their Jsoup counterparts, and
//! selectors accept Jsoup's extra pseudo-classes (see [`super::selector`]).

use html5ever::driver::{ParseOpts, parse_document};
use html5ever::tendril::TendrilSink;
use std::sync::Arc;

use scraper::{ElementRef, Html, HtmlTreeSink};
use url::Url;

use super::selector::{self, Query};
use crate::{Error, Result};

/// Parses (and caches) a selector, reporting invalid ones as errors. Use this to
/// validate selectors that come from data (engine configs).
pub fn try_selector(css: &str) -> Result<Arc<Query>, String> {
    selector::query(css)
}

/// Selectors in parser code are constants, so an invalid one is a programming error.
/// Data-driven selectors are validated with [`try_selector`] when they are loaded.
fn query(css: &str) -> Arc<Query> {
    selector::query(css).unwrap_or_else(|e| panic!("{e}"))
}

/// A parsed HTML document with its URL (Jsoup's `Document`).
pub struct Document {
    html: Html,
    url: Url,
}

impl Document {
    /// Parses like Jsoup, which has no scripting: the contents of `<noscript>` (where
    /// lazy-loading sites keep the real images) are elements, not text.
    pub fn parse(body: &str, url: Url) -> Self {
        let mut options = ParseOpts::default();
        options.tree_builder.scripting_enabled = false;
        let html = parse_document(HtmlTreeSink::new(Html::new_document()), options).one(body);
        Self { html, url }
    }

    pub fn from_response(response: &rustatsu_net::Response) -> Self {
        Self::parse(&response.text(), response.url.clone())
    }

    pub fn url(&self) -> &Url {
        &self.url
    }

    pub fn root(&self) -> Element<'_> {
        Element {
            el: self.html.root_element(),
            base: &self.url,
        }
    }

    /// Jsoup `body()`, falling back to the root element.
    pub fn body(&self) -> Element<'_> {
        self.root().select_first("body").unwrap_or_else(|| self.root())
    }

    pub fn select(&self, css: &str) -> Vec<Element<'_>> {
        self.root().select(css)
    }

    pub fn select_first(&self, css: &str) -> Option<Element<'_>> {
        self.root().select_first(css)
    }

    pub fn select_first_or_err(&self, css: &str) -> Result<Element<'_>> {
        self.root().select_first_or_err(css)
    }

    pub fn select_last(&self, css: &str) -> Option<Element<'_>> {
        self.root().select_last(css)
    }

    /// Jsoup `getElementById`.
    pub fn element_by_id(&self, id: &str) -> Option<Element<'_>> {
        let root = self.root();
        root.el
            .descendants()
            .filter_map(ElementRef::wrap)
            .find(|e| e.value().id() == Some(id))
            .map(|e| root.wrap(e))
    }
}

/// Jsoup `Elements.html()`: inner HTML of each element, joined by newlines.
pub fn elements_html(elements: &[Element<'_>]) -> String {
    elements.iter().map(Element::html).collect::<Vec<_>>().join("\n")
}

/// Jsoup `Elements.text()`: the texts of all elements joined with spaces.
pub fn elements_text(elements: &[Element<'_>]) -> String {
    elements
        .iter()
        .filter_map(Element::text_or_null)
        .collect::<Vec<_>>()
        .join(" ")
}

/// An element plus its document's base URL (Jsoup's `Element`).
#[derive(Clone, Copy)]
pub struct Element<'a> {
    el: ElementRef<'a>,
    base: &'a Url,
}

impl<'a> Element<'a> {
    fn wrap(&self, el: ElementRef<'a>) -> Self {
        Self { el, base: self.base }
    }

    pub fn inner(&self) -> ElementRef<'a> {
        self.el
    }

    pub fn name(&self) -> &'a str {
        self.el.value().name()
    }

    /// The document URL (Jsoup `baseUri()`).
    pub fn base_url(&self) -> &'a Url {
        self.base
    }

    /// Port of the `Element.host` extension: host of the document URL.
    pub fn host(&self) -> Option<&'a str> {
        self.base.host_str()
    }

    /// Like Jsoup, matches the element itself as well as its descendants.
    pub fn select(&self, css: &str) -> Vec<Self> {
        query(css)
            .select(self.el)
            .into_iter()
            .map(|e| self.wrap(e))
            .collect()
    }

    pub fn select_first(&self, css: &str) -> Option<Self> {
        query(css).select_first(self.el).map(|e| self.wrap(e))
    }

    /// Port of `selectLast`.
    pub fn select_last(&self, css: &str) -> Option<Self> {
        self.select(css).pop()
    }

    /// Port of `selectFirstOrThrow`.
    pub fn select_first_or_err(&self, css: &str) -> Result<Self> {
        self.select_first(css)
            .ok_or_else(|| Error::parse(format!("Cannot find \"{css}\""), self.base.as_str()))
    }

    /// Port of `selectOrThrow`: fails when nothing matches.
    pub fn select_or_err(&self, css: &str) -> Result<Vec<Self>> {
        let found = self.select(css);
        if found.is_empty() {
            return Err(Error::parse(
                format!("Empty result for \"{css}\""),
                self.base.as_str(),
            ));
        }
        Ok(found)
    }

    /// Jsoup `is(css)`.
    pub fn is(&self, css: &str) -> bool {
        query(css).matches(self.el)
    }

    /// Jsoup `text()`: all descendant text, whitespace-normalized and trimmed.
    pub fn text(&self) -> String {
        selector::text(self.el)
    }

    /// Port of `textOrNull()`.
    pub fn text_or_null(&self) -> Option<String> {
        let t = self.text();
        (!t.is_empty()).then_some(t)
    }

    /// Jsoup `ownText()`: only direct child text nodes; a `<br>` child becomes a space.
    pub fn own_text(&self) -> String {
        selector::own_text(self.el)
    }

    /// Jsoup `data()`: script/style contents.
    pub fn data(&self) -> String {
        selector::data(self.el)
    }

    /// Jsoup `html()`: inner HTML (not pretty-printed, unlike Jsoup's default).
    pub fn html(&self) -> String {
        self.el.inner_html()
    }

    /// Jsoup `outerHtml()`.
    pub fn outer_html(&self) -> String {
        self.el.html()
    }

    /// Jsoup `attr()`: the value, or `""` when missing.
    pub fn attr(&self, name: &str) -> &'a str {
        self.el.value().attr(name).unwrap_or("")
    }

    pub fn has_attr(&self, name: &str) -> bool {
        self.el.value().attr(name).is_some()
    }

    /// Port of `attrOrNull`: trimmed, `None` when missing or blank.
    pub fn attr_or_null(&self, name: &str) -> Option<String> {
        let v = self.attr(name).trim();
        (!v.is_empty()).then(|| v.to_owned())
    }

    /// Port of `attrAsRelativeUrlOrNull`.
    pub fn attr_as_relative_url_or_null(&self, name: &str) -> Option<String> {
        let attr = self.attr_or_null(name)?;
        if attr.starts_with("data:") {
            return None;
        }
        if attr.starts_with('/') {
            return Some(attr);
        }
        let host = self.base.host_str()?;
        Some(crate::util::substring_after(&attr, host).to_owned())
    }

    /// Port of `attrAsRelativeUrl`.
    pub fn attr_as_relative_url(&self, name: &str) -> Result<String> {
        self.attr_as_relative_url_or_null(name).ok_or_else(|| {
            Error::parse(
                format!("Cannot get relative url for {name}: \"{}\"", self.attr(name)),
                self.base.as_str(),
            )
        })
    }

    /// Port of `attrAsAbsoluteUrlOrNull`: resolved against the document URL.
    pub fn attr_as_absolute_url_or_null(&self, name: &str) -> Option<String> {
        let attr = self.attr_or_null(name)?;
        if attr.starts_with("data:") {
            return None;
        }
        self.base.join(&attr).ok().map(String::from)
    }

    /// Port of `attrAsAbsoluteUrl`.
    pub fn attr_as_absolute_url(&self, name: &str) -> Result<String> {
        self.attr_as_absolute_url_or_null(name).ok_or_else(|| {
            Error::parse(
                format!("Cannot get absolute url for {name}: \"{}\"", self.attr(name)),
                self.base.as_str(),
            )
        })
    }

    /// Jsoup `lastElementSibling()`: the parent's last element child (may be `self`).
    pub fn last_element_sibling(&self) -> Option<Self> {
        self.parent().and_then(|p| p.children().pop())
    }

    /// Jsoup `lastElementChild()`.
    pub fn last_element_child(&self) -> Option<Self> {
        self.children().pop()
    }

    /// Port of `src()`: the first usable lazy-loading image attribute.
    pub fn src(&self) -> Option<String> {
        const NAMES: [&str; 10] = [
            "data-src",
            "data-cfsrc",
            "data-original",
            "data-cdn",
            "data-sizes",
            "data-lazy-src",
            "data-srcset",
            "original-src",
            "data-wpfc-original-src",
            "src",
        ];
        NAMES.iter().find_map(|n| self.attr_as_absolute_url_or_null(n))
    }

    /// Port of `requireSrc()`.
    pub fn require_src(&self) -> Result<String> {
        self.src()
            .ok_or_else(|| Error::parse("Image src not found", self.base.as_str()))
    }

    /// Port of `styleValueOrNull`: a property of the inline `style` attribute.
    pub fn style_value_or_null(&self, property: &str) -> Option<String> {
        let re = regex::Regex::new(&format!(r"{}\s*:\s*[^;]+", regex::escape(property))).ok()?;
        let css = re.find(self.attr("style"))?.as_str();
        Some(crate::util::substring_after(css, ":").trim().to_owned())
    }

    pub fn parent(&self) -> Option<Self> {
        self.el.parent().and_then(ElementRef::wrap).map(|e| self.wrap(e))
    }

    /// Jsoup `parents()`: ancestors from the parent upwards.
    pub fn parents(&self) -> Vec<Self> {
        self.el
            .ancestors()
            .filter_map(ElementRef::wrap)
            .map(|e| self.wrap(e))
            .collect()
    }

    /// Jsoup `nextElementSibling()`.
    pub fn next_element_sibling(&self) -> Option<Self> {
        self.el
            .next_siblings()
            .find_map(ElementRef::wrap)
            .map(|e| self.wrap(e))
    }

    pub fn children(&self) -> Vec<Self> {
        self.el
            .children()
            .filter_map(ElementRef::wrap)
            .map(|e| self.wrap(e))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(html: &str) -> Document {
        Document::parse(html, Url::parse("https://example.org/manga/1").unwrap())
    }

    #[test]
    fn noscript_content_is_parsed() {
        let url = Url::parse("https://site.test/").unwrap();
        let doc = Document::parse("<div><noscript><img src=/a.jpg></noscript></div>", url);
        assert_eq!(doc.select("div img").len(), 1);
    }

    #[test]
    fn text_is_normalized_like_jsoup() {
        let d = doc("<div id=a>  Hello <b>big</b>\n world<p>para</p>tail<br>end</div>");
        assert_eq!(
            d.select_first("#a").unwrap().text(),
            "Hello big world para tail end"
        );
        // Jsoup's ownText() skips child elements without padding (only <br> adds a space).
        assert_eq!(d.select_first("#a").unwrap().own_text(), "Hello worldtail end");
    }

    #[test]
    fn url_helpers() {
        let d = doc(
            r#"<a id=r href="https://example.org/manga/2">x</a><a id=s href="/manga/3">y</a>
               <img id=i data-src=" /img/1.jpg " src="data:abc">"#,
        );
        assert_eq!(
            d.select_first("#r")
                .unwrap()
                .attr_as_relative_url("href")
                .unwrap(),
            "/manga/2"
        );
        assert_eq!(
            d.select_first("#s")
                .unwrap()
                .attr_as_relative_url("href")
                .unwrap(),
            "/manga/3"
        );
        assert_eq!(
            d.select_first("#i").unwrap().src().as_deref(),
            Some("https://example.org/img/1.jpg")
        );
        assert!(
            d.select_first("#r")
                .unwrap()
                .attr_as_relative_url_or_null("missing")
                .is_none()
        );
        assert_eq!(d.root().host(), Some("example.org"));
    }

    #[test]
    fn select_includes_self_and_navigation_works() {
        let d = doc("<ul><li class=x><a>1</a></li><li class=x>2</li></ul>");
        let first = d.select_first("li.x").unwrap();
        assert_eq!(first.select("li").len(), 1);
        assert_eq!(first.next_element_sibling().unwrap().text(), "2");
        assert_eq!(first.parent().unwrap().name(), "ul");
        assert_eq!(
            first.parents().iter().map(|p| p.name()).collect::<Vec<_>>(),
            ["ul", "body", "html"]
        );
        assert_eq!(d.select_last("li.x").unwrap().text(), "2");
        assert!(d.select_first_or_err("table").is_err());
        assert!(d.element_by_id("nope").is_none());
    }

    #[test]
    fn jsoup_pseudos_work_through_element() {
        let d = doc("<div class=i><h5>Status</h5><div class=s>OnGoing</div></div>");
        let el = d.select_first("div.i:contains(status)").unwrap();
        assert_eq!(el.select_last("div.s").unwrap().text(), "OnGoing");
    }
}
