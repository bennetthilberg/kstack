use super::{Graphics, components::Painter};
use crate::{
    gfx::{BG, Bitmap, FILL, Frame, INK, Rect, SECONDARY, WIDTH},
    model::{Connection, Library, ListItem, Menu, Tab},
    text::Style,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Tab(Tab),
    Post(usize),
    Continue,
    Search,
    MainMenu,
    Close,
    Settings,
    Exit,
    Refresh,
    BulkDownload,
    CancelDownload,
    SignIn,
    Ignore,
    Save(usize),
    Download(usize),
    Read(usize),
    Comments(usize),
    Setting(usize),
    SettingChoice(usize, u8),
    Diagnostics,
}

#[derive(Default)]
pub struct Layout {
    pub hits: Vec<(Rect, Action)>,
    pub pages: usize,
}

impl Layout {
    pub fn at(&self, x: i32, y: i32) -> Option<Action> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, action)| *action)
    }

    fn add(&mut self, rect: Rect, action: Action) {
        self.hits.push((rect, action));
    }
}

enum Row<'a> {
    Continue(&'a ListItem),
    Day(&'a str),
    Post(usize, &'a ListItem),
}

impl Row<'_> {
    fn height(&self) -> i32 {
        match self {
            Self::Day(_) => 44,
            _ => 132,
        }
    }
}

fn pages(library: &Library) -> Vec<Vec<Row<'_>>> {
    let mut pages = vec![Vec::new()];
    let capacity = if library.connection == Connection::Online
        && library.downloads.is_none()
        && !library.session_expiring
    {
        660
    } else {
        616
    };
    let mut used = 0;
    if library.tab == Tab::Inbox
        && library.connection == Connection::Online
        && library.downloads.is_none()
        && !library.session_expiring
        && let Some(item) = &library.continue_reading
    {
        pages[0].push(Row::Continue(item));
        used = 132;
    }
    let mut day = None;
    for (index, item) in library.items().iter().enumerate() {
        let label = (library.tab == Tab::History && item.day.as_deref() != day)
            .then_some(item.day.as_deref())
            .flatten();
        if used + 132 + if label.is_some() { 44 } else { 0 } > capacity {
            pages.push(Vec::new());
            used = 0;
        }
        if let Some(label) = label {
            let current = pages.last_mut().unwrap();
            current.push(Row::Day(label));
            day = Some(label);
            used += 44;
        }
        pages.last_mut().unwrap().push(Row::Post(index, item));
        used += 132;
    }
    pages
}

pub fn page_count(library: &Library) -> usize {
    pages(library).len()
}

pub fn render(
    frame: &mut Frame,
    gfx: &mut Graphics,
    library: &Library,
    thumbnails: Option<&Bitmap>,
) -> Layout {
    render_with_images(frame, gfx, library, thumbnails, None)
}

