use crate::{
    content::{Article, Block, Equation, Image, Span},
    gfx::{INK, SECONDARY, WIDTH},
    text::{Face, Fonts, Style},
};
use hyphenation::{Hyphenator, Language, Load, Standard};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, sync::OnceLock};

pub const SIZES: [u16; 14] = [15, 16, 17, 18, 19, 20, 21, 22, 24, 26, 28, 31, 34, 38];
const PAGE_TOP: i32 = 22;
const PAGE_BOTTOM_INSET: i32 = 24;
pub(crate) const TABLE_PAD_X: i32 = 8;
const TABLE_PAD_Y: i32 = 6;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub block: usize,
    pub byte: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Reading {
    pub size: usize,
    pub bold: u8,
    pub spacing: usize,
    pub margin: usize,
    pub justify: bool,
    pub footer: usize,
    pub serif: bool,
    pub family: Option<String>,
    pub dark: bool,
    pub dark_bold: u8,
    pub light_bold: u8,
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            size: 6,
            bold: 2,
            spacing: 1,
            margin: 1,
            justify: true,
            footer: 0,
            serif: true,
            family: None,
            dark: true,
            dark_bold: 2,
            light_bold: 1,
        }
    }
}

impl Reading {
    pub(crate) fn set_dark(&mut self, dark: bool) {
        self.dark = dark;
        self.bold = if dark {
            self.dark_bold
        } else {
            self.light_bold
        };
    }

    pub fn margin(&self) -> i32 {
        [10, 18, 32][self.margin.min(2)]
    }
    pub fn size(&self) -> u16 {
        SIZES[self.size.min(SIZES.len() - 1)]
    }
    pub fn leading(&self) -> i32 {
        (f32::from(self.size()) * [1.35, 1.48, 1.65][self.spacing.min(2)]).round() as i32
    }

