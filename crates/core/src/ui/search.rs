use super::{Graphics, components::Painter, keyboard, library};
use crate::{
    gfx::{BG, Bitmap, Frame, INK, LINE, Rect, SECONDARY, WIDTH},
    model::{Connection, Library, Tab},
    search::{FOOTER_HEIGHT, Failure, Publication, RESULTS_TOP, ROW_HEIGHT, Row, Scope, Search},
    text::Style,
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Back,
    Edit,
    Clear,
    Key(keyboard::Key),
    Recent(usize),
    Scope(Scope),
    Row(usize),
    Turn(bool),
    Retry,
}

#[derive(Default)]
pub struct Layout {
    pub hits: Vec<(Rect, Action)>,
}

impl Layout {
    pub fn hit_at(&self, x: i32, y: i32) -> Option<(Rect, Action)> {
        self.hits
            .iter()
            .rev()
            .copied()
            .find(|(rect, _)| rect.contains(x, y))
    }

    fn add(&mut self, rect: Rect, action: Action) {
        self.hits.push((rect, action));
    }
}

pub fn render(
    frame: &mut Frame,
    gfx: &mut Graphics,
    search: &Search,
    library: &Library,
    thumbnails: Option<&Bitmap>,
    images: &HashMap<String, Bitmap>,
) -> Layout {
    let mut p = Painter { frame, gfx };
    let mut layout = Layout::default();
    library::status(&mut p, library);
    p.icon(21, 43, "back", 25, INK);
    layout.add(Rect::new(7, 30, 52, 52), Action::Back);
    if let Some(publication) = search.publication() {
        p.label_fit(67, 31, &publication.name, 533, Style::ui(25, 700, INK));
        p.label_fit(
            67,
            62,
            &publication.author,
            533,
            Style::ui(15, 500, SECONDARY),
        );
    } else {
        field(&mut p, &mut layout, search);
    }
    p.rule(0, 87, WIDTH);
    result_header(&mut p, &mut layout, search);
    if search.editing {
        editor(&mut p, &mut layout, search, library.connection);
        return layout;
    }
    if search.visible().is_empty() {
        message(&mut p, &mut layout, search, library.connection);
    }
    for (index, row) in search.visible().iter().enumerate() {
        let rect = Rect::new(
            0,
            RESULTS_TOP + index as i32 * ROW_HEIGHT,
            WIDTH,
            ROW_HEIGHT,
        );
        let image = library
            .settings
            .thumbnails
            .then(|| row.cover())
            .flatten()
            .and_then(|url| images.get(&format!("thumb:{url}")));
        match row {
            Row::Post(post) => library::article_row(
                &mut p,
                rect,
                post,
                library.reading_speed,
                (
                    library.settings.thumbnails.then_some(thumbnails).flatten(),
                    image,
                ),
                false,
                if search.scope == Scope::Library || post.publication == "Substack" {
                    Tab::Saved
                } else {
                    Tab::Inbox
                },
            ),
            Row::Publication(publication) => publication_row(&mut p, rect, publication, image),
        }
        layout.add(rect, Action::Row(index));
    }
    footer(&mut p, &mut layout, search, library.opening_post);
    layout
}

fn field(p: &mut Painter<'_>, layout: &mut Layout, search: &Search) {
    let field = Rect::new(64, 33, 536, 46);
    p.frame
        .outline(field, 23, if search.editing { 2 } else { 1 }, INK, BG);
    p.icon(81, 46, "search", 21, INK);
    layout.add(Rect::new(64, 29, 536, 54), Action::Edit);
    let x = 113;
    let y = 43;
    let style = Style::ui(20, 500, INK);
    if search.draft.is_empty() {
        let prompt = match search.scope {
            Scope::Posts => "Search Substack",
            Scope::Publications => "Search publications",
            Scope::Library => "Search your library",
        };
        p.label(x, y, prompt, 20, 400, SECONDARY);
    } else if search.editing {
        let mut text = search.draft.as_str();
        let mut clipped = false;
        while p.gfx.fonts.width(text, style) > 406.0 {
            let Some((offset, _)) = text.char_indices().nth(1) else {
                break;
            };
            text = &text[offset..];
            clipped = true;
        }
        let x = x + if clipped {
            p.label(x, y, "…", 20, 500, SECONDARY)
        } else {
            0
        };
        let width = p.label(x, y, text, 20, 500, INK);
        p.frame.rect(Rect::new(x + width + 2, y + 1, 2, 23), INK);
    } else {
        p.label_fit(x, y, &search.draft, 430, style);
    }
    if !search.draft.is_empty() {
        p.center(Rect::new(551, 33, 42, 46), "×", 24, 500, INK);
        layout.add(Rect::new(546, 29, 54, 54), Action::Clear);
    }
}