pub fn render_with_images(
    frame: &mut Frame,
    gfx: &mut Graphics,
    library: &Library,
    thumbnails: Option<&Bitmap>,
    covers: Option<&std::collections::HashMap<String, Bitmap>>,
) -> Layout {
    let mut painter = Painter { frame, gfx };
    let mut layout = Layout::default();
    status(&mut painter, library);
    if library.settings_open {
        settings(&mut painter, &mut layout, library);
        if let Some(Menu::Setting(index)) = library.menu {
            setting_sheet(&mut painter, &mut layout, index, library);
        }
        return layout;
    }
    header(&mut painter, &mut layout, library);
    let banner = if let Some((done, total)) = library.downloads {
        Some((
            format!("Downloading {done} of {total}. Tap to stop."),
            "download",
            Action::CancelDownload,
        ))
    } else {
        match library.connection {
            Connection::Online if library.session_expiring => Some((
                "Your Substack sign-in ends soon. Sign in again from the ⋯ menu.".into(),
                "",
                Action::Ignore,
            )),
            Connection::Online => None,
            Connection::WifiOff => Some((
                "Wifi is off. Tap to turn it on.".into(),
                "wifioff",
                Action::Refresh,
            )),
            Connection::Offline => Some((
                "Offline. Showing what's on this Kindle.".into(),
                "wifioff",
                Action::Refresh,
            )),
        }
    };
    let top = if let Some((label, icon, action)) = banner {
        painter.frame.rect(Rect::new(0, 88, WIDTH, 44), FILL);
        painter.icon(32, 101, icon, 18, INK);
        painter.label(
            if icon.is_empty() { 32 } else { 60 },
            100,
            &label,
            15,
            600,
            INK,
        );
        painter.rule(0, 131, WIDTH);
        layout.add(Rect::new(0, 88, WIDTH, 44), action);
        132
    } else {
        88
    };
    let pages = pages(library);
    layout.pages = pages.len();
    let page = library.page.min(pages.len() - 1);
    let mut y = top;
    for row in &pages[page] {
        match row {
            Row::Continue(item) => {
                continue_card(&mut painter, y, item, library.reading_speed);
                layout.add(Rect::new(0, y, WIDTH, 132), Action::Continue);
            }
            Row::Day(label) => painter.day_label(y, label),
            Row::Post(index, item) => {
                let images = library.settings.thumbnails.then_some(thumbnails).flatten();
                let dim = library.connection != Connection::Online && !item.downloaded;
                let cover = library
                    .settings
                    .thumbnails
                    .then_some(covers)
                    .flatten()
                    .zip(item.cover_url.as_deref())
                    .and_then(|(covers, url)| covers.get(&format!("thumb:{url}")));
                article_row(
                    &mut painter,
                    Rect::new(0, y, WIDTH, 132),
                    item,
                    library.reading_speed,
                    (images, cover),
                    dim,
                    library.tab,
                );
                layout.add(Rect::new(0, y, WIDTH, 132), Action::Post(*index));
            }
        }
        y += row.height();
    }
    let more = library.connection == Connection::Online && library.more_posts[library.tab as usize];
    let loading = library.loading_posts[library.tab as usize] && page + 1 == pages.len();
    let empty = pages[page].is_empty();
    if empty {
        let message = match library.tab {
            Tab::Inbox => "Your inbox is empty.",
            Tab::Saved => "Nothing saved yet. Long-press a post to save it.",
            Tab::History => "You haven't opened anything yet.",
            Tab::ForYou if loading => "Finding articles…",
            Tab::ForYou if library.connection != Connection::Online => {
                "Connect to load recommendations."
            }
            Tab::ForYou if library.account_label.is_none() => "Sign in to see recommendations.",
            Tab::ForYou if library.for_you_error => "Couldn't load recommendations. Try Refresh.",
            Tab::ForYou if more => "Swipe for more recommendations.",
            Tab::ForYou => "No article recommendations yet.",
        };
        painter.center(Rect::new(0, top, WIDTH, 660), message, 18, 400, SECONDARY);
    }
    let page_count = pages
        .len()
        .max(library.page_count_hint[library.tab as usize]);
    let tab_y = painter.frame.logical_height() - 68;
    let show_counter = !empty || library.tab != Tab::ForYou;
    if library.opening_post || show_counter && (page_count > 1 || more || loading) {
        let counter = if library.opening_post {
            "Opening post…".to_owned()
        } else if loading {
            "Loading more posts…".to_owned()
        } else {
            format!(
                "{} of {page_count}{}",
                page + 1,
                if more { "+" } else { "" }
            )
        };
        painter.center(
            Rect::new(0, tab_y - 24, WIDTH, 24),
            &counter,
            14,
            400,
            SECONDARY,
        );
    }
    tabs(&mut painter, &mut layout, library.tab);
    if let Some(menu) = library.menu {
        menu_sheet(&mut painter, &mut layout, library, menu);
    }
    layout
}

