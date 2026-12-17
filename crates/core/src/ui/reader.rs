pub use super::photo::Photo;
use super::{Graphics, components::Painter, photo};
use crate::{
    content::{Article, Block},
    gfx::{BG, Bitmap, FILL, Frame, INK, LINE, Rect, SECONDARY, WIDTH},
    paginate::{self, Item, Line, Page, Piece, Position, Reading, SIZES, TABLE_PAD_X},
    text::Style,
};
use qrcode::{Color, QrCode};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Aa {
    #[default]
    Text,
    Layout,
    Light,
}

#[derive(Clone, Debug, Default)]
pub enum Overlay {
    #[default]
    None,
    Bars {
        origin: usize,
    },
    Appearance(Aa),
    Fonts(usize),
    Footnote {
        id: u32,
        page: usize,
    },
    Link(String),
    Photo(Photo),
    Menu,
    Define(Lookup),
}

/// A word the reader pressed and held, with its dictionary entry.
#[derive(Clone, Debug)]
pub struct Lookup {
    pub word: String,
    /// Where the word sits on the page. Two rectangles when a line break splits it.
    pub marks: Vec<Rect>,
    /// The entry, laid out as article blocks.
    pub blocks: Vec<Block>,
    pub page: usize,
}

/// What `word_at` found under a finger.
pub struct Pressed {
    /// The whole word, joined back together if a line break hyphenated it.
    pub text: String,
    /// Only the part that was touched, in case the join was a wrong guess.
    pub part: String,
    pub marks: Vec<Rect>,
    /// The word may be capitalized only because it begins a sentence.
    pub starts_sentence: bool,
    /// The touched side of a dash or slash, when the text has one, with its
    /// own marks. "work—and" is two words, but "and/or" is one.
    pub side: Option<(String, Vec<Rect>)>,
}

/// Marks that separate words without a space around them.
const JOINTS: [char; 4] = ['\u{2014}', '\u{2013}', '\u{2026}', '/'];

/// The stretch of `piece` between joints that `x` falls on, as a byte range.
fn side_at(
    piece: &Piece,
    start: f32,
    x: f32,
    fonts: &mut crate::text::Fonts,
) -> Option<std::ops::Range<usize>> {
    if !piece.text.contains(JOINTS) {
        return None;
    }
    let mut from = 0;
    let mut best: Option<(f32, std::ops::Range<usize>)> = None;
    for (at, joint) in piece
        .text
        .match_indices(JOINTS)
        .map(|(at, joint)| (at, joint.len()))
        .chain([(piece.text.len(), 0)])
    {
        let range = from..at;
        from = at + joint;
        if !piece.text[range.clone()].chars().any(char::is_alphabetic) {
            continue;
        }
        let left = start + fonts.width(&piece.text[..range.start], piece.style);
        let right = left + fonts.width(&piece.text[range.clone()], piece.style);
        let distance = (left - x).max(x - right).max(0.0);
        if best.as_ref().is_none_or(|(nearest, _)| distance < *nearest) {
            best = Some((distance, range));
        }
    }
    best.map(|(_, range)| range)
}