fn editor(p: &mut Painter<'_>, layout: &mut Layout, search: &Search, connection: Connection) {
    let hint = match search.scope {
        Scope::Library if connection != Connection::Online => {
            "Search posts you can open on this Kindle."
        }
        Scope::Library => "Search titles, writers, and publications in your library.",
        Scope::Publications => "Search by publication or writer.",
        Scope::Posts => "Search by title, topic, or writer.",
    };
    p.label(32, 155, hint, 17, 400, SECONDARY);
    if search.draft.is_empty() && !search.recent().is_empty() {
        p.label(32, 210, "Recent searches", 19, 700, INK);
        for (index, query) in search.recent().iter().enumerate() {
            let y = 244 + index as i32 * 56;
            p.icon(32, y + 17, "history", 20, SECONDARY);
            p.label_fit(68, y + 16, query, 488, Style::ui(19, 500, INK));
            p.icon(579, y + 18, "fwd", 20, SECONDARY);
            p.rule(32, y + 55, 568);
            layout.add(Rect::new(16, y, 600, 56), Action::Recent(index));
        }
    }
    layout.hits.extend(
        keyboard::draw(
            p,
            search.shift,
            search.symbols,
            "Search",
            !search.draft.trim().is_empty(),
        )
        .into_iter()
        .map(|(rect, key)| (rect, Action::Key(key))),
    );
}

fn result_header(p: &mut Painter<'_>, layout: &mut Layout, search: &Search) {
    if search.publication().is_some() {
        p.label(32, 104, "Latest posts", 17, 700, INK);
    } else {
        let group = Rect::new(32, 94, 324, 38);
        p.frame.outline(group, 8, 1, INK, BG);
        let mut x = group.x;
        for (scope, width) in Scope::ALL.into_iter().zip([82, 144, 98]) {
            let active = search.scope == scope;
            let rect = Rect::new(x, group.y, width, group.h);
            if active {
                p.frame.rounded(
                    Rect::new(x + 2, group.y + 2, width - 4, group.h - 4),
                    6,
                    INK,
                );
            }
            p.center(rect, scope.label(), 15, 700, if active { BG } else { INK });
            layout.add(
                Rect::new(x, 88, width, RESULTS_TOP - 88),
                Action::Scope(scope),
            );
            x += width;
        }
    }
    let results = search.results();
    if !search.editing && !results.rows.is_empty() {
        let count = results.rows.len();
        let unit = match search.scope {
            Scope::Publications if search.publication().is_none() => {
                if count == 1 {
                    "publication"
                } else {
                    "publications"
                }
            }
            _ => {
                if count == 1 && !results.more() {
                    "post"
                } else {
                    "posts"
                }
            }
        };
        let count = format!("{count}{} {unit}", if results.more() { "+" } else { "" });
        p.right(600, 104, &count, 15, 500, SECONDARY);
    }
    p.rule(0, RESULTS_TOP - 1, WIDTH);
}

fn publication_row(
    p: &mut Painter<'_>,
    rect: Rect,
    publication: &Publication,
    image: Option<&Bitmap>,
) {
    let y = rect.y;
    let width = if image.is_some() { 449 } else { 520 };
    p.label_fit(
        32,
        y + 24,
        &publication.name,
        width,
        Style::ui(23, 700, INK),
    );
    p.label_fit(
        32,
        y + 56,
        &publication.author,
        width,
        Style::ui(17, 500, SECONDARY),
    );
    p.label_fit(
        32,
        y + 82,
        &format!("{}.substack.com", publication.subdomain),
        width,
        Style::ui(14, 400, SECONDARY),
    );
    if let Some(image) = image {
        p.frame.bitmap(
            Rect::new(500, y + 25, 72, 72),
            image,
            Rect::new(0, 0, image.width as i32, image.height as i32),
            None,
        );
    }
    p.icon(579, y + (rect.h - 22) / 2, "fwd", 22, SECONDARY);
    p.rule(0, y + rect.h - 1, WIDTH);
}