pub(super) fn status(p: &mut Painter<'_>, library: &Library) {
    p.label(32, 4, &library.clock, 14, 500, SECONDARY);
    let charge = format!("{}%", library.battery);
    let width = p
        .gfx
        .fonts
        .width(&charge, Style::ui(14, 500, SECONDARY))
        .ceil() as i32;
    p.right(600, 4, &charge, 14, 500, SECONDARY);
    p.icon(600 - width - 26, 5, "battery", 18, SECONDARY);
    let wifi = if library.connection == Connection::Online {
        "wifi"
    } else {
        "wifioff"
    };
    p.icon(600 - width - 52, 5, wifi, 18, SECONDARY);
}

fn header(p: &mut Painter<'_>, layout: &mut Layout, library: &Library) {
    p.label(32, 38, library.tab.name(), 28, 700, INK);
    p.rule(0, 87, WIDTH);
    p.icon(521, 45, "search", 26, INK);
    layout.add(Rect::new(508, 32, 52, 52), Action::Search);
    p.icon(577, 45, "more", 26, INK);
    layout.add(Rect::new(564, 32, 52, 52), Action::MainMenu);
    if library.new_count > 0 {
        let text = format!("{} new", library.new_count);
        let width = 48 + p.gfx.fonts.width(&text, Style::ui(15, 700, BG)).ceil() as i32;
        let x = 502 - width;
        p.frame.rounded(Rect::new(x, 41, width, 34), 17, INK);
        p.icon(x + 12, 49, "refresh", 18, BG);
        p.label(x + 36, 48, &text, 15, 700, BG);
        layout.add(Rect::new(x, 32, width, 52), Action::Refresh);
    }
}

fn tabs(p: &mut Painter<'_>, layout: &mut Layout, tab: Tab) {
    let y = p.frame.logical_height() - 68;
    p.rule(0, y, WIDTH);
    for (index, item) in Tab::ALL.into_iter().enumerate() {
        let x = WIDTH * index as i32 / Tab::COUNT as i32;
        let right = WIDTH * (index + 1) as i32 / Tab::COUNT as i32;
        let active = tab == item;
        let ink = if active { INK } else { SECONDARY };
        if active {
            p.frame.rect(
                Rect::new(x + (right - x) * 3 / 10, y, (right - x) * 4 / 10, 4),
                INK,
            );
        }
        p.icon((x + right - 26) / 2, y + 12, item.icon(), 26, ink);
        p.center(
            Rect::new(x, y + 41, right - x, 16),
            item.name(),
            14,
            if active { 700 } else { 400 },
            ink,
        );
        layout.add(Rect::new(x, y, right - x, 68), Action::Tab(item));
    }
}

fn continue_card(p: &mut Painter<'_>, y: i32, item: &ListItem, speed: u32) {
    p.frame
        .outline(Rect::new(20, y + 12, WIDTH - 40, 108), 8, 2, INK, BG);
    p.uppercase(36, y + 29, "Continue reading");
    p.label_fit(36, y + 47, &item.title, 500, Style::ui(20, 700, INK));
    p.progress(36, y + 84, item.fraction);
    let read = p.label(
        166,
        y + 78,
        &format!("{} min left", item.minutes(speed, true)),
        15,
        400,
        SECONDARY,
    );
    p.label(176 + read, y + 78, "·", 15, 400, SECONDARY);
    p.label_fit(
        191 + read,
        y + 78,
        &item.publication,
        340 - read,
        Style::ui(15, 400, SECONDARY),
    );
    p.frame.rounded(Rect::new(550, y + 44, 44, 44), 22, INK);
    p.icon(559, y + 53, "fwd", 26, BG);
    p.rule(0, y + 131, WIDTH);
}