/// The word of body text at a point on the current page.
pub fn word_at(reader: &Reader, x: i32, y: i32, fonts: &mut crate::text::Fonts) -> Option<Pressed> {
    let margin = reader.settings.margin();
    let displayed = reader
        .preview
        .as_ref()
        .unwrap_or(&reader.pages[reader.page]);
    // Each line of text with the x its pieces are measured from and its y offset.
    let mut lines: Vec<(&Line, i32, i32)> = Vec::new();
    for item in &displayed.items {
        match item {
            Item::Line(line) => lines.push((line, margin, 0)),
            Item::TableRow { y, cells, .. } => {
                let mut left = margin;
                for cell in cells {
                    lines.extend(cell.lines.iter().map(|line| (line, left + TABLE_PAD_X, *y)));
                    left += cell.width;
                }
            }
            _ => {}
        }
    }
    // List markers sit left of the text at a negative x; they are not words.
    let is_word = |piece: &Piece| {
        piece.footnote.is_none()
            && piece.equation.is_none()
            && piece.x >= 0.0
            && piece.text.chars().any(char::is_alphabetic)
    };
    let mark = |line: &Line, left: i32, offset: i32, piece: &Piece| {
        let size = i32::from(piece.style.size);
        let baseline = line.y + offset + line.top_padding + (line.leading + size) / 2 - 2;
        let x = (left + line.indent) as f32 + piece.x;
        Rect::new(
            x.floor() as i32 - 2,
            baseline - size + 1,
            piece.width.ceil() as i32 + 4,
            size + size / 3 + 1,
        )
    };
    let broken = |piece: &Piece| piece.text.len() > 1 && piece.text.ends_with('-');
    for (index, (line, left, offset)) in lines.iter().enumerate() {
        let top = line.y + offset;
        if !(top..top + line.height).contains(&y) {
            continue;
        }
        for (at, piece) in line.pieces.iter().enumerate() {
            let start = (left + line.indent) as f32 + piece.x;
            let inside = (start - 4.0..=start + piece.width + 4.0).contains(&(x as f32));
            if !inside || !is_word(piece) {
                continue;
            }
            let mut text = piece.text.clone();
            let mut marks = vec![mark(line, *left, *offset, piece)];
            let side = side_at(piece, start, x as f32, fonts).map(|range| {
                let mut rect = marks[0];
                rect.x = (start + fonts.width(&piece.text[..range.start], piece.style)).floor()
                    as i32
                    - 2;
                rect.w = fonts.width(&piece.text[range.clone()], piece.style).ceil() as i32 + 4;
                (piece.text[range].to_owned(), vec![rect])
            });
            let mut before = at.checked_sub(1).map(|at| &line.pieces[at]);
            let above = index.checked_sub(1).map(|index| &lines[index]);
            if at == 0 {
                before = above.and_then(|(line, ..)| line.pieces.last());
            }
            if at + 1 == line.pieces.len()
                && broken(piece)
                && let Some((next, next_left, next_offset)) = lines.get(index + 1)
                && let Some(rest) = next.pieces.first().filter(|rest| is_word(rest))
            {
                text.pop();
                text.push_str(&rest.text);
                marks.push(mark(next, *next_left, *next_offset, rest));
            } else if at == 0
                && let Some((previous, previous_left, previous_offset)) = above
                && let Some(head) = previous
                    .pieces
                    .last()
                    .filter(|head| is_word(head) && broken(head))
            {
                text = format!("{}{text}", &head.text[..head.text.len() - 1]);
                marks.insert(0, mark(previous, *previous_left, *previous_offset, head));
                before = previous
                    .pieces
                    .len()
                    .checked_sub(2)
                    .map(|at| &previous.pieces[at]);
            }
            let starts_sentence = before.is_none_or(|piece| {
                piece
                    .text
                    .trim_end_matches(['"', '\u{201d}', '\'', '\u{2019}', ')'])
                    .ends_with(['.', '!', '?', ':'])
            });
            return Some(Pressed {
                text,
                part: piece.text.clone(),
                marks,
                starts_sentence,
                side,
            });
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Back,
    Next,
    Previous,
    Bars,
    KindleSettings,
    Appearance(Aa),
    Close,
    Page(usize),
    Scrub,
    Font(String),
    FontList(usize),
    Size(usize),
    Bold(u8),
    Theme(bool),
    Spacing(usize),
    Margin(usize),
    Justify(bool),
    Footer(usize),
    Brightness(u8),
    Warmth(u8),
    Footnote(u32),
    Link(String),
    External(String),
    Image(String),
    PhotoZoom,
    Ignore,
    Menu,
    Save,
    Like,
    Comments,
    Download,
    ServerJump,
}

#[derive(Default)]
pub struct Layout {
    pub hits: Vec<(Rect, Action)>,
}

impl Layout {
    pub fn at(&self, x: i32, y: i32) -> Option<&Action> {
        self.hit_at(x, y).map(|(_, action)| action)
    }

    pub(crate) fn hit_at(&self, x: i32, y: i32) -> Option<&(Rect, Action)> {
        let exact = self.hits.iter().rev().find(|(rect, _)| rect.contains(x, y));
        if exact.is_some_and(|(_, action)| {
            !matches!(action, Action::Next | Action::Previous | Action::Bars)
        }) {
            return exact;
        }
        // The mark stays small on the page, but its touch target is as large
        // as a button. Exact links and controls still get first choice.
        self.hits
            .iter()
            .filter(|(rect, action)| {
                if !matches!(action, Action::Footnote(_)) {
                    return false;
                }
                let w = rect.w.max(52);
                let h = rect.h.max(52);
                Rect::new(rect.x - (w - rect.w) / 2, rect.y - (h - rect.h) / 2, w, h).contains(x, y)
            })
            .min_by_key(|(rect, _)| {
                let dx = x - (rect.x + rect.w / 2);
                let dy = y - (rect.y + rect.h / 2);
                dx * dx + dy * dy
            })
            .or(exact)
    }

    fn add(&mut self, rect: Rect, action: Action) {
        self.hits.push((rect, action));
    }
}

pub struct Reader {
    pub article: Article,
    pub settings: Reading,
    pub kindle_quick_settings: bool,
    pub overlay: Overlay,
    pub page: usize,
    pub pages: Vec<Page>,
    pub light: u8,
    pub warmth: u8,
    pub wpm: u32,
    pub saved: bool,
    pub liked: bool,
    pub scrub_preview: Option<usize>,
    pub server_progress: Option<f32>,
    pub preview: Option<Page>,
    pub next_item: Option<crate::model::ListItem>,
}

impl Reader {
    pub fn new(
        article: Article,
        settings: Reading,
        position: Position,
        gfx: &mut Graphics,
        height: i32,
    ) -> Self {
        let pages = paginate::paginate(&article, &mut gfx.fonts, &settings, height);
        let page = paginate::page_containing(&pages, position);
        Self {
            article,
            settings,
            kindle_quick_settings: false,
            overlay: Overlay::None,
            page,
            pages,
            light: 12,
            warmth: 4,
            wpm: 230,
            saved: false,
            liked: false,
            scrub_preview: None,
            server_progress: None,
            preview: None,
            next_item: None,
        }
    }

    pub fn position(&self) -> Position {
        self.pages[self.page].position
    }

    pub fn reflow(&mut self, gfx: &mut Graphics, height: i32, position: Position) {
        self.preview = None;
        self.pages = paginate::paginate(&self.article, &mut gfx.fonts, &self.settings, height);
        self.page = paginate::page_containing(&self.pages, position);
    }

    pub fn progress(&self) -> f32 {
        self.progress_at(self.page)
    }

    pub fn jump_to_server(&mut self) {
        if let Some(fraction) = self.server_progress.take() {
            self.page = self
                .pages
                .iter()
                .enumerate()
                .map(|(page, _)| page)
                .find(|&page| self.progress_at(page) >= fraction)
                .unwrap_or(self.pages.len() - 1);
        }
    }

    fn progress_at(&self, page: usize) -> f32 {
        if page + 1 >= self.pages.len() {
            return 1.0;
        }
        let counts = |block: &Block| -> usize {
            match block {
                Block::Paragraph(spans)
                | Block::Heading(_, spans)
                | Block::ListItem { spans, .. }
                | Block::Quote(spans)
                | Block::PullQuote(spans) => spans.iter().map(|span| span.text.len()).sum(),
                Block::Code(text) => text.len(),
                _ => 0,
            }
        };
        let position = self.pages[page].position;
        let total = self.article.blocks.iter().map(counts).sum::<usize>();
        let before = self
            .article
            .blocks
            .iter()
            .take(position.block)
            .map(counts)
            .sum::<usize>()
            + position.byte;
        if total > 0 {
            (before as f32 / total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub fn minutes_left(&self) -> u32 {
        let remaining = self.pages[self.page..]
            .iter()
            .map(|page| page.words)
            .sum::<usize>() as u32;
        remaining.div_ceil(self.wpm.max(1)).max(1)
    }

    pub fn change_setting(
        &mut self,
        action: &Action,
        gfx: &mut Graphics,
        height: i32,
        position: Position,
    ) {
        match action {
            Action::Font(value) => self.settings.family = Some(value.clone()),
            Action::Size(value) => self.settings.size = (*value).min(SIZES.len() - 1),
            Action::Bold(value) => {
                self.settings.bold = (*value).min(4);
                if self.settings.dark {
                    self.settings.dark_bold = self.settings.bold;
                } else {
                    self.settings.light_bold = self.settings.bold;
                }
            }
            Action::Theme(value) => self.settings.set_dark(*value),
            Action::Spacing(value) => self.settings.spacing = (*value).min(2),
            Action::Margin(value) => self.settings.margin = (*value).min(2),
            Action::Justify(value) => self.settings.justify = *value,
            Action::Footer(value) => self.settings.footer = (*value).min(2),
            Action::Brightness(value) => {
                self.light = (*value).min(24);
                return;
            }
            Action::Warmth(value) => {
                self.warmth = (*value).min(24);
                return;
            }
            _ => return,
        }
        self.reflow(gfx, height, position);
        self.preview = paginate::preview_from(
            &self.article,
            &mut gfx.fonts,
            &self.settings,
            height,
            position,
        );
    }
}

pub fn render(
    frame: &mut Frame,
    gfx: &mut Graphics,
    reader: &Reader,
    images: &HashMap<String, Bitmap>,
) -> Layout {
    render_page(frame, gfx, reader, images, true)
}

pub(crate) fn render_page(
    frame: &mut Frame,
    gfx: &mut Graphics,
    reader: &Reader,
    images: &HashMap<String, Bitmap>,
    footer: bool,
) -> Layout {
    let mut painter = Painter { frame, gfx };
    let mut layout = Layout::default();
    let margin = reader.settings.margin();
    let width = WIDTH - 2 * margin;
    let height = painter.frame.logical_height();
    if let Overlay::Photo(photo) = &reader.overlay {
        return photo_view(&mut painter, photo, images, height);
    }
    layout.add(Rect::new(0, 0, WIDTH, height * 15 / 100), Action::Bars);
    layout.add(
        Rect::new(0, height * 15 / 100, WIDTH / 4, height),
        Action::Previous,
    );
    layout.add(
        Rect::new(WIDTH / 4, height * 15 / 100, WIDTH * 3 / 4, height),
        Action::Next,
    );
    if reader.kindle_quick_settings {
        layout.add(Rect::new(WIDTH - 52, 0, 52, 45), Action::KindleSettings);
    }
    let displayed = reader
        .preview
        .as_ref()
        .unwrap_or(&reader.pages[reader.page]);
    for item in &displayed.items {
        match item {
            Item::Line(line) => {
                draw_line(&mut painter, &mut layout, line, margin, width, 0, images)
            }
            Item::Publication { y, name } => {
                let mark = name.chars().next().unwrap_or(' ').to_string();
                let box_rect = Rect::new(margin, *y, 26, 26);
                painter.frame.rounded(box_rect, 4, INK);
                painter.center(box_rect, &mark, 15, 700, BG);
                painter.uppercase(margin + 36, *y + 5, name);
            }
            Item::Image {
                y,
                width: image_width,
                height,
                image,
            } => {
                let rect = Rect::new(
                    margin + (width - image_width) / 2,
                    *y,
                    *image_width,
                    *height,
                );
                if let Some(bitmap) = images.get(&image.src) {
                    let dest = photo::fitted(rect, bitmap);
                    photo::draw(painter.frame, dest, bitmap, image.math);
                    layout.add(dest, Action::Image(image.src.clone()));
                } else if let Some((_, tex)) = crate::content::parse_math_src(&image.src) {
                    painter.label_fit(
                        rect.x,
                        rect.y + (rect.h - 18).max(0) / 2,
                        &tex,
                        rect.w,
                        Style::ui(16, 400, SECONDARY),
                    );
                } else {
                    painter.frame.outline(rect, 0, 1, LINE, BG);
                }
            }
            Item::Rule { y, dots } => {
                if *dots {
                    painter.center(
                        Rect::new(margin, *y - 6, width, 28),
                        "•  •  •",
                        16,
                        400,
                        SECONDARY,
                    );
                } else {
                    painter.frame.rect(Rect::new(margin, *y, width, 2), INK);
                }
            }
            Item::CardFrame { y, height, media } => {
                painter
                    .frame
                    .outline(Rect::new(margin, *y, width, *height), 8, 1, INK, BG);
                if *media {
                    let icon = Rect::new(margin + 12, *y + (*height - 46) / 2, 46, 46);
                    painter.frame.outline(icon, 23, 2, INK, BG);
                    painter.icon(icon.x + 10, icon.y + 10, "play", 26, INK);
                }
            }
            Item::TableRow {
                y,
                height,
                cells,
                heading,
            } => {
                let mut x = margin;
                for cell in cells {
                    painter.frame.outline(
                        Rect::new(x, *y, cell.width + 1, height + 1),
                        0,
                        1,
                        LINE,
                        if *heading { FILL } else { BG },
                    );
                    painter.frame.set_clip(Some(Rect::new(
                        x + 1,
                        y + 1,
                        cell.width - 1,
                        height - 1,
                    )));
                    for line in &cell.lines {
                        draw_line(
                            &mut painter,
                            &mut layout,
                            line,
                            x + TABLE_PAD_X,
                            cell.width - 2 * TABLE_PAD_X,
                            *y,
                            images,
                        );
                    }
                    painter.frame.set_clip(None);
                    x += cell.width;
                }
            }
            Item::End { y } => {
                painter.center(
                    Rect::new(margin, *y, width, 20),
                    "•  •  •",
                    16,
                    400,
                    SECONDARY,
                );
                for (index, (label, action)) in [
                    (if reader.liked { "Liked" } else { "Like" }, Action::Like),
                    (if reader.saved { "Saved" } else { "Save" }, Action::Save),
                    ("Comments", Action::Comments),
                ]
                .into_iter()
                .enumerate()
                {
                    if reader.article.is_local() {
                        break;
                    }
                    let w = (width - 24) / 3;
                    let rect = Rect::new(margin + index as i32 * (w + 12), *y + 42, w, 48);
                    painter.button(rect, label, index == 2);
                    layout.add(rect, action);
                }
                if let Some(next) = &reader.next_item {
                    let top = y + 118;
                    painter.rule(margin, top, width);
                    painter.uppercase(margin, top + 13, "Next in this list");
                    painter.label_fit(
                        margin,
                        top + 33,
                        &next.title,
                        width,
                        Style::ui(20, 700, INK),
                    );
                    painter.label_fit(
                        margin,
                        top + 61,
                        &format!(
                            "{} · {} min read",
                            next.publication,
                            next.minutes(reader.wpm, false)
                        ),
                        width,
                        Style::ui(15, 400, SECONDARY),
                    );
                    layout.add(Rect::new(margin, top, width, 96), Action::Next);
                }
            }
        }
    }
    if footer {
        footer_text(&mut painter, reader);
    }
    painter.frame.rect(Rect::new(0, height - 2, WIDTH, 2), FILL);
    painter.frame.rect(
        Rect::new(
            0,
            height - 2,
            (WIDTH as f32 * reader.progress()).round() as i32,
            2,
        ),
        SECONDARY,
    );
    if let Some(progress) = reader.server_progress {
        let rect = Rect::new(0, 0, WIDTH, 44);
        painter.frame.occlude_photos(rect);
        painter.frame.rect(rect, FILL);
        painter.label_fit(
            32,
            12,
            &format!(
                "You're further along on another device. Tap to jump to {}%.",
                (progress * 100.0).round() as u32
            ),
            568,
            Style::ui(15, 600, INK),
        );
        layout.add(rect, Action::ServerJump);
    }
    match &reader.overlay {
        Overlay::None | Overlay::Photo(_) => {}
        Overlay::Bars { origin } => bars(&mut painter, &mut layout, reader, *origin),
        Overlay::Appearance(tab) => appearance(&mut painter, &mut layout, reader, *tab),
        Overlay::Fonts(page) => font_list(&mut painter, &mut layout, *page),
        Overlay::Footnote { id, page } => {
            footnote(&mut painter, &mut layout, reader, *id, *page, images)
        }
        Overlay::Link(url) => link(&mut painter, &mut layout, url),
        Overlay::Define(lookup) => define(&mut painter, &mut layout, reader, lookup, images),
        Overlay::Menu => {
            let mut actions = vec![
                (
                    "heart",
                    if reader.liked { "Unlike" } else { "Like" },
                    Action::Like,
                ),
                ("download", "Download for offline", Action::Download),
                (
                    "scan",
                    "Open on your phone",
                    Action::External(reader.article.url.clone()),
                ),
            ];
            if reader.article.is_local() {
                actions.clear();
            }
            if reader.kindle_quick_settings {
                actions.push(("gear", "Kindle Quick Settings", Action::KindleSettings));
            }
            let count = actions.len();
            let mut y = sheet(&mut painter, &mut layout, 48 + 60 * count as i32);
            for (index, (icon, text, action)) in actions.into_iter().enumerate() {
                painter.action_row(y, icon, text, None, index + 1 == count);
                layout.add(Rect::new(0, y, WIDTH, 60), action);
                y += 60;
            }
        }
    }
    layout
}

pub(crate) fn footer_text(p: &mut Painter<'_>, reader: &Reader) {
    if reader.settings.footer == 2 {
        return;
    }
    let margin = reader.settings.margin();
    let y = p.frame.logical_height() - 18;
    if reader.settings.footer == 0 {
        let text = if reader.progress() >= 1.0 {
            if matches!(reader.article.blocks.last(), Some(Block::Paywall)) {
                "Preview"
            } else {
                "Finished"
            }
            .to_owned()
        } else {
            format!("{} min left", reader.minutes_left())
        };
        p.label(margin, y, &text, 12, 400, SECONDARY);
    }
    p.right(
        WIDTH - margin,
        y,
        &format!("{} of {}", reader.page + 1, reader.pages.len()),
        12,
        400,
        SECONDARY,
    );
}

fn draw_line(
    p: &mut Painter<'_>,
    layout: &mut Layout,
    line: &Line,
    margin: i32,
    width: i32,
    offset_y: i32,
    images: &HashMap<String, Bitmap>,
) {
    let y = line.y + offset_y;
    if line.quote {
        p.frame.rect(Rect::new(margin, y, 3, line.height), INK);
    }
    if line.boxed {
        p.frame.rect(Rect::new(margin, y, 1, line.height), LINE);
        p.frame
            .rect(Rect::new(margin + width - 1, y, 1, line.height), LINE);
    }
    for piece in &line.pieces {
        let x = (margin + line.indent) as f32 + piece.x;
        let baseline = y + line.top_padding + (line.leading + i32::from(piece.style.size)) / 2 - 2;
        if let Some(equation) = &piece.equation {
            if let Some(bitmap) = images.get(&equation.src) {
                let left = x.round() as i32;
                let right = (x + piece.width).round() as i32;
                let rect = Rect::new(
                    left,
                    baseline - equation.ascent,
                    (right - left).max(1),
                    equation.height,
                );
                photo::draw(p.frame, rect, bitmap, true);
            } else {
                p.label_fit(
                    x.round() as i32,
                    baseline - i32::from(piece.style.size),
                    &piece.text,
                    piece.width as i32,
                    piece.style,
                );
            }
            continue;
        }
        let (style, baseline) = if piece.footnote.is_some() {
            (Style::ui(13, 600, INK), baseline - 8)
        } else {
            (piece.style, baseline)
        };
        p.gfx.fonts.draw(p.frame, x, baseline, &piece.text, style);
        if piece.link.is_some() {
            p.frame.rect(
                Rect::new(x.round() as i32, baseline + 3, piece.width.ceil() as i32, 1),
                style.color,
            );
        }
        if let Some(action) = piece
            .footnote
            .map(Action::Footnote)
            .or_else(|| piece.link.clone().map(Action::Link))
        {
            layout.add(
                Rect::new(
                    x.floor() as i32 - 2,
                    y,
                    piece.width.ceil() as i32 + 4,
                    line.height,
                ),
                action,
            );
        }
    }
}

fn photo_view(
    p: &mut Painter<'_>,
    photo: &Photo,
    images: &HashMap<String, Bitmap>,
    height: i32,
) -> Layout {
    let mut layout = Layout::default();
    let view = Photo::viewport(height);
    layout.add(Rect::new(0, 0, WIDTH, height), Action::Close);
    p.icon(21, 13, "back", 26, INK);
    let zoom = Rect::new(WIDTH - 80, 0, 72, view.y);
    p.center(
        zoom,
        if photo.zoomed() { "Fit" } else { "2×" },
        16,
        600,
        INK,
    );
    layout.add(zoom, Action::PhotoZoom);
    let Some(preview) = images.get(&photo.image.src) else {
        return layout;
    };
    // The larger bitmap supplies pixels. The preview still defines the view's geometry.
    let dest = photo.bounds(view, preview);
    p.frame.set_clip(Some(view));
    photo::draw(p.frame, dest, photo.bitmap(preview), photo.image.math);
    p.frame.set_clip(None);
    layout.add(dest.intersection(view), Action::Ignore);
    layout
}

fn bars(p: &mut Painter<'_>, layout: &mut Layout, reader: &Reader, origin: usize) {
    let height = p.frame.logical_height();
    layout.hits.clear();
    layout.add(Rect::new(0, 0, WIDTH, height), Action::Close);
    for (rect, rule) in [
        (Rect::new(0, 0, WIDTH, 68), 66),
        (Rect::new(0, height - 124, WIDTH, 124), height - 124),
    ] {
        p.frame.occlude_photos(rect);
        p.frame.rect(rect, BG);
        p.frame.rect(Rect::new(0, rule, WIDTH, 2), INK);
    }
    p.uppercase(66, 11, &reader.article.publication);
    p.label_fit(66, 31, &reader.article.title, 336, Style::ui(17, 600, INK));
    for (x, icon, action) in [
        (8, "back", Action::Back),
        (410, "", Action::Appearance(Aa::Text)),
        (462, "comment", Action::Comments),
        (514, "bookmark", Action::Save),
        (566, "more", Action::Menu),
    ] {
        if reader.article.is_local()
            && (matches!(action, Action::Comments | Action::Save)
                || action == Action::Menu && !reader.kindle_quick_settings)
        {
            continue;
        }
        if icon.is_empty() {
            p.center(Rect::new(x, 8, 52, 52), "Aa", 22, 600, INK);
        } else {
            p.icon(x + 13, 21, icon, 26, INK);
        }
        layout.add(Rect::new(x, 8, 52, 52), action);
    }
    let page = reader.scrub_preview.unwrap_or(reader.page);
    p.label(
        32,
        height - 106,
        &format!("Page {} of {}", page + 1, reader.pages.len()),
        16,
        700,
        INK,
    );
    p.right(
        600,
        height - 106,
        &format!("{} min left", reader.minutes_left()),
        16,
        400,
        SECONDARY,
    );
    let fraction = |page: usize| page as f32 / reader.pages.len().saturating_sub(1).max(1) as f32;
    let x = 32 + (568.0 * fraction(reader.page)).round() as i32;
    let origin_x = 32 + (568.0 * fraction(origin)).round() as i32;
    let y = height - 61;
    p.frame.rect(Rect::new(32, y, 568, 2), LINE);
    p.frame.rect(Rect::new(32, y - 2, x - 32, 6), INK);
    p.frame
        .rect(Rect::new(origin_x - 1, y - 7, 2, 16), SECONDARY);
    p.frame
        .outline(Rect::new(x - 13, y - 12, 26, 26), 13, 2, INK, BG);
    p.frame.rounded(Rect::new(x - 8, y - 7, 16, 16), 8, INK);
    layout.add(Rect::new(16, y - 26, WIDTH - 32, 52), Action::Scrub);
}

pub fn scrub_page(x: i32, total: usize) -> usize {
    (((x - 32).clamp(0, 568) as f32 / 568.0) * total.saturating_sub(1) as f32).round() as usize
}

fn sheet(p: &mut Painter<'_>, layout: &mut Layout, height: i32) -> i32 {
    let y = p.sheet(height);
    layout.hits.clear();
    layout.add(Rect::new(0, 0, WIDTH, y - 24), Action::Close);
    y
}

fn appearance(p: &mut Painter<'_>, layout: &mut Layout, reader: &Reader, tab: Aa) {
    let y = sheet(
        p,
        layout,
        match tab {
            Aa::Light => 278,
            Aa::Text => 496,
            Aa::Layout => 496,
        },
    );
    for (i, (label, target)) in [
        ("Text", Aa::Text),
        ("Layout", Aa::Layout),
        ("Light", Aa::Light),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 32 + i as i32 * 75;
        p.label(
            x + 4,
            y + 9,
            label,
            17,
            if tab == target { 700 } else { 400 },
            if tab == target { INK } else { SECONDARY },
        );
        if tab == target {
            p.frame.rect(Rect::new(x, y + 43, 53, 4), INK);
        }
        layout.add(Rect::new(x, y, 70, 48), Action::Appearance(target));
    }
    p.rule(0, y + 46, WIDTH);
    let y = y + if tab == Aa::Light { 55 } else { 70 };
    let settings = &reader.settings;
    match tab {
        Aa::Text => {
            p.uppercase(32, y + 5, "Font");
            let selected = settings.family.as_deref().unwrap_or(if settings.serif {
                "Bookerly"
            } else {
                "Amazon Ember"
            });
            for (index, (label, family, face)) in [
                ("Bookerly", Some("Bookerly"), crate::text::Face::Serif),
                ("Literata", Some("Literata"), crate::text::Face::Literata),
                ("Ember", Some("Amazon Ember"), crate::text::Face::Ui),
                ("More", None, crate::text::Face::Serif),
            ]
            .into_iter()
            .enumerate()
            {
                let rect = Rect::new(32 + index as i32 * 144, y + 28, 136, 64);
                let active = family == Some(selected);
                let (background, ink) = if active { (INK, BG) } else { (BG, INK) };
                p.frame.outline(
                    rect,
                    8,
                    if active { 2 } else { 1 },
                    if active { INK } else { LINE },
                    background,
                );
                let style = Style {
                    face,
                    size: 22,
                    weight: 400,
                    color: ink,
                    thickening: 0,
                };
                let width = p.gfx.fonts.width("Aa", style);
                p.gfx.fonts.draw(
                    p.frame,
                    rect.x as f32 + (rect.w as f32 - width) / 2.0,
                    rect.y + 30,
                    "Aa",
                    style,
                );
                p.center(
                    Rect::new(rect.x, rect.y + 35, rect.w, 22),
                    label,
                    13,
                    500,
                    ink,
                );
                layout.add(
                    rect,
                    family.map_or(Action::FontList(0), |name| Action::Font(name.into())),
                );
            }
            step(
                p,
                layout,
                y + 103,
                "Size",
                SIZES.len(),
                settings.size,
                Action::Size,
            );
            step(
                p,
                layout,
                y + 196,
                "Boldness",
                5,
                usize::from(settings.bold),
                |index| Action::Bold(index as u8),
            );
            segment(
                p,
                layout,
                y + 290,
                "Theme",
                &["Dark", "Light"],
                usize::from(!settings.dark),
                |index| Action::Theme(index == 0),
            );
        }
        Aa::Layout => {
            segment(
                p,
                layout,
                y,
                "Line spacing",
                &["Tight", "Normal", "Loose"],
                settings.spacing,
                Action::Spacing,
            );
            segment(
                p,
                layout,
                y + 80,
                "Margins",
                &["Narrow", "Normal", "Wide"],
                settings.margin,
                Action::Margin,
            );
            segment(
                p,
                layout,
                y + 160,
                "Alignment",
                &["Justified", "Left"],
                usize::from(!settings.justify),
                |index| Action::Justify(index == 0),
            );
            segment(
                p,
                layout,
                y + 240,
                "Footer",
                &["Time left", "Page only", "Off"],
                settings.footer,
                Action::Footer,
            );
        }
        Aa::Light => {
            step(
                p,
                layout,
                y,
                "Brightness",
                13,
                usize::from(reader.light / 2),
                |index| Action::Brightness(index as u8 * 2),
            );
            step(
                p,
                layout,
                y + 80,
                "Warmth",
                13,
                usize::from(reader.warmth / 2),
                |index| Action::Warmth(index as u8 * 2),
            );
        }
    }
}

fn font_list(p: &mut Painter<'_>, layout: &mut Layout, page: usize) {
    let names = p.gfx.fonts.families();
    let page = page.min(names.len().saturating_sub(1) / 6);
    let y = sheet(p, layout, 474);
    p.label(32, y + 7, "Fonts", 20, 700, INK);
    p.icon(574, y + 5, "back", 26, INK);
    layout.add(Rect::new(548, y - 4, 70, 52), Action::Appearance(Aa::Text));
    for (i, name) in names.iter().skip(page * 6).take(6).enumerate() {
        let row_y = y + 43 + i as i32 * 55;
        p.label_fit(32, row_y + 12, name, 550, Style::ui(18, 400, INK));
        p.rule(32, row_y + 54, 568);
        layout.add(Rect::new(32, row_y, 568, 55), Action::Font(name.clone()));
    }
    for (x, label, page) in [
        (32, "Previous", page.saturating_sub(1)),
        (
            460,
            "Next",
            (page + 1).min(names.len().saturating_sub(1) / 6),
        ),
    ] {
        let rect = Rect::new(x, y + 382, 140, 48);
        p.button(rect, label, false);
        layout.add(rect, Action::FontList(page));
    }
}

fn segment(
    p: &mut Painter<'_>,
    layout: &mut Layout,
    y: i32,
    label: &str,
    options: &[&str],
    current: usize,
    action: impl Fn(usize) -> Action,
) {
    p.uppercase(32, y + 2, label);
    let rect = Rect::new(32, y + 22, 568, 52);
    p.segments(rect, options, current);
    for index in 0..options.len() {
        let left = rect.x + rect.w * index as i32 / options.len() as i32;
        let right = rect.x + rect.w * (index + 1) as i32 / options.len() as i32;
        layout.add(Rect::new(left, rect.y, right - left, rect.h), action(index));
    }
}

fn step(
    p: &mut Painter<'_>,
    layout: &mut Layout,
    y: i32,
    label: &str,
    count: usize,
    current: usize,
    action: impl Fn(usize) -> Action,
) {
    p.uppercase(32, y + 2, label);
    let rect = Rect::new(32, y + 22, 568, 52);
    p.stepper(rect, count as i32, current as i32);
    layout.add(
        Rect::new(32, rect.y, 64, 52),
        action(current.saturating_sub(1)),
    );
    layout.add(
        Rect::new(536, rect.y, 64, 52),
        action((current + 1).min(count - 1)),
    );
    let width = (568 - 156) / count as i32;
    for i in 0..count {
        layout.add(
            Rect::new(110 + i as i32 * width, rect.y, width, 52),
            action(i),
        );
    }
}

fn footnote(
    p: &mut Painter<'_>,
    layout: &mut Layout,
    reader: &Reader,
    id: u32,
    page: usize,
    images: &HashMap<String, Bitmap>,
) {
    let Some(blocks) = reader.article.footnotes.get(&id) else {
        return;
    };
    let settings = Reading {
        size: 4,
        justify: false,
        // The widest margin setting, so the lines wrap inside the card.
        margin: 2,
        ..reader.settings.clone()
    };
    let margin = settings.margin();
    // Room for the "Note 1" label above the first line.
    const LABEL: i32 = 28;
    let article = Article {
        blocks: blocks.clone(),
        ..Article::default()
    };
    let pages = paginate::paginate(&article, &mut p.gfx.fonts, &settings, 512 - LABEL);
    let page = page.min(pages.len() - 1);
    let content = &pages[page];
    let bottom = content
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Line(line) => Some(line.y + line.height),
            _ => None,
        })
        .max()
        .unwrap_or(80);
    let y = sheet(p, layout, (bottom + 30 + LABEL).clamp(140, 520));
    p.uppercase(margin, y + 6, &format!("Note {id}"));
    for item in &content.items {
        if let Item::Line(line) = item {
            draw_line(
                p,
                layout,
                line,
                margin,
                WIDTH - 2 * margin,
                y - 18 + LABEL,
                images,
            );
        }
    }
    if pages.len() > 1 {
        let height = p.frame.logical_height();
        p.right(
            600,
            height - 34,
            &format!("{} of {}", page + 1, pages.len()),
            14,
            400,
            SECONDARY,
        );
        let next = if page + 1 < pages.len() { page + 1 } else { 0 };
        layout.add(Rect::new(530, height - 52, 102, 52), Action::Page(next));
    }
}

/// The definition card. It takes the bottom of the screen unless that would
/// hide the word, in which case it takes the top.
fn define(
    p: &mut Painter<'_>,
    layout: &mut Layout,
    reader: &Reader,
    lookup: &Lookup,
    images: &HashMap<String, Bitmap>,
) {
    for mark in &lookup.marks {
        let rect = p.frame.screen_rect(*mark);
        p.frame.invert_pixels(rect);
    }
    let settings = Reading {
        size: 4,
        justify: false,
        // The widest margin setting, so the lines wrap inside the card.
        margin: 2,
        ..reader.settings.clone()
    };
    let margin = settings.margin();
    let article = Article {
        blocks: lookup.blocks.clone(),
        ..Article::default()
    };
    // The card takes whichever side of the word has more room and is never
    // taller than that room, so the word stays in view next to its meaning.
    let screen = p.frame.logical_height();
    let above = lookup.marks.iter().map(|mark| mark.y).min().unwrap_or(0) - 12;
    let below = screen
        - lookup
            .marks
            .iter()
            .map(|mark| mark.y + mark.h)
            .max()
            .unwrap_or(0)
        - 12;
    let hides_word = above > below;
    let room = above.max(below).clamp(150, 470);
    let pages = paginate::paginate(&article, &mut p.gfx.fonts, &settings, room - 50);
    let page = lookup.page.min(pages.len() - 1);
    let content = &pages[page];
    let bottom = content
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Line(line) => Some(line.y + line.height),
            _ => None,
        })
        .max()
        .unwrap_or(80);
    let height = (bottom + 44).clamp(150, room);
    let (y, end) = if hides_word {
        p.frame.occlude_photos(Rect::new(0, 0, WIDTH, height + 1));
        p.frame.rect(Rect::new(0, 0, WIDTH, height), BG);
        p.frame.rect(Rect::new(0, height - 2, WIDTH, 2), INK);
        layout.hits.clear();
        layout.add(
            Rect::new(0, height + 24, WIDTH, screen - height - 24),
            Action::Close,
        );
        (20, height)
    } else {
        (sheet(p, layout, height), screen)
    };
    for item in &content.items {
        if let Item::Line(line) = item {
            draw_line(p, layout, line, margin, WIDTH - 2 * margin, y - 18, images);
        }
    }
    // The text is Wiktionary's, under a license that asks for its name.
    p.label(margin, end - 30, "Wiktionary", 12, 400, SECONDARY);
    if pages.len() > 1 {
        p.right(
            WIDTH - margin,
            end - 32,
            &format!("{} of {}", page + 1, pages.len()),
            14,
            400,
            SECONDARY,
        );
        let next = if page + 1 < pages.len() { page + 1 } else { 0 };
        layout.add(Rect::new(500, end - 56, 132, 54), Action::Page(next));
    }
}

pub fn qr(p: &mut Painter<'_>, rect: Rect, value: &str) {
    let Ok(code) = QrCode::new(value.as_bytes()) else {
        return;
    };
    let size = code.width() as i32;
    let scale = rect.w.min(rect.h) / (size + 8);
    if scale == 0 {
        return;
    }
    p.frame.rect(rect, BG);
    let left = rect.x + (rect.w - size * scale) / 2;
    let top = rect.y + (rect.h - size * scale) / 2;
    for (index, pixel) in code.to_colors().into_iter().enumerate() {
        if pixel == Color::Dark {
            p.frame.rect(
                Rect::new(
                    left + index as i32 % size * scale,
                    top + index as i32 / size * scale,
                    scale,
                    scale,
                ),
                INK,
            );
        }
    }
    // QR codes keep their light background in either theme.
    p.frame.keep_light(rect);
}

fn link(p: &mut Painter<'_>, layout: &mut Layout, url: &str) {
    let y = sheet(p, layout, 230);
    let rect = Rect::new(32, y + 9, 164, 164);
    qr(p, rect, url);
    let display = url
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    let (host, path) = display.split_once('/').unwrap_or((display, ""));
    p.uppercase(216, y + 21, "External link");
    p.label_fit(216, y + 45, host, 384, Style::ui(21, 700, INK));
    p.label_fit(216, y + 78, path, 384, Style::ui(15, 400, SECONDARY));
    p.label(
        216,
        y + 114,
        "Scan with your phone to open it.",
        16,
        400,
        SECONDARY,
    );
}
