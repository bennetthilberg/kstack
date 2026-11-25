use ego_tree::NodeRef;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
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
                } else if is_class(element, &["latex-inline"]) {
                    let data = metadata(element);
                    if let Some(expression) =
                        data.get("persistentExpression").and_then(Value::as_str)
                    {
                        self.text(expression, &style);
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
        } else if is_class(element, &["latex-rendered"]) {
            let data = metadata(element);
            if let Some(expression) = data.get("persistentExpression").and_then(Value::as_str) {
                out.push(Block::Image(Image {
                    src: format!(
                        "https://substack.com/api/v1/latex/jpeg?expression={}",
                        utf8_percent_encode(expression, NON_ALPHANUMERIC)
                    ),
                    width: 600,
                    height: 140,
                    caption: vec![Span {
                        text: expression.into(),
                        ..Span::default()
                    }],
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
                        .select(&selector("img, .latex-rendered"))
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
                "ul" | "ol" => list(element, 0, out),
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

fn list(element: ElementRef<'_>, depth: u8, out: &mut Vec<Block>) {
    let start = element
        .attr("start")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(1);
    for (index, child) in element
        .child_elements()
        .filter(|child| child.value().name() == "li")
        .enumerate()
    {
        let mut text = Inline::default();
        let mut nested = Vec::new();
        for node in child.children() {
            if let Some(element) = ElementRef::wrap(node)
                .filter(|element| matches!(element.value().name(), "ol" | "ul"))
            {
                nested.push(element);
            } else {
                text.node(node, &Span::default());
            }
        }
        let marker = if element.value().name() == "ol" {
            format!("{}.", start + index)
        } else {
            "•".into()
        };
        out.push(Block::ListItem {
            depth,
            marker,
            spans: text.spans,
        });
        for element in nested {
            list(element, depth.saturating_add(1), out);
        }
    }
}