fn title_lines(p: &mut Painter<'_>, text: &str, style: Style, width: i32) -> Vec<String> {
    if p.gfx.fonts.width(text, style) <= width as f32 {
        return vec![text.to_owned()];
    }
    let mut split = 0;
    for (index, _) in text.match_indices(char::is_whitespace) {
        if p.gfx.fonts.width(&text[..index], style) > width as f32 {
            break;
        }
        split = index;
    }
    if split == 0 {
        return vec![p.gfx.fonts.ellipsis(text, style, width as f32)];
    }
    vec![
        text[..split].to_owned(),
        p.gfx
            .fonts
            .ellipsis(text[split..].trim_start(), style, width as f32),
    ]
}

pub(super) fn article_row(
    p: &mut Painter<'_>,
    row: Rect,
    item: &ListItem,
    speed: u32,
    (thumbnails, cover): (Option<&Bitmap>, Option<&Bitmap>),
    dim: bool,
    tab: Tab,
) {
    let y = row.y;
    let thumb = item
        .thumbnail
        .filter(|index| (1..=6).contains(index))
        .zip(thumbnails)
        .filter(|_| !dim);
    let cover = cover.filter(|_| !dim);
    let width = if thumb.is_some() || cover.is_some() {
        456
    } else {
        568
    };
    let secondary_title = item.finished || dim;
    let style = Style::ui(
        21,
        if secondary_title { 500 } else { 700 },
        if secondary_title { SECONDARY } else { INK },
    );
    let title = title_lines(p, &item.title, style, width);
    let has_subtitle = title.len() == 1 && !item.subtitle.is_empty() && !dim;
    let height = 52 + title.len() as i32 * 26 + if has_subtitle { 24 } else { 0 };
    let top = y + (row.h - height) / 2;
    let mut meta_x = 32;
    if item.unread && !dim {
        p.frame.rounded(Rect::new(meta_x, top + 6, 8, 8), 4, INK);
        meta_x += 16;
    }
    let meta = Style::ui(
        15,
        if dim { 500 } else { 600 },
        if dim { SECONDARY } else { INK },
    );
    p.frame.set_clip(Some(Rect::new(32, top, width, 20)));
    let byline = if tab != Tab::Inbox && !item.author.is_empty() {
        &item.author
    } else {
        &item.publication
    };
    let byline_width = p.label(meta_x, top, byline, meta.size, meta.weight, meta.color);
    if !item.time.is_empty() {
        p.label(
            meta_x + byline_width + 6,
            top,
            &format!("·  {}", item.time),
            15,
            400,
            SECONDARY,
        );
    }
    p.frame.set_clip(None);
    let mut text_y = top + 24;
    for line in title {
        p.gfx.fonts.draw(p.frame, 32.0, text_y + 21, &line, style);
        text_y += 26;
    }
    if has_subtitle {
        p.label_fit(
            32,
            text_y + 1,
            &item.subtitle,
            width,
            Style::ui(16, 400, SECONDARY),
        );
        text_y += 24;
    }
    let foot = text_y + 6;
    let mut x = 32;
    if item.finished && !dim {
        p.icon(x, foot + 1, "check", 18, SECONDARY);
        x += 22;
        x += p.label(x, foot, "Read", 15, 400, SECONDARY);
    } else {
        let started = !dim && item.fraction >= 0.03;
        if started {
            p.progress(x, foot + 6, item.fraction);
            x += 130;
        }
        let unit = if started { "left" } else { "read" };
        x += p.label(
            x,
            foot,
            &format!("{} min {unit}", item.minutes(speed, started)),
            15,
            400,
            SECONDARY,
        );
    }
    let tag = if dim {
        Some((None, "·  Needs wifi"))
    } else if item.downloaded {
        Some((Some("download"), "Offline"))
    } else if item.preview {
        Some((Some("lock"), "Preview only"))
    } else {
        None
    };
    if let Some((icon, label)) = tag {
        x += 10;
        if let Some(icon) = icon {
            p.icon(x, foot + 1, icon, 18, SECONDARY);
            x += 22;
        }
        p.label(x, foot, label, 15, 400, SECONDARY);
    }
    if let Some(cover) = cover {
        let side = cover.width.min(cover.height) as i32;
        p.frame.bitmap(
            Rect::new(508, y + (row.h - 92) / 2, 92, 92),
            cover,
            Rect::new(
                (cover.width as i32 - side) / 2,
                (cover.height as i32 - side) / 2,
                side,
                side,
            ),
            None,
        );
    } else if let Some((index, atlas)) = thumb {
        p.frame.bitmap(
            Rect::new(508, y + (row.h - 92) / 2, 92, 92),
            atlas,
            Rect::new(0, (index - 1) as i32 * 184, 184, 184),
            None,
        );
    }
    p.rule(0, y + row.h - 1, WIDTH);
}

