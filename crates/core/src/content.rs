use ego_tree::NodeRef;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use scraper::{ElementRef, Html, Node, Selector};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: Option<String>,
    pub footnote: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equation: Option<Equation>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Equation {
    pub src: String,
    pub width: u32,
    pub height: u32,
    pub baseline: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Image {
    pub src: String,
    pub width: u32,
    pub height: u32,
    pub caption: Vec<Span>,
    pub math: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    pub detail: String,
    pub text: String,
    pub url: Option<String>,
    pub media: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Block {
    Paragraph(Vec<Span>),
    Heading(u8, Vec<Span>),
    ListItem {
        depth: u8,
        marker: String,
        spans: Vec<Span>,
    },
    Quote(Vec<Span>),
    PullQuote(Vec<Span>),
    Image(Image),
    Code(String),
    Rule,
    Card(Card),
    Table(Vec<Vec<Vec<Span>>>),
    Paywall,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Article {
    pub id: u64,
    pub title: String,
    pub subtitle: String,
    pub publication: String,
    pub author: String,
    pub date: String,
    pub url: String,
    pub words: u32,
    pub cover: Option<Image>,
    pub blocks: Vec<Block>,
    pub footnotes: BTreeMap<u32, Vec<Block>>,
}

impl Article {
    pub fn is_local(&self) -> bool {
        is_local_id(self.id)
    }

    pub fn from_response(value: &Value) -> Option<Self> {
        Self::parse_response(value, false)
    }

    pub fn from_paid_comparison(signed_in: &Value, signed_out: &Value) -> Option<Self> {
        let preview = Self::from_response(signed_out)?;
        if !preview.is_preview() || !Self::has_longer_body(signed_in, signed_out) {
            return None;
        }
        Self::parse_response(signed_in, true)
            .filter(|article| article.id == preview.id && !article.is_preview())
    }

    pub fn has_longer_body(candidate: &Value, preview: &Value) -> bool {
        let size = |value: &Value| {
            let value = value.get("result").unwrap_or(value);
            let post = value.get("post").unwrap_or(value);
            post["body_html"].as_str().unwrap_or_default().len()
        };
        let preview_size = size(preview);
        preview_size > 0 && size(candidate) > preview_size + (preview_size / 2).max(400)
    }

    fn parse_response(value: &Value, verified_body: bool) -> Option<Self> {
        let value = value.get("result").unwrap_or(value);
        let post = value.get("post").unwrap_or(value);
        let id = post.get("id")?.as_u64()?;
        let publication = value.get("publication").or_else(|| post.get("publication"));
        let text = |keys: &[&str]| -> String {
            keys.iter()
                .find_map(|key| {
                    post.get(key)
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty())
                })
                .unwrap_or_default()
                .to_owned()
        };
        let body = text(&["body_html", "bodyHtml"]);
        let excerpt = text(&["truncated_body_text"]);
        let hidden = post["hidden"].as_bool();
        let explicit_preview = ["is_preview", "free_unlock_required"].iter().any(|key| {
            post[key].as_bool() == Some(true) || post["inboxItem"][key].as_bool() == Some(true)
        });
        let access = verified_body
            || hidden == Some(false)
            || value["subscription"]["membership_state"] == "subscribed";
        let preview = post["audience"] == "only_paid"
            && (hidden == Some(true)
                || explicit_preview
                || body.is_empty()
                || (!access && !excerpt.is_empty()));
        let (mut blocks, footnotes) = parse(if body.is_empty() { &excerpt } else { &body });
        if preview {
            blocks.push(Block::Paywall);
        }
        let cover = post
            .get("cover_image")
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty())
            .map(|src| Image {
                src: src.into(),
                width: 1200,
                height: 620,
                caption: Vec::new(),
                math: false,
            });
        let cover = cover.filter(
            |cover| !matches!(blocks.first(), Some(Block::Image(first)) if first.src == cover.src),
        );
        let author = post
            .get("publishedBylines")
            .or_else(|| post.get("published_bylines"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|line| {
                line.get("name")
                    .or_else(|| line.get("author_name"))
                    .and_then(Value::as_str)
            })
            .collect::<Vec<_>>()
            .join(", ");
        Some(Self {
            id,
            title: text(&["title"]),
            subtitle: text(&["subtitle", "description"]),
            publication: publication
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("Substack")
                .to_owned(),
            author,
            date: text(&["post_date", "postDate"]),
            url: text(&["canonical_url", "canonicalUrl", "url"]),
            words: post
                .get("wordcount")
                .or_else(|| post.get("word_count"))
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0),
            cover,
            blocks,
            footnotes,
        })
    }

    pub fn is_preview(&self) -> bool {
        matches!(self.blocks.last(), Some(Block::Paywall))
    }
}

// Substack uses positive JSON integers within JavaScript's safe integer range.
pub fn is_local_id(id: u64) -> bool {
    id >= 1 << 63
}

pub const MATH_INLINE_PREFIX: &str = "math:inline:";
pub const MATH_DISPLAY_PREFIX: &str = "math:display:";

pub fn math_src(display: bool, expression: &str) -> String {
    let prefix = if display {
        MATH_DISPLAY_PREFIX
    } else {
        MATH_INLINE_PREFIX
    };
    format!(
        "{prefix}{}",
        utf8_percent_encode(expression.trim(), NON_ALPHANUMERIC)
    )
}

pub fn parse_math_src(src: &str) -> Option<(bool, String)> {
    let (display, encoded) = if let Some(rest) = src.strip_prefix(MATH_DISPLAY_PREFIX) {
        (true, rest)
    } else {
        (false, src.strip_prefix(MATH_INLINE_PREFIX)?)
    };
    let expression = percent_decode_str(encoded).decode_utf8().ok()?.into_owned();
    if expression.is_empty() {
        None
    } else {
        Some((display, expression))
    }
}

fn math_expression(element: ElementRef<'_>) -> Option<String> {
    let data = metadata(element);
    let raw = data
        .get("persistentExpression")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| element.text().collect::<String>());
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

pub fn parse(html: &str) -> (Vec<Block>, BTreeMap<u32, Vec<Block>>) {
    let doc = Html::parse_fragment(html);
    let mut parser = Parser::default();
    let mut blocks = Vec::new();
    parser.children(doc.root_element(), &mut blocks);
    (blocks, parser.footnotes)
}

#[derive(Default)]
struct Parser {
    footnotes: BTreeMap<u32, Vec<Block>>,
}

fn number(target: &str) -> Option<u32> {
    target.rsplit_once('-')?.1.parse().ok()
}

fn metadata(element: ElementRef<'_>) -> Value {
    element
        .attr("data-attrs")
        .and_then(|value| serde_json::from_str(value).ok())
        .unwrap_or_default()
}

fn is_class(element: ElementRef<'_>, names: &[&str]) -> bool {
    element
        .value()
        .classes()
        .any(|class| names.contains(&class))
}

fn removed(element: ElementRef<'_>) -> bool {
    matches!(
        element.value().name(),
        "style" | "script" | "noscript" | "button"
    ) || is_class(
        element,
        &[
            "button-wrapper",
            "subscription-widget-wrap-editor",
            "poll-embed",
            "image-link-expand",
            "footnote-number",
            "subscription-widget-wrap",
        ],
    )
}

fn selector(pattern: &str) -> Selector {
    Selector::parse(pattern).expect("Built-in selector")
}

#[derive(Default)]
struct Inline {
    spans: Vec<Span>,
    needs_space: bool,
}

impl Inline {
    fn text(&mut self, value: &str, style: &Span) {
        let mut text = String::new();
        for c in value.chars() {
            if c.is_whitespace() && c != '\u{00a0}' {
                self.needs_space = !text.is_empty() || !self.spans.is_empty();
            } else {
                if self.needs_space {
                    text.push(' ');
                    self.needs_space = false;
                }
                text.push(c);
            }
        }
        if text.is_empty() {
            return;
        }
        let mut styled = style.clone();
        styled.text = text;
        self.spans.push(styled);
    }

    fn equation(&mut self, expression: &str, style: &Span) {
        if self.needs_space {
            if let Some(last) = self.spans.last_mut().filter(|span| span.equation.is_none()) {
                last.text.push(' ');
            } else {
                let mut space = style.clone();
                space.text = " ".into();
                self.spans.push(space);
            }
            self.needs_space = false;
        }
        let mut styled = style.clone();
        styled.text = expression.to_owned();
        styled.equation = Some(Equation {
            src: math_src(false, expression),
            width: 0,
            height: 0,
            baseline: 0,
        });
        self.spans.push(styled);
    }

    fn node(&mut self, node: NodeRef<'_, Node>, style: &Span) {
        match node.value() {
            Node::Text(text) => self.text(text, style),
            Node::Element(_) => {
                let element = ElementRef::wrap(node).unwrap();
                if removed(element) {
                    return;
                }
                let mut style = style.clone();
                match element.value().name() {
                    "strong" | "b" => style.bold = true,
                    "em" | "i" => style.italic = true,
                    "code" => style.code = true,
                    "br" => {
                        self.needs_space = !self.spans.is_empty();
                        return;
                    }
                    "a" => {
                        let target = element.attr("href");
                        style.footnote = target
                            .filter(|href| href.starts_with("#footnote-"))
                            .and_then(number);
                        style.link = target
                            .filter(|_| style.footnote.is_none())
                            .map(str::to_owned);
                    }
                    _ => {}
                }
                if is_class(element, &["mention-wrap"]) {
                    let data = metadata(element);
                    if let Some(name) = data
                        .get("name")
                        .or_else(|| data.get("handle"))
                        .and_then(Value::as_str)
                    {
                        self.text(&format!("@{}", name.trim_start_matches('@')), &style);
                    }
                } else if is_class(element, &["latex-inline"])
                    || (element.value().name() == "span" && is_class(element, &["math"]))
                {
                    if let Some(expression) = math_expression(element) {
                        self.equation(&expression, &style);
                    }
                } else {
                    for child in element.children() {
                        self.node(child, &style);
                    }
                }
            }
            _ => {}
        }
    }

    fn take(&mut self) -> Vec<Span> {
        self.needs_space = false;
        std::mem::take(&mut self.spans)
    }
}

fn inline(element: ElementRef<'_>) -> Vec<Span> {
    let mut result = Inline::default();
    for child in element.children() {
        result.node(child, &Span::default());
    }
    result.spans
}

fn joined(spans: &[Span]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

impl Parser {
    fn children(&mut self, container: ElementRef<'_>, out: &mut Vec<Block>) {
        let mut text = Inline::default();
        for child in container.children() {
            if let Some(element) = ElementRef::wrap(child)
                && (matches!(
                    element.value().name(),
                    "p" | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "section"
                        | "article"
                        | "div"
                        | "figure"
                        | "ul"
                        | "ol"
                        | "blockquote"
                        | "hr"
                        | "pre"
                        | "img"
                        | "iframe"
                        | "table"
                ) || is_class(element, &["latex-rendered"]))
            {
                paragraph(text.take(), out);
                self.element(element, out);
            } else {
                text.node(child, &Span::default());
            }
        }
        paragraph(text.take(), out);
    }

    fn element(&mut self, element: ElementRef<'_>, out: &mut Vec<Block>) {
        if removed(element) {
            return;
        }
        let name = element.value().name();
        if is_class(element, &["footnote"]) {
            let Some(id) = element
                .select(&selector("a.footnote-number"))
                .next()
                .and_then(|anchor| anchor.attr("id"))
                .and_then(number)
            else {
                return;
            };
            let mut body = Vec::new();
            if let Some(content) = element.select(&selector(".footnote-content")).next() {
                self.children(content, &mut body);
            }
            self.footnotes.insert(id, body);
        } else if is_class(element, &["pullquote"]) {
            out.push(Block::PullQuote(inline(element)));
        } else if is_class(element, &["callout-block"]) {
            out.push(Block::Quote(inline(element)));
        } else if is_class(element, &["latex-rendered"])
            || (name == "div" && is_class(element, &["math"]))
        {
            if let Some(expression) = math_expression(element) {
                out.push(Block::Image(Image {
                    src: math_src(true, &expression),
                    width: 0,
                    height: 0,
                    caption: Vec::new(),
                    math: true,
                }));
            }
        } else if matches!(name, "img" | "figure")
            || is_class(
                element,
                &["captioned-image-container", "image-gallery-embed"],
            )
        {
            let caption = element
                .select(&selector("figcaption"))
                .next()
                .map(inline)
                .unwrap_or_default();
            if name == "img" {
                add_image(element, caption, out);
            } else {
                for img in element.select(&selector("img")) {
                    add_image(img, caption.clone(), out);
                }
            }
        } else if is_class(
            element,
            &["twitter-embed", "embedded-post-wrap", "digest-post-embed"],
        ) {
            let data = metadata(element);
            let field = |name| data.get(name).and_then(Value::as_str).map(str::to_owned);
            let twitter = is_class(element, &["twitter-embed"]);
            let text = field("full_text")
                .or_else(|| field("title"))
                .unwrap_or_else(|| joined(&inline(element)));
            let url = field("url").or_else(|| {
                element
                    .select(&selector("a[href]"))
                    .next()
                    .and_then(|a| a.attr("href"))
                    .map(str::to_owned)
            });
            out.push(Block::Card(Card {
                name: field("author_name")
                    .or_else(|| {
                        data.get("user")
                            .and_then(|u| u.get("name"))
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| {
                        if twitter {
                            "Embedded post"
                        } else {
                            "Substack post"
                        }
                        .into()
                    }),
                detail: field("screen_name").unwrap_or_default(),
                text,
                url,
                media: false,
            }));
        } else if name == "iframe"
            || is_class(
                element,
                &[
                    "youtube-wrap",
                    "native-video-embed",
                    "native-audio-embed",
                    "spotify-wrap",
                    "datawrapper-wrap",
                    "code-embed",
                ],
            )
        {
            let data = metadata(element);
            let video = is_class(element, &["youtube-wrap", "native-video-embed"]);
            let audio = is_class(element, &["native-audio-embed", "spotify-wrap"]);
            let title = if video {
                "Video"
            } else if audio {
                "Audio"
            } else {
                "Embedded media"
            };
            out.push(Block::Card(Card {
                name: title.into(),
                detail: String::new(),
                text: "Open this on your phone to play it.".into(),
                url: data
                    .get("url")
                    .and_then(Value::as_str)
                    .or_else(|| element.attr("src"))
                    .map(str::to_owned),
                media: true,
            }));
        } else {
            match name {
                "p" => {
                    if element
                        .select(&selector("img, .latex-rendered, div.math"))
                        .next()
                        .is_some()
                    {
                        self.children(element, out);
                    } else {
                        paragraph(inline(element), out);
                    }
                }
                "blockquote" => out.push(Block::Quote(inline(element))),
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    out.push(Block::Heading(name.as_bytes()[1] - b'0', inline(element)))
                }
                "pre" => out.push(Block::Code(element.text().collect::<String>())),
                "hr" => out.push(Block::Rule),
                "ul" | "ol" => self.list(element, 0, out),
                "table" => {
                    let rows = element
                        .select(&selector("tr"))
                        .map(|row| {
                            row.child_elements()
                                .filter(|child| matches!(child.value().name(), "th" | "td"))
                                .map(inline)
                                .collect::<Vec<_>>()
                        })
                        .filter(|row| !row.is_empty())
                        .collect();
                    out.push(Block::Table(rows));
                }
                _ => self.children(element, out),
            }
        }
    }
    fn list(&mut self, element: ElementRef<'_>, depth: u8, out: &mut Vec<Block>) {
        let start = element
            .attr("start")
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(1);
        for (index, child) in element
            .child_elements()
            .filter(|child| child.value().name() == "li")
            .enumerate()
        {
            let mut marker = if element.value().name() == "ol" {
                format!("{}.", start + index)
            } else {
                "•".into()
            };
            let mut text = Inline::default();
            let mut emitted_any = false;
            let flush = |text: &mut Inline,
                         marker: &mut String,
                         emitted_any: &mut bool,
                         out: &mut Vec<Block>| {
                let spans = text.take();
                if !spans.is_empty() {
                    out.push(Block::ListItem {
                        depth,
                        marker: std::mem::take(marker),
                        spans,
                    });
                    *emitted_any = true;
                }
            };
            for node in child.children() {
                if let Some(el) = ElementRef::wrap(node) {
                    let tag = el.value().name();
                    if matches!(tag, "ol" | "ul") {
                        flush(&mut text, &mut marker, &mut emitted_any, out);
                        self.list(el, depth.saturating_add(1), out);
                        continue;
                    }
                    if is_class(el, &["latex-rendered"])
                        || (tag == "div" && is_class(el, &["math"]))
                        || matches!(
                            tag,
                            "figure" | "img" | "pre" | "blockquote" | "table" | "hr"
                        )
                    {
                        flush(&mut text, &mut marker, &mut emitted_any, out);
                        self.element(el, out);
                        emitted_any = true;
                        continue;
                    }
                    if tag == "p" {
                        if el
                            .select(&selector("img, .latex-rendered, div.math"))
                            .next()
                            .is_some()
                        {
                            flush(&mut text, &mut marker, &mut emitted_any, out);
                            self.children(el, out);
                            emitted_any = true;
                            continue;
                        }
                        if emitted_any || !text.spans.is_empty() {
                            flush(&mut text, &mut marker, &mut emitted_any, out);
                            let spans = inline(el);
                            if !spans.is_empty() {
                                out.push(Block::ListItem {
                                    depth,
                                    marker: std::mem::take(&mut marker),
                                    spans,
                                });
                                emitted_any = true;
                            }
                            continue;
                        }
                    }
                }
                text.node(node, &Span::default());
            }
            flush(&mut text, &mut marker, &mut emitted_any, out);
        }
    }
}

fn paragraph(spans: Vec<Span>, out: &mut Vec<Block>) {
    if !spans.is_empty() {
        out.push(Block::Paragraph(spans));
    }
}

fn add_image(element: ElementRef<'_>, caption: Vec<Span>, out: &mut Vec<Block>) {
    let data = metadata(element);
    let src = data
        .get("src")
        .and_then(Value::as_str)
        .or_else(|| element.attr("src"));
    let Some(src) = src.filter(|src| !src.is_empty()) else {
        return;
    };
    let dimension = |key, fallback| {
        data.get(key)
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .or_else(|| element.attr(key).and_then(|value| value.parse().ok()))
            .filter(|n| *n > 0)
            .unwrap_or(fallback)
    };
    out.push(Block::Image(Image {
        src: src.into(),
        width: dimension("width", 1200),
        height: dimension("height", 675),
        caption,
        math: false,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_inline_and_display_math_including_inside_lists() {
        let html = r#"
            <p>See <span class="latex-inline" data-attrs='{"persistentExpression":"x^2"}'>x^2</span> here.</p>
            <ul>
                <li>First: <div class="latex-rendered" data-attrs='{"persistentExpression":"a + b = c"}'></div></li>
            </ul>
        "#;
        let (blocks, _) = parse(html);
        assert_eq!(blocks.len(), 3);
        let Block::Paragraph(spans) = &blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(spans[0].text, "See ");
        assert_eq!(spans[1].text, "x^2");
        assert_eq!(
            spans[1]
                .equation
                .as_ref()
                .and_then(|eq| parse_math_src(&eq.src)),
            Some((false, "x^2".into()))
        );
        assert_eq!(spans[2].text, " here.");

        assert!(matches!(&blocks[1], Block::ListItem { depth: 0, .. }));
        let Block::Image(img) = &blocks[2] else {
            panic!("expected display math block after list item text");
        };
        assert!(img.math);
        assert!(img.caption.is_empty());
        assert_eq!(parse_math_src(&img.src), Some((true, "a + b = c".into())));
    }
}