fn message(p: &mut Painter<'_>, layout: &mut Layout, search: &Search, connection: Connection) {
    let results = search.results();
    let in_archive = search.publication().is_some();
    let (icon, title, detail, button) = if results.loading() {
        (
            "",
            if in_archive {
                "Loading posts…"
            } else {
                "Searching…"
            },
            "",
            None,
        )
    } else if results.failure == Some(Failure::Offline) {
        let title = if connection == Connection::WifiOff {
            "Wi-Fi is off"
        } else {
            "You're offline"
        };
        let button = if connection == Connection::WifiOff && !in_archive {
            ("Search library", Action::Scope(Scope::Library))
        } else {
            ("Try again", Action::Retry)
        };
        (
            "wifioff",
            title,
            "Connect to Wi-Fi to search Substack.",
            Some(button),
        )
    } else if results.failure.is_some() {
        (
            "refresh",
            if in_archive {
                "Couldn't load posts"
            } else {
                "Couldn't finish the search"
            },
            "Tap to try the request again.",
            Some(("Try again", Action::Retry)),
        )
    } else if results.more() {
        (
            "search",
            "No matches on this page",
            "There are more results to check.",
            Some(("Keep looking", Action::Turn(true))),
        )
    } else if in_archive {
        ("inbox", "No posts to show", "", None)
    } else if search.scope == Scope::Library && connection != Connection::Online {
        (
            "search",
            "No matches on this Kindle",
            "Try a word from the title or the writer's name.",
            Some(("Edit search", Action::Edit)),
        )
    } else {
        let title = if search.scope == Scope::Publications {
            "No publications found"
        } else {
            "No posts found"
        };
        (
            "search",
            title,
            "Try fewer words or check the spelling.",
            Some(("Edit search", Action::Edit)),
        )
    };
    let y = RESULTS_TOP + 62;
    p.icon(32, y, icon, 29, SECONDARY);
    p.label(32, y + 42, title, 24, 700, INK);
    if !detail.is_empty() {
        p.label(32, y + 80, detail, 17, 400, SECONDARY);
    }
    if let Some((text, action)) = button {
        let rect = Rect::new(32, y + 121, 160, 52);
        p.button(rect, text, false);
        layout.add(rect, action);
    }
}

fn footer(p: &mut Painter<'_>, layout: &mut Layout, search: &Search, opening: bool) {
    let results = search.results();
    if results.rows.is_empty() {
        return;
    }
    let y = p.frame.logical_height() - FOOTER_HEIGHT;
    let pages = results.pages(search.page_size());
    let next = results.page + 1 < pages || results.more();
    if pages == 1 && !next && !opening && !search.open_failed {
        return;
    }
    p.frame.rect(Rect::new(32, y, 568, 1), LINE);
    let label = if opening {
        "Opening post…".to_owned()
    } else if search.open_failed {
        "Couldn't open the post. Tap it to retry.".to_owned()
    } else if results.waiting() {
        "Loading more…".to_owned()
    } else if results.failure.is_some() && results.page + 1 == pages {
        "Couldn't load more. Tap next to retry.".to_owned()
    } else {
        format!(
            "{} of {pages}{}",
            results.page + 1,
            if results.more() { "+" } else { "" }
        )
    };
    p.center(
        Rect::new(86, y + 3, WIDTH - 172, 52),
        &label,
        15,
        500,
        SECONDARY,
    );
    for (x, forward, enabled, icon) in [
        (32, false, results.page > 0, "back"),
        (548, true, next, "fwd"),
    ] {
        if enabled {
            let rect = Rect::new(x, y + 3, 52, 52);
            p.icon(x + 14, y + 17, icon, 24, INK);
            layout.add(rect, Action::Turn(forward));
        }
    }
}