fn menu_sheet(p: &mut Painter<'_>, layout: &mut Layout, library: &Library, menu: Menu) {
    let row = match menu {
        Menu::Row(index) => library.items().get(index).map(|item| (index, item)),
        Menu::Main | Menu::Setting(_) => None,
    };
    let metadata_height = if row.is_some() { 62 } else { 0 };
    let extra = usize::from(row.is_none() && library.session_expiring);
    let height = 24 + metadata_height + (4 + extra as i32) * 60 + 24;
    let mut y = p.sheet(height);
    layout.hits.clear();
    layout.add(Rect::new(0, 0, WIDTH, y - 24), Action::Close);
    if let Some((index, item)) = row {
        let width = p.label(32, y, &item.publication, 15, 600, INK);
        p.label(
            40 + width,
            y,
            &format!("·  {} min read", item.minutes(library.reading_speed, false)),
            15,
            400,
            SECONDARY,
        );
        p.label_fit(32, y + 22, &item.title, 568, Style::ui(20, 700, INK));
        y += metadata_height;
        let comments = item.comments.to_string();
        let items = [
            (
                "bookmark",
                if item.saved { "Unsave" } else { "Save" },
                None,
                Action::Save(index),
            ),
            (
                "download",
                if item.downloaded {
                    "Remove download"
                } else {
                    "Download for offline"
                },
                None,
                Action::Download(index),
            ),
            (
                "check",
                if item.finished {
                    "Mark as unread"
                } else {
                    "Mark as read"
                },
                None,
                Action::Read(index),
            ),
            (
                "comment",
                "Comments",
                Some(comments.as_str()),
                Action::Comments(index),
            ),
        ];
        sheet_rows(p, layout, y, &items);
    } else {
        let download = library
            .pending_downloads
            .map(|count| format!("{count} posts"));
        let mut items = vec![
            (
                "refresh",
                "Refresh",
                library.last_refresh.as_deref(),
                Action::Refresh,
            ),
            (
                "download",
                "Download inbox and saved",
                download.as_deref(),
                Action::BulkDownload,
            ),
            ("gear", "Settings", None, Action::Settings),
        ];
        if library.session_expiring {
            items.push(("refresh", "Sign in again", None, Action::SignIn));
        }
        items.push(("exit", "Exit kstack", None, Action::Exit));
        sheet_rows(p, layout, y, &items);
    }
}

fn sheet_rows(
    p: &mut Painter<'_>,
    layout: &mut Layout,
    y: i32,
    rows: &[(&str, &str, Option<&str>, Action)],
) {
    for (index, &(icon, label, value, action)) in rows.iter().enumerate() {
        let y = y + 60 * index as i32;
        p.action_row(y, icon, label, value, index + 1 == rows.len());
        layout.add(Rect::new(0, y, WIDTH, 60), action);
    }
}