    fn body(&self, span: &Span) -> Style {
        let face = if span.code {
            Face::Mono
        } else {
            match self.family.as_deref() {
                Some("Literata") => {
                    if span.italic {
                        Face::LiterataItalic
                    } else {
                        Face::Literata
                    }
                }
                Some("JetBrains Mono") => Face::Mono,
                Some("Amazon Ember") => Face::Ui,
                Some("Bookerly") => {
                    if span.italic {
                        Face::Italic
                    } else {
                        Face::Serif
                    }
                }
                Some(_) => {
                    if span.italic {
                        Face::CustomItalic
                    } else {
                        Face::Custom
                    }
                }
                None if !self.serif => Face::Ui,
                None if span.italic => Face::Italic,
                None => Face::Serif,
            }
        };
        Style {
            face,
            size: self.size(),
            weight: if span.bold { 700 } else { 400 },
            color: INK,
            thickening: self.bold.min(4),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub text: String,
    pub style: Style,
    pub x: f32,
    pub width: f32,
    pub link: Option<String>,
    pub footnote: Option<u32>,
    pub equation: Option<PlacedEquation>,
}

#[derive(Clone, Debug)]
pub struct PlacedEquation {
    pub src: String,
    pub ascent: i32,
    pub height: i32,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub pieces: Vec<Piece>,
    pub indent: i32,
    pub y: i32,
    pub height: i32,
    pub leading: i32,
    pub top_padding: i32,
    pub quote: bool,
    pub boxed: bool,
}

#[derive(Clone, Debug)]
pub struct TableCell {
    pub width: i32,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug)]
pub enum Item {
    Line(Line),
    Publication {
        y: i32,
        name: String,
    },
    Image {
        y: i32,
        width: i32,
        height: i32,
        image: Image,
    },
    Rule {
        y: i32,
        dots: bool,
    },
    End {
        y: i32,
    },
    CardFrame {
        y: i32,
        height: i32,
        media: bool,
    },
    TableRow {
        y: i32,
        height: i32,
        cells: Vec<TableCell>,
        heading: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Page {
    pub position: Position,
    pub items: Vec<Item>,
    pub words: usize,
}

#[derive(Clone)]
struct Word {
    text: String,
    style: Style,
    link: Option<String>,
    footnote: Option<u32>,
    space: String,
    start: usize,
    equation: Option<Equation>,
}

struct Wrapped {
    line: Line,
    start: usize,
    words: usize,
}

struct TableRow {
    height: i32,
    words: usize,
    cells: Vec<TableCell>,
}

type Table = [Vec<Vec<Span>>];

fn tokens(spans: &[Span], mut style: impl FnMut(&Span) -> Style, preserve: bool) -> VecDeque<Word> {
    let mut words = VecDeque::new();
    let mut offset = 0;
    let mut space = String::new();
    for span in spans {
        let style = style(span);
        if let Some(equation) = span
            .equation
            .as_ref()
            .filter(|equation| equation.width > 0 && equation.height > 0)
        {
            words.push_back(Word {
                text: span.text.clone(),
                style,
                link: None,
                footnote: None,
                space: std::mem::take(&mut space),
                start: offset,
                equation: Some(equation.clone()),
            });
            offset += span.text.len();
            continue;
        }
        let mut start = 0;
        let mut cursor = span.text.char_indices().peekable();
        while let Some((i, c)) = cursor.next() {
            if c.is_whitespace() && c != '\u{a0}' {
                if i > start {
                    words.push_back(Word {
                        text: span.text[start..i].into(),
                        style,
                        link: span.link.clone(),
                        footnote: span.footnote,
                        space: std::mem::take(&mut space),
                        start: offset + start,
                        equation: None,
                    });
                }
                if preserve {
                    space.push(c);
                } else if space.is_empty() {
                    space.push(' ');
                }
                start = cursor.peek().map_or(span.text.len(), |(index, _)| *index);
            }
        }
        if start < span.text.len() {
            words.push_back(Word {
                text: span.text[start..].into(),
                style,
                link: span.link.clone(),
                footnote: span.footnote,
                space: std::mem::take(&mut space),
                start: offset + start,
                equation: None,
            });
        }
        offset += span.text.len();
    }
    words
}

static DICTIONARY: OnceLock<Option<Standard>> = OnceLock::new();

fn equation_scale(equation: &Equation, size: u16, width: f32) -> f32 {
    // Import assets are rasterized at 48 pixels per 12 pt em.
    (f32::from(size) / 48.0).min(width / equation.width.max(1) as f32)
}

fn joined_equation_width(
    fonts: &mut Fonts,
    word: &Word,
    following: &VecDeque<Word>,
    width: f32,
) -> f32 {
    // Keep directly adjoining punctuation with its formula.
    let mut joined = following
        .iter()
        .take_while(|next| next.space.is_empty())
        .peekable();
    if joined.peek().is_none()
        || (word.equation.is_none() && joined.peek().is_some_and(|next| next.equation.is_none()))
    {
        return 0.0;
    }
    joined
        .map(|next| {
            if let Some(equation) = &next.equation {
                equation.width as f32 * equation_scale(equation, next.style.size, width)
            } else {
                fonts.width(&next.text, next.style)
            }
        })
        .sum()
}

fn split_word(
    fonts: &mut Fonts,
    word: &Word,
    available: f32,
    hyphen: bool,
) -> Option<(Word, Word)> {
    let points = if hyphen && word.text.chars().all(char::is_alphabetic) {
        DICTIONARY
            .get_or_init(|| Standard::from_embedded(Language::EnglishUS).ok())
            .as_ref()
            .map(|dict| dict.hyphenate(&word.text).breaks)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut chosen = points
        .into_iter()
        .rev()
        .find(|&index| fonts.width(&format!("{}-", &word.text[..index]), word.style) <= available);
    let append_hyphen = chosen.is_some();
    if !append_hyphen && word.space.is_empty() {
        chosen = word
            .text
            .char_indices()
            .skip(1)
            .map(|(index, _)| index)
            .take_while(|&index| fonts.width(&word.text[..index], word.style) <= available)
            .last();
    }
    let index = chosen?;
    let mut left = word.clone();
    left.text.truncate(index);
    if append_hyphen {
        left.text.push('-');
    }
    let mut right = word.clone();
    right.text = word.text[index..].into();
    right.start += index;
    right.space.clear();
    Some((left, right))
}

fn wrap(
    fonts: &mut Fonts,
    mut words: VecDeque<Word>,
    width: i32,
    leading: i32,
    justify: bool,
    center: bool,
    preserve: bool,
) -> Vec<Wrapped> {
    let width = width.max(1) as f32;
    let mut lines = Vec::new();
    while let Some(first) = words.front() {
        let start = first.start;
        let mut pieces = Vec::new();
        let mut spaces = Vec::new();
        let mut x = 0.0;
        let mut above = 0;
        let mut below = 0;
        while let Some(mut word) = words.pop_front() {
            let gap = if preserve || !pieces.is_empty() {
                fonts.width(&word.space, word.style)
            } else {
                0.0
            };
            let joined = joined_equation_width(fonts, &word, &words, width);
            let equation = word.equation.as_ref().map(|equation| {
                let scale = equation_scale(equation, word.style.size, (width - joined).max(1.0));
                (
                    (equation.width as f32 * scale).max(1.0),
                    PlacedEquation {
                        src: equation.src.clone(),
                        ascent: (equation.baseline as f32 * scale).round() as i32,
                        height: (equation.height as f32 * scale).round().max(1.0) as i32,
                    },
                )
            });
            let mut measured = equation
                .as_ref()
                .map_or_else(|| fonts.width(&word.text, word.style), |(width, _)| *width);
            let reserve = if measured + joined <= width {
                joined
            } else {
                0.0
            };
            if x + gap + measured + reserve > width {
                let available = width - x - gap;
                let can_hyphenate = !preserve
                    && (pieces.is_empty() || (width - x) > spaces.len() as f32 * gap * 0.4);
                let allow_any_split = pieces.is_empty() || !word.space.is_empty();
                if let Some((left, right)) =
                    (equation.is_none() && reserve == 0.0 && allow_any_split)
                        .then(|| {
                            let mut word = word.clone();
                            if pieces.is_empty() {
                                word.space.clear();
                            }
                            split_word(fonts, &word, available, can_hyphenate)
                        })
                        .flatten()
                {
                    word = left;
                    measured = fonts.width(&word.text, word.style);
                    words.push_front(right);
                } else if !pieces.is_empty() {
                    words.push_front(word);
                    break;
                }
            }
            let equation = equation.map(|(_, equation)| equation);
            if let Some(equation) = &equation {
                let baseline = (leading + i32::from(word.style.size)) / 2 - 2;
                above = above.max(equation.ascent - baseline + 2);
                below = below.max(baseline + equation.height - equation.ascent - leading + 2);
            }
            if gap > 0.0 && !pieces.is_empty() {
                spaces.push(pieces.len());
            }
            x += gap;
            pieces.push(Piece {
                text: word.text,
                style: word.style,
                x,
                width: measured,
                link: word.link,
                footnote: word.footnote,
                equation,
            });
            x += measured;
        }
        if center {
            let offset = (width - x).max(0.0) / 2.0;
            for piece in &mut pieces {
                piece.x += offset;
            }
        } else if justify && !words.is_empty() && !spaces.is_empty() {
            let amount = (width - x).max(0.0) / spaces.len() as f32;
            let mut count = 0;
            for (index, piece) in pieces.iter_mut().enumerate() {
                if spaces.get(count) == Some(&index) {
                    count += 1;
                }
                piece.x += count as f32 * amount;
            }
        }
        lines.push(Wrapped {
            words: usize::from(!pieces.is_empty()) + spaces.len(),
            start,
            line: Line {
                pieces,
                y: 0,
                indent: 0,
                height: leading + above + below,
                leading,
                top_padding: above,
                quote: false,
                boxed: false,
            },
        });
    }
    lines
}

struct Builder<'a> {
    fonts: &'a mut Fonts,
    settings: &'a Reading,
    pages: Vec<Page>,
    page: Page,
    y: i32,
    top: i32,
    bottom: i32,
    width: i32,
    pos: Position,
}

impl Builder<'_> {
    fn new_page(&mut self, position: Position) {
        if self.page.items.is_empty() {
            self.page.position = position;
        } else {
            let next = Page {
                position,
                items: Vec::new(),
                words: 0,
            };
            self.pages.push(std::mem::replace(&mut self.page, next));
        }
        self.y = self.top;
    }

    fn room(&mut self, height: i32) {
        if self.y + height > self.bottom {
            self.new_page(self.pos);
        }
    }

    fn lines(&mut self, lines: Vec<Wrapped>, gap: i32, heading: bool) {
        if lines.is_empty() {
            return;
        }
        let leading = lines[0].line.leading;
        let count = lines.len();
        let mut lines = VecDeque::from(lines);
        if self.y != self.top {
            self.y += gap;
        }
        if heading {
            self.room((count as i32 + 2) * leading);
        }
        while !lines.is_empty() {
            let mut remaining = self.bottom - self.y;
            let mut fit = lines
                .iter()
                .take_while(|line| {
                    remaining -= line.line.height;
                    remaining >= 0
                })
                .count();
            if count > 2 && fit < lines.len() && fit > 1 && lines.len() - fit == 1 {
                fit -= 1;
            }
            if fit == 0 || (count > 2 && fit == 1 && lines.len() > 1 && self.y > self.top) {
                self.new_page(Position {
                    byte: lines[0].start,
                    ..self.pos
                });
                continue;
            }
            for _ in 0..fit {
                let Wrapped {
                    mut line, words, ..
                } = lines.pop_front().unwrap();
                line.y = self.y;
                self.y += line.height;
                self.page.words += words;
                self.page.items.push(Item::Line(line));
            }
            if let Some(first) = lines.front() {
                self.new_page(Position {
                    byte: first.start,
                    ..self.pos
                });
            }
        }
    }

    fn block(&mut self, block: &Block) {
        let settings = self.settings;
        match block {
            Block::Paragraph(spans) => {
                let words = tokens(spans, |span| settings.body(span), false);
                let lines = wrap(
                    self.fonts,
                    words,
                    self.width,
                    settings.leading(),
                    settings.justify,
                    false,
                    false,
                );
                self.lines(lines, 14, false);
            }
            Block::Heading(level, spans) => {
                let size = match level {
                    1 | 2 => 23,
                    3 => 20,
                    _ => settings.size(),
                };
                self.ui(spans, size, 700, INK, 30, false, true);
            }
            Block::ListItem {
                depth,
                marker,
                spans,
            } => {
                let indent = (i32::from(*depth).min(6) + 1) * 26;
                let words = tokens(spans, |span| settings.body(span), false);
                let mut lines = wrap(
                    self.fonts,
                    words,
                    self.width - indent,
                    settings.leading(),
                    false,
                    false,
                    false,
                );
                for line in &mut lines {
                    line.line.indent = indent;
                }
                if let Some(first) = lines.first_mut() {
                    let style = settings.body(&Span::default());
                    first.line.pieces.insert(
                        0,
                        Piece {
                            text: marker.clone(),
                            style,
                            x: -23.0,
                            width: 18.0,
                            link: None,
                            footnote: None,
                            equation: None,
                        },
                    );
                }
                self.lines(lines, 6, false);
            }
            Block::Quote(spans) | Block::PullQuote(spans) => {
                let quote = matches!(block, Block::Quote(_));
                let indent = if quote { 20 } else { 0 };
                let words = tokens(
                    spans,
                    |span| {
                        let mut style = settings.body(span);
                        if quote {
                            style.face = Face::Italic;
                        } else {
                            style.size = 25;
                        }
                        style
                    },
                    false,
                );
                let mut lines = wrap(
                    self.fonts,
                    words,
                    self.width - indent,
                    if quote { settings.leading() } else { 34 },
                    false,
                    !quote,
                    false,
                );
                for line in &mut lines {
                    line.line.indent = indent;
                    line.line.quote = quote;
                }
                if !quote {
                    self.rule(false, 20);
                    self.lines(lines, 12, false);
                    self.rule(false, 12);
                } else {
                    self.lines(lines, 18, false);
                }
            }
            Block::Image(image) => self.image(image),
            Block::Code(code) => {
                let mut lines = Vec::new();
                let mut offset = 0;
                for line in code.split('\n') {
                    let spans = [Span {
                        text: line.replace('\t', "    "),
                        code: true,
                        ..Span::default()
                    }];
                    let words = tokens(
                        &spans,
                        |_| Style {
                            face: Face::Mono,
                            size: 15,
                            color: INK,
                            weight: 400,
                            thickening: 0,
                        },
                        true,
                    );
                    let mut wrapped =
                        wrap(self.fonts, words, self.width - 28, 22, false, false, true);
                    if wrapped.is_empty() {
                        wrapped.push(Wrapped {
                            start: 0,
                            words: 0,
                            line: Line {
                                pieces: Vec::new(),
                                indent: 14,
                                y: 0,
                                height: 22,
                                leading: 22,
                                top_padding: 0,
                                quote: false,
                                boxed: true,
                            },
                        });
                    }
                    for line in &mut wrapped {
                        line.start += offset;
                        line.line.indent = 14;
                        line.line.boxed = true;
                    }
                    lines.extend(wrapped);
                    offset += line.len() + 1;
                }
                self.lines(lines, 16, false);
            }
            Block::Rule => self.rule(true, 14),
            Block::Card(card) => {
                let title = Span {
                    text: card.name.clone(),
                    ..Span::default()
                };
                let details = [plain(&card.detail)];
                let body = [plain(&card.text)];
                let indent = if card.media { 74 } else { 16 };
                let available = self.width - indent - 16;
                let mut lines = Vec::new();
                for (spans, style) in [
                    (&[title][..], Style::ui(16, 700, INK)),
                    (&details[..], Style::ui(15, 400, SECONDARY)),
                    (
                        &body[..],
                        Style::ui(16, 400, if card.media { SECONDARY } else { INK }),
                    ),
                ] {
                    lines.extend(wrap(
                        self.fonts,
                        tokens(spans, |_| style, false),
                        available,
                        23,
                        false,
                        false,
                        false,
                    ));
                }
                let height = (lines.len() as i32 * 23 + 22).max(if card.media { 72 } else { 44 });
                if height + 18 <= self.bottom - self.top {
                    self.room(height + 18);
                    if self.y > self.top {
                        self.y += 18;
                    }
                    self.page.items.push(Item::CardFrame {
                        y: self.y,
                        height,
                        media: card.media,
                    });
                    self.y += 10;
                    for line in &mut lines {
                        line.line.indent = indent;
                        for piece in &mut line.line.pieces {
                            piece.link = card.url.clone();
                        }
                    }
                    self.lines(lines, 0, false);
                    self.y += 12;
                } else {
                    self.lines(lines, 18, false);
                }
            }
            Block::Table(rows) => self.table(rows, 0),
            Block::Paywall => {
                self.room(120);
                self.rule(false, 24);
                self.ui(
                    &[plain("This post is for paid subscribers")],
                    20,
                    700,
                    INK,
                    16,
                    true,
                    true,
                );
                self.ui(
                    &[plain(
                        "You are reading the free preview. Subscribe to read the full post.",
                    )],
                    17,
                    400,
                    SECONDARY,
                    6,
                    true,
                    false,
                );
            }
        }
    }

    fn table(&mut self, rows: &Table, start: usize) {
        let Some(headers) = rows.first() else { return };
        let mut offsets = Vec::with_capacity(rows.len());
        let mut offset = 0;
        for (index, row) in rows.iter().enumerate() {
            offsets.push(offset);
            for (col, cell) in row.iter().enumerate() {
                let header = (index != 0).then(|| headers.get(col)).flatten();
                offset += table_cell_bytes(header.map(Vec::as_slice), cell);
            }
            offset += 1;
        }
        let first = offsets.partition_point(|&offset| offset <= start) - 1;
        let Some(mut layout) = self.table_grid(rows).map(Vec::into_iter) else {
            self.table_cards(rows, &offsets, first, start);
            return;
        };
        let header = layout.next().unwrap();
        let mut body = layout.enumerate().skip(first.saturating_sub(1)).peekable();
        let gap = if self.y == self.top { 0 } else { 14 };
        let first_height = body.peek().map_or(0, |(_, row)| row.height);
        if self.y + gap + header.height + first_height + 1 > self.bottom {
            self.new_page(Position {
                byte: offsets[first],
                ..self.pos
            });
        } else {
            self.y += gap;
        }
        self.table_row(&header, true, first == 0);
        for (index, row) in body {
            if self.y + row.height + 1 > self.bottom {
                self.new_page(Position {
                    byte: offsets[index + 1],
                    ..self.pos
                });
                self.table_row(&header, true, false);
            }
            self.table_row(&row, false, true);
        }
    }

    fn table_grid(&mut self, rows: &Table) -> Option<Vec<TableRow>> {
        let cols = rows.iter().map(Vec::len).max()?;
        let size = self.settings.size() - self.settings.size() / 10;
        if !(1..=4).contains(&cols) {
            return None;
        }
        let leading = self.settings.leading() - i32::from(self.settings.size() - size);
        let style = |span: &Span, header: bool| {
            let mut style = self.settings.body(span);
            style.size = size;
            if header {
                style.weight = 700;
            }
            style
        };
        let inset = 2 * TABLE_PAD_X;
        let mut natural = vec![inset + 1; cols];
        let all_words: Vec<Vec<_>> = rows
            .iter()
            .enumerate()
            .map(|(row_index, row)| {
                row.iter()
                    .enumerate()
                    .map(|(col, cell)| {
                        let words = tokens(cell, |span| style(span, row_index == 0), false);
                        let width: f32 = words
                            .iter()
                            .map(|word| {
                                let text_width = word.equation.as_ref().map_or_else(
                                    || self.fonts.width(&word.text, word.style),
                                    |equation| equation.width as f32 * f32::from(size) / 48.0,
                                );
                                self.fonts.width(&word.space, word.style) + text_width
                            })
                            .sum();
                        natural[col] = natural[col].max(width.ceil() as i32 + inset);
                        words
                    })
                    .collect()
            })
            .collect();
        let em = i32::from(size);
        let minimum = 3 * em + inset;
        let mut widths: Vec<_> = natural.iter().map(|&width| width.min(minimum)).collect();
        let mut extra = self.width - widths.iter().sum::<i32>();
        if extra < 0 {
            return None;
        }
        // Keep short labels, names, and numbers on one line when there is room.
        for (width, &want) in widths.iter_mut().zip(&natural) {
            if want <= 5 * em + inset && want - *width <= extra {
                extra -= want - *width;
                *width = want;
            }
        }
        let weights: Vec<_> = natural
            .iter()
            .zip(&widths)
            .map(|(want, min)| i64::from((want - min).max(1)))
            .collect();
        let total = weights.iter().sum::<i64>();
        let extra = i64::from(extra);
        let mut weight_so_far = 0;
        for (width, weight) in widths.iter_mut().zip(weights) {
            let before = extra * weight_so_far / total;
            weight_so_far += weight;
            *width += (extra * weight_so_far / total - before) as i32;
        }
        let layout: Vec<_> = all_words
            .into_iter()
            .map(|row| {
                let mut words_by_cell = row.into_iter();
                let mut height = leading + 2 * TABLE_PAD_Y;
                let mut count = 0;
                let cells = widths
                    .iter()
                    .map(|&width| {
                        let mut y = TABLE_PAD_Y;
                        let lines = wrap(
                            self.fonts,
                            words_by_cell.next().unwrap_or_default(),
                            width - inset,
                            leading,
                            false,
                            false,
                            false,
                        )
                        .into_iter()
                        .map(
                            |Wrapped {
                                 mut line, words, ..
                             }| {
                                line.y = y;
                                y += line.height;
                                count += words;
                                line
                            },
                        )
                        .collect();
                        height = height.max(y + TABLE_PAD_Y);
                        TableCell { width, lines }
                    })
                    .collect();
                TableRow {
                    height,
                    words: count,
                    cells,
                }
            })
            .collect();
        let tallest_body = layout
            .iter()
            .skip(1)
            .map(|row| row.height)
            .max()
            .unwrap_or(0);
        (layout[0].height + tallest_body < self.bottom - self.top).then_some(layout)
    }

    fn table_row(&mut self, row: &TableRow, heading: bool, count_words: bool) {
        self.page.items.push(Item::TableRow {
            y: self.y,
            height: row.height,
            cells: row.cells.clone(),
            heading,
        });
        self.y += row.height;
        if count_words {
            self.page.words += row.words;
        }
    }

    fn table_cards(&mut self, rows: &Table, offsets: &[usize], first: usize, start: usize) {
        for (index, (row, &offset)) in rows
            .iter()
            .zip(offsets)
            .enumerate()
            .skip(first.max(usize::from(rows.len() > 1)))
        {
            let mut cell_start = offset;
            let mut first_cell = true;
            for (column, cell) in row.iter().enumerate() {
                let header = (index != 0)
                    .then(|| rows[0].get(column))
                    .flatten()
                    .map(Vec::as_slice);
                let end = cell_start + table_cell_bytes(header, cell);
                if end > start {
                    let mut spans = header.unwrap_or_default().to_vec();
                    for span in &mut spans {
                        span.bold = true;
                    }
                    if !spans.is_empty() {
                        spans.push(plain(": "));
                    }
                    spans.extend_from_slice(cell);
                    let settings = self.settings;
                    let mut lines = wrap(
                        self.fonts,
                        tokens(&spans, |span| settings.body(span), false),
                        self.width,
                        settings.leading(),
                        false,
                        false,
                        false,
                    );
                    for line in &mut lines {
                        line.start += cell_start;
                    }
                    let skip = lines
                        .partition_point(|line| line.start <= start)
                        .saturating_sub(1);
                    if first_cell {
                        self.pos.byte = cell_start;
                        self.rule(false, 10);
                        first_cell = false;
                    }
                    self.lines(lines.split_off(skip), 3, false);
                }
                cell_start = end;
            }
        }
    }

    fn ui(
        &mut self,
        spans: &[Span],
        size: u16,
        weight: u16,
        color: u8,
        gap: i32,
        center: bool,
        heading: bool,
    ) {
        let words = tokens(spans, |_| Style::ui(size, weight, color), false);
        let lines = wrap(
            self.fonts,
            words,
            self.width,
            i32::from(size) + 7,
            false,
            center,
            false,
        );
        self.lines(lines, gap, heading);
    }

    fn rule(&mut self, dots: bool, gap: i32) {
        self.room(gap + 25);
        self.y += gap;
        self.page.items.push(Item::Rule { y: self.y, dots });
        self.y += if dots { 30 } else { 2 };
    }

    fn image(&mut self, image: &Image) {
        let max_height = (self.bottom - self.top) * 3 / 5;
        let (width, height) =
            if image.math && (image.src.starts_with("local:") || image.src.starts_with("math")) {
                if image.width == 0 || image.height == 0 {
                    (self.width, 48)
                } else {
                    let scale = (f32::from(self.settings.size()) / 22.0)
                        .min(self.width as f32 / image.width.max(1) as f32)
                        .min(max_height as f32 / image.height.max(1) as f32);
                    (
                        (image.width as f32 * scale).round().max(1.0) as i32,
                        (image.height as f32 * scale).round().max(1.0) as i32,
                    )
                }
            } else {
                let height = ((self.width as u64 * u64::from(image.height))
                    / u64::from(image.width.max(1)))
                .clamp(48, max_height as u64) as i32;
                (self.width, height)
            };
        let words = tokens(&image.caption, |_| Style::ui(15, 400, SECONDARY), false);
        let mut caption = wrap(self.fonts, words, self.width, 21, false, true, false);
        caption.truncate(4);
        self.room(height + 26 + caption.len() as i32 * 21);
        if self.y > self.top {
            self.y += 18;
        }
        self.page.items.push(Item::Image {
            y: self.y,
            width,
            height,
            image: image.clone(),
        });
        self.y += height;
        self.lines(caption, 8, false);
    }
}

fn plain(text: &str) -> Span {
    Span {
        text: text.to_owned(),
        ..Span::default()
    }
}

fn table_cell_bytes(header: Option<&[Span]>, cell: &[Span]) -> usize {
    let label = header.filter(|spans| !spans.is_empty());
    1 + usize::from(label.is_some()) * 2
        + label
            .unwrap_or_default()
            .iter()
            .chain(cell)
            .map(|span| span.text.len())
            .sum::<usize>()
}

pub fn paginate(
    article: &Article,
    fonts: &mut Fonts,
    settings: &Reading,
    logical_height: i32,
) -> Vec<Page> {
    if let Some(family) = settings.family.as_deref()
        && !matches!(
            family,
            "Bookerly" | "Amazon Ember" | "Literata" | "JetBrains Mono"
        )
    {
        fonts.select_family(family);
    }
    let position = Position::default();
    let mut builder = Builder {
        fonts,
        settings,
        pages: Vec::new(),
        page: Page {
            position,
            items: Vec::new(),
            words: 0,
        },
        y: PAGE_TOP,
        top: PAGE_TOP,
        bottom: logical_height - PAGE_BOTTOM_INSET,
        width: WIDTH - 2 * settings.margin(),
        pos: position,
    };
    if !article.title.is_empty() {
        builder.page.items.push(Item::Publication {
            y: builder.y,
            name: article.publication.clone(),
        });
        builder.y += 26;
        builder.ui(&[plain(&article.title)], 33, 700, INK, 18, false, false);
        builder.ui(
            &[plain(&article.subtitle)],
            19,
            400,
            SECONDARY,
            10,
            false,
            false,
        );
        let minutes = article.words.div_ceil(230).max(1);
        let date = article.date.split('T').next().unwrap_or(&article.date);
        let byline = [
            article.author.as_str(),
            date,
            &format!("{minutes} min read"),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        builder.ui(&[plain(&byline)], 15, 400, SECONDARY, 18, false, false);
        builder.rule(false, 20);
        if let Some(cover) = &article.cover {
            builder.image(cover);
        }
    }
    for (index, block) in article.blocks.iter().enumerate() {
        builder.pos = Position {
            block: index,
            byte: 0,
        };
        builder.block(block);
    }
    if !matches!(article.blocks.last(), Some(Block::Paywall)) && !article.title.is_empty() {
        builder.pos = Position {
            block: article.blocks.len(),
            byte: 0,
        };
        builder.room(264);
        builder.page.items.push(Item::End { y: builder.y + 40 });
    }
    builder.pages.push(builder.page);
    builder.pages
}

pub fn preview_from(
    article: &Article,
    fonts: &mut Fonts,
    settings: &Reading,
    logical_height: i32,
    position: Position,
) -> Option<Page> {
    if position == Position::default() {
        return None;
    }
    let mut builder = Builder {
        fonts,
        settings,
        pages: Vec::new(),
        page: Page {
            position,
            items: Vec::new(),
            words: 0,
        },
        y: PAGE_TOP,
        top: PAGE_TOP,
        bottom: logical_height - PAGE_BOTTOM_INSET,
        width: WIDTH - 2 * settings.margin(),
        pos: position,
    };
    for (index, block) in article.blocks.iter().enumerate().skip(position.block) {
        builder.pos = Position {
            block: index,
            byte: 0,
        };
        if index == position.block && position.byte > 0 {
            if let Block::Table(rows) = block {
                builder.table(rows, position.byte);
            } else {
                let block = trim_block(block, position.byte);
                builder.block(&block);
            }
        } else {
            builder.block(block);
        }
        if !builder.pages.is_empty() || builder.y >= builder.bottom - settings.leading() {
            break;
        }
    }
    Some(builder.pages.into_iter().next().unwrap_or(builder.page))
}

fn trim_block(block: &Block, mut bytes: usize) -> Block {
    let spans = |source: &[Span], bytes: &mut usize| {
        source
            .iter()
            .filter_map(|span| {
                if *bytes >= span.text.len() {
                    *bytes -= span.text.len();
                    return None;
                }
                let mut copy = span.clone();
                let at = copy.text.floor_char_boundary(std::mem::take(bytes));
                copy.text = copy.text[at..].to_owned();
                Some(copy)
            })
            .collect()
    };
    match block {
        Block::Paragraph(parts) => Block::Paragraph(spans(parts, &mut bytes)),
        Block::Heading(level, parts) => Block::Heading(*level, spans(parts, &mut bytes)),
        Block::ListItem {
            depth,
            marker,
            spans: parts,
        } => Block::ListItem {
            depth: *depth,
            marker: if bytes == 0 {
                marker.clone()
            } else {
                String::new()
            },
            spans: spans(parts, &mut bytes),
        },
        Block::Quote(parts) => Block::Quote(spans(parts, &mut bytes)),
        Block::PullQuote(parts) => Block::PullQuote(spans(parts, &mut bytes)),
        Block::Code(text) => {
            Block::Code(text[text.floor_char_boundary(bytes.min(text.len()))..].into())
        }
        _ => block.clone(),
    }
}

pub fn page_containing(pages: &[Page], position: Position) -> usize {
    pages
        .partition_point(|page| page.position <= position)
        .saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_equation_wraps_with_its_punctuation_and_gets_extra_height() {
        let style = Style::ui(24, 400, INK);
        let mut fonts = Fonts::default();
        let width = (fonts.width("Before ", style) + 120.0).ceil() as i32;
        let spans = [
            plain("Before "),
            Span {
                equation: Some(Equation {
                    src: "local:test.png".into(),
                    width: 240,
                    height: 100,
                    baseline: 60,
                }),
                ..plain("x/y")
            },
            plain("?"),
        ];
        let lines = wrap(
            &mut fonts,
            tokens(&spans, |_| style, false),
            width,
            32,
            false,
            false,
            false,
        );
        assert_eq!(lines.len(), 2);
        let [formula, punctuation] = &lines[1].line.pieces[..] else {
            panic!("The formula and question mark should share a line");
        };
        assert!(formula.equation.is_some());
        assert_eq!(punctuation.text, "?");
        assert!(lines[1].line.height >= 50);
    }
}