fn setting_sheet(p: &mut Painter<'_>, layout: &mut Layout, index: usize, library: &Library) {
    let (title, entries, selected): (_, &[(u8, &str)], _) = match index {
        2 => (
            "Download automatically",
            &[
                (0, "Off"),
                (1, "Saved posts"),
                (2, "Saved posts and the newest 20"),
            ],
            library.settings.automatic_download,
        ),
        5 => (
            "Full refresh in light mode",
            &[
                (1, "Every page"),
                (4, "Every 4 pages"),
                (6, "Every 6 pages"),
                (12, "Every 12 pages"),
                (0, "Never"),
            ],
            library.settings.full_refresh,
        ),
        _ => return,
    };
    let mut y = p.sheet(92 + 60 * entries.len() as i32);
    layout.hits.clear();
    layout.add(Rect::new(0, 0, WIDTH, y - 24), Action::Close);
    p.label(32, y + 6, title, 20, 700, INK);
    y += 44;
    for (row, &(value, label)) in entries.iter().enumerate() {
        let icon = if value == selected { "check" } else { "" };
        p.action_row(y, icon, label, None, row + 1 == entries.len());
        layout.add(
            Rect::new(0, y, WIDTH, 60),
            Action::SettingChoice(index, value),
        );
        y += 60;
    }
}

type SettingsRow<'a> = (&'a str, Option<bool>, Option<&'a str>);

fn settings(p: &mut Painter<'_>, layout: &mut Layout, library: &Library) {
    p.icon(21, 45, "back", 26, INK);
    p.label(64, 42, "Settings", 22, 700, INK);
    p.rule(0, 87, WIDTH);
    layout.add(Rect::new(8, 32, 52, 52), Action::Close);
    let settings = &library.settings;
    let download = match settings.automatic_download {
        1 => "Saved posts",
        2 => "Saved and newest 20",
        _ => "Off",
    };
    let refresh = match settings.full_refresh {
        0 => "Never".to_owned(),
        1 => "Every page".to_owned(),
        count => format!("Every {count} pages"),
    };
    let groups: [(&str, &[SettingsRow<'_>]); 4] = [
        (
            "Library",
            &[
                ("Show thumbnails", Some(settings.thumbnails), None),
                (
                    "Hide audio and video posts",
                    Some(settings.hide_media),
                    None,
                ),
            ],
        ),
        (
            "Offline",
            &[
                ("Download automatically", None, Some(download)),
                ("Include images", Some(settings.download_images), None),
                ("Storage", None, library.storage_label.as_deref()),
            ],
        ),
        (
            "Reading",
            &[
                ("Full refresh in light mode", None, Some(&refresh)),
                (
                    "Sync read state to Substack",
                    Some(settings.sync_read_state),
                    None,
                ),
            ],
        ),
        (
            "Account",
            &[(
                library.account_label.as_deref().unwrap_or("Substack"),
                None,
                Some(if library.account_label.is_some() {
                    "Sign out"
                } else {
                    "Sign in"
                }),
            )],
        ),
    ];
    let mut y = 88;
    let mut index = 0;
    for (title, rows) in groups {
        p.day_label(y, title);
        y += 44;
        for &(label, toggle, value) in rows {
            p.label_fit(32, y + 19, label, 300, Style::ui(18, 400, INK));
            if let Some(toggle) = toggle {
                p.toggle(548, y + 17, toggle);
            } else if let Some(value) = value {
                let arrow = title != "Account";
                p.right(
                    if arrow { 576 } else { 600 },
                    y + 20,
                    value,
                    16,
                    400,
                    SECONDARY,
                );
                if arrow {
                    p.icon(582, y + 23, "fwd", 18, SECONDARY);
                }
            }
            p.rule(0, y + 63, WIDTH);
            layout.add(Rect::new(0, y, WIDTH, 64), Action::Setting(index));
            index += 1;
            y += 64;
        }
    }
    let bottom = p.frame.logical_height();
    p.label(32, bottom - 34, &library.version_label, 14, 400, SECONDARY);
    p.right(600, bottom - 34, "Diagnostics", 14, 600, INK);
    p.frame.rect(Rect::new(522, bottom - 16, 78, 1), INK);
    layout.add(Rect::new(488, bottom - 52, 144, 52), Action::Diagnostics);
}
