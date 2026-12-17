use crate::{
    content::Article,
    dictionary::{self, Dictionary},
    gfx::{Bitmap, Frame, Rect, Theme},
    model::{Connection, Library, ListItem, Menu, Tab},
    paginate::Position,
    search::{self, Request, Row, Scope, Search},
    store::State,
    ui::{
        Graphics,
        keyboard::Key,
        library,
        reader::{self, Overlay, Reader},
        search as search_ui,
    },
};
use std::{
    collections::HashMap,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// How long a finger rests on a word before it counts as asking for its meaning.
const HOLD: Duration = Duration::from_millis(450);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    Exit,
    Open(u64),
    Follow(String),
    Refresh,
    Save(u64, bool),
    Like(u64, bool),
    Download(u64),
    BulkDownload,
    CancelDownload,
    SignIn,
    Comments(u64),
    Light(u8, u8),
    Setting(usize),
    Diagnostics,
    KindleSettings,
    Search(Request),
}

enum Layout {
    Library(library::Layout),
    Reader(reader::Layout),
    Search(search_ui::Layout),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feedback {
    Row(Rect),
    Control(Rect),
}

pub struct PreparedPage {
    article: u64,
    page: usize,
    settings: crate::paginate::Reading,
    frame: Frame,
    layout: reader::Layout,
}

pub struct App {
    pub library: Library,
    pub search: Search,
    pub reader: Option<Reader>,
    pub articles: HashMap<u64, Article>,
    pub images: HashMap<String, Bitmap>,
    pub thumbnails: Option<Bitmap>,
    pub state: State,
    pub gfx: Graphics,
    pub frame: Frame,
    pub quantize: bool,
    pub driver_dark: bool,
    pub kindle_quick_settings: bool,
    /// The offline dictionary, when its file is installed.
    pub dictionary: Option<Dictionary>,
    layout: Layout,
    pinned: Option<Position>,
    last_page_at: Instant,
    back_stack: Vec<u64>,
}

impl App {
    pub fn new(library: Library, state: State, width: usize, height: usize) -> Self {
        let frame = Frame::new(width, height);
        let mut app = Self {
            library,
            search: Search::new(frame.logical_height()),
            reader: None,
            articles: HashMap::new(),
            images: HashMap::new(),
            thumbnails: None,
            state,
            gfx: Graphics::default(),
            frame,
            quantize: true,
            driver_dark: false,
            kindle_quick_settings: false,
            dictionary: None,
            layout: Layout::Library(library::Layout::default()),
            pinned: None,
            last_page_at: Instant::now(),
            back_stack: Vec::new(),
        };
        app.library.tab = Tab::from_index(app.state.tab);
        app.library.page = app.state.page;
        app.library.settings = app.state.settings.clone();
        app.library.reading_speed = app.state.wpm;
        app.apply_local_state();
        app
    }

    pub fn render(&mut self) -> Frame {
        self.render_prepared(None)
    }

    pub fn prepare_next_page(&mut self) -> Option<PreparedPage> {
        let reader = self.reader.as_mut()?;
        let page = reader.page + 1;
        if page == reader.pages.len()
            || !matches!(reader.overlay, Overlay::None)
            || reader.preview.is_some()
        {
            return None;
        }
        let old_page = std::mem::replace(&mut reader.page, page);
        let server_progress = reader.server_progress.take();
        let mut frame = Frame::new(self.frame.width, self.frame.height);
        let layout = reader::render_page(&mut frame, &mut self.gfx, reader, &self.images, false);
        reader.page = old_page;
        reader.server_progress = server_progress;
        Some(PreparedPage {
            article: reader.article.id,
            page,
            settings: reader.settings.clone(),
            frame,
            layout,
        })
    }

    pub fn render_prepared(&mut self, prepared: Option<PreparedPage>) -> Frame {
        let (mut frame, layout) = match (&self.reader, prepared) {
            (Some(reader), Some(mut prepared))
                if reader.article.id == prepared.article
                    && reader.page == prepared.page
                    && reader.settings == prepared.settings
                    && matches!(reader.overlay, Overlay::None)
                    && reader.preview.is_none()
                    && reader.server_progress.is_none() =>
            {
                reader::footer_text(
                    &mut crate::ui::components::Painter {
                        frame: &mut prepared.frame,
                        gfx: &mut self.gfx,
                    },
                    reader,
                );
                (prepared.frame, Layout::Reader(prepared.layout))
            }
            (reader, _) => {
                let mut frame = Frame::new(self.frame.width, self.frame.height);
                let layout = if let Some(reader) = reader {
                    Layout::Reader(reader::render(
                        &mut frame,
                        &mut self.gfx,
                        reader,
                        &self.images,
                    ))
                } else if self.search.active {
                    Layout::Search(search_ui::render(
                        &mut frame,
                        &mut self.gfx,
                        &self.search,
                        &self.library,
                        self.thumbnails.as_ref(),
                        &self.images,
                    ))
                } else {
                    Layout::Library(library::render_with_images(
                        &mut frame,
                        &mut self.gfx,
                        &self.library,
                        self.thumbnails.as_ref(),
                        Some(&self.images),
                    ))
                };
                (frame, layout)
            }
        };
        self.layout = layout;
        let theme = if !self.state.reading.dark {
            Theme::Light
        } else if self.driver_dark {
            Theme::DriverDark
        } else {
            Theme::Dark
        };
        frame.finish(theme, self.quantize);
        std::mem::replace(&mut self.frame, frame)
    }

    pub fn feedback_at(&self, x: i32, y: i32) -> Option<Feedback> {
        match &self.layout {
            Layout::Library(layout) => layout.hits.iter().rev().find_map(|(rect, action)| {
                if !rect.contains(x, y) {
                    return None;
                }
                match action {
                    library::Action::Close => None,
                    library::Action::Post(_) | library::Action::Continue => {
                        Some(Feedback::Row(*rect))
                    }
                    _ => Some(Feedback::Control(*rect)),
                }
            }),
            Layout::Reader(layout) => layout.hit_at(x, y).and_then(|(rect, action)| {
                (rect.h <= 72
                    && !matches!(
                        action,
                        reader::Action::Scrub
                            | reader::Action::KindleSettings
                            | reader::Action::Image(_)
                            | reader::Action::Ignore
                    ))
                .then_some(Feedback::Control(*rect))
            }),
            Layout::Search(layout) => layout.hit_at(x, y).and_then(|(rect, action)| {
                (!matches!(
                    action,
                    search_ui::Action::Key(_)
                        | search_ui::Action::Edit
                        | search_ui::Action::Clear
                        | search_ui::Action::Row(_)
                ))
                .then_some(Feedback::Control(rect))
            }),
        }
    }

    pub fn resume(&mut self) -> Effect {
        self.state.current.map_or(Effect::None, |id| self.open(id))
    }

    pub fn open(&mut self, id: u64) -> Effect {
        let Some(article) = self.articles.get(&id).cloned() else {
            return Effect::Open(id);
        };
        let state = self.state.posts.entry(id).or_default();
        state.opened_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let opened_at = state.opened_at;
        let mut reader = Reader::new(
            article,
            self.state.reading.clone(),
            state.position,
            &mut self.gfx,
            self.frame.logical_height(),
        );
        reader.kindle_quick_settings = self.kindle_quick_settings;
        reader.saved = state.saved.unwrap_or_else(|| {
            self.library
                .lists
                .iter()
                .flatten()
                .any(|item| item.id == id && item.saved)
                || self
                    .search
                    .results()
                    .rows
                    .iter()
                    .filter_map(Row::post)
                    .any(|item| item.id == id && item.saved)
        });
        reader.liked = state.liked;
        reader.next_item = self.next_item(id).cloned();
        reader.wpm = self.state.wpm;
        if let Some(server) = self
            .library
            .lists
            .iter()
            .flatten()
            .find(|item| item.id == id)
            .and_then(|item| item.server_fraction)
            .filter(|fraction| *fraction - reader.progress() > 0.05)
        {
            reader.server_progress = Some(server);
        }
        let mut history_row = self
            .library
            .lists
            .iter()
            .flatten()
            .find(|item| item.id == id)
            .or_else(|| {
                self.search
                    .results()
                    .rows
                    .iter()
                    .filter_map(Row::post)
                    .find(|item| item.id == id)
            })
            .cloned()
            .unwrap_or_else(|| ListItem {
                id,
                title: reader.article.title.clone(),
                subtitle: reader.article.subtitle.clone(),
                words: reader.article.words,
                ..ListItem::default()
            });
        if history_row.author.is_empty() {
            history_row.author.clone_from(&reader.article.author);
        }
        if history_row.publication.is_empty() || history_row.publication == "Substack" {
            history_row
                .publication
                .clone_from(&reader.article.publication);
        }
        history_row.day = Some("Today".into());
        history_row.time = format!("Opened {}", self.library.clock);
        history_row.opened_at = opened_at;
        history_row.unread = false;
        let history = &mut self.library.lists[Tab::History as usize];
        history.retain(|entry| entry.id != id);
        history.insert(0, history_row);
        self.reader = Some(reader);
        self.library.menu = None;
        self.state.current = Some(id);
        self.last_page_at = Instant::now();
        self.pinned = None;
        Effect::None
    }

    fn next_item(&self, id: u64) -> Option<&ListItem> {
        if self.search.active {
            return self
                .search
                .results()
                .rows
                .iter()
                .filter_map(Row::post)
                .skip_while(|item| item.id != id)
                .nth(1);
        }
        self.library
            .items()
            .iter()
            .skip_while(|item| item.id != id)
            .nth(1)
    }

    fn record_position(&mut self) {
        let Some(reader) = &self.reader else {
            return;
        };
        let state = self.state.posts.entry(reader.article.id).or_default();
        state.position = self.pinned.unwrap_or_else(|| reader.position());
        state.fraction = reader.progress();
        state.finished = state.finished || reader.page + 1 == reader.pages.len();
    }

    fn apply_local_state(&mut self) {
        for item in self.library.lists.iter_mut().flatten() {
            if let Some(state) = self.state.posts.get(&item.id) {
                item.fraction = state.fraction;
                item.finished = state.finished;
                item.unread = item.unread && state.opened_at == 0 && !state.finished;
                item.downloaded |= state.downloaded;
                if let Some(saved) = state.saved {
                    item.saved = saved;
                }
            }
        }
        let candidate = self
            .library
            .lists
            .iter()
            .flatten()
            .filter_map(|item| self.state.posts.get(&item.id).map(|state| (state, item)))
            .filter(|(state, _)| {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                now.saturating_sub(state.opened_at) < 14 * 24 * 60 * 60
                    && (0.03..0.97).contains(&state.fraction)
            })
            .max_by_key(|(state, _)| state.opened_at)
            .map(|(_, item)| item.clone());
        if candidate.is_some() {
            self.library.continue_reading = candidate;
        }
    }

    fn set_saved(&mut self, id: u64, saved: bool) {
        let state = self.state.posts.entry(id).or_default();
        state.saved = Some(saved);
        self.search.update_post(id, state);
        let item = self
            .library
            .lists
            .iter()
            .flatten()
            .find(|item| item.id == id)
            .cloned();
        let list = &mut self.library.lists[Tab::Saved as usize];
        list.retain(|item| item.id != id);
        if saved && let Some(mut item) = item {
            item.saved = true;
            item.time = "Saved today".into();
            list.insert(0, item);
        }
        self.apply_local_state();
    }

    pub fn follow(&mut self, article: Article) {
        if let Some(reader) = &self.reader {
            self.back_stack.push(reader.article.id);
        }
        let id = article.id;
        self.record_position();
        self.articles.insert(id, article);
        self.open(id);
    }

    fn leave_reader(&mut self) -> Effect {
        self.close_reader();
        self.back_stack
            .pop()
            .map_or(Effect::None, |id| self.open(id))
    }

    fn close_reader(&mut self) {
        self.record_position();
        if let Some(reader) = &self.reader
            && let Some(state) = self.state.posts.get(&reader.article.id)
        {
            self.search.update_post(reader.article.id, state);
        }
        self.reader = None;
        self.state.current = None;
        self.pinned = None;
        self.apply_local_state();
    }

    pub fn back(&mut self) -> Effect {
        if let Some(reader) = self.reader.as_mut() {
            match reader.overlay {
                Overlay::None => return self.leave_reader(),
                Overlay::Photo(_) => reader.overlay = Overlay::None,
                _ => {
                    if let Some(position) = self.pinned.take() {
                        reader.reflow(&mut self.gfx, self.frame.logical_height(), position);
                    }
                    reader.overlay = Overlay::None;
                    self.record_position();
                }
            }
        } else if self.search.active {
            self.search.back();
        } else if self.library.menu.is_some() {
            self.library.menu = None;
        } else if self.library.settings_open {
            self.library.settings_open = false;
        } else {
            return Effect::Exit;
        }
        Effect::None
    }

    pub fn scrub(&mut self, start: (i32, i32), x: i32) -> bool {
        if let (Layout::Reader(layout), Some(reader)) = (&self.layout, self.reader.as_mut())
            && layout.at(start.0, start.1) == Some(&reader::Action::Scrub)
        {
            let page = reader::scrub_page(x, reader.pages.len());
            if reader.scrub_preview != Some(page) {
                reader.scrub_preview = Some(page);
                return true;
            }
        }
        false
    }

    pub fn viewing_photo(&self) -> bool {
        self.reader
            .as_ref()
            .is_some_and(|reader| matches!(reader.overlay, Overlay::Photo(_)))
    }

    pub fn transform_photo(&mut self, from: (f32, f32), to: (f32, f32), scale: f32) -> bool {
        let view = reader::Photo::viewport(self.frame.logical_height());
        let Some(reader) = &mut self.reader else {
            return false;
        };
        let Overlay::Photo(photo) = &mut reader.overlay else {
            return false;
        };
        self.images
            .get(&photo.image.src)
            .is_some_and(|bitmap| photo.transform(view, bitmap, from, to, scale))
    }

    pub fn gesture(&mut self, start: (i32, i32), end: (i32, i32), elapsed: Duration) -> Effect {
        let (dx, dy) = (end.0 - start.0, end.1 - start.1);
        let axis = if dx.abs() >= dy.abs() { dx } else { dy };
        let swipe = axis.abs() >= 40 && elapsed <= Duration::from_millis(700);
        let held = elapsed >= HOLD && dx.abs().max(dy.abs()) <= 12;
        if held && matches!(self.layout, Layout::Reader(_)) {
            if self.define_at(start) {
                return Effect::None;
            }
            // A hold that just missed a word must not turn the page instead.
            // Held presses on links, notes, and pictures still count as taps.
            let plain = self
                .reader
                .as_ref()
                .is_some_and(|reader| matches!(reader.overlay, Overlay::None));
            if plain
                && self.dictionary.is_some()
                && let Layout::Reader(layout) = &self.layout
                && matches!(
                    layout.at(end.0, end.1),
                    Some(reader::Action::Next | reader::Action::Previous)
                )
            {
                return Effect::None;
            }
        }
        match &self.layout {
            Layout::Library(layout) => {
                if axis.abs() >= 40 {
                    if self.library.menu.is_some() && dy >= 40 {
                        return self.back();
                    }
                    if self.library.menu.is_none() && !self.library.settings_open {
                        self.library.page = if axis < 0 {
                            (self.library.page + 1).min(layout.pages.saturating_sub(1))
                        } else {
                            self.library.page.saturating_sub(1)
                        };
                        self.state.page = self.library.page;
                    }
                    return Effect::None;
                }
                layout
                    .at(end.0, end.1)
                    .map_or(Effect::None, |action| self.library_action(action, elapsed))
            }
            Layout::Reader(layout) => {
                if self.viewing_photo() && axis.abs() > 8 {
                    let point = |(x, y): (i32, i32)| (x as f32, y as f32);
                    self.transform_photo(point(start), point(end), 1.0);
                    return Effect::None;
                }
                if layout.at(start.0, start.1) == Some(&reader::Action::Scrub) {
                    if let Some(reader) = self.reader.as_mut() {
                        reader.page = reader::scrub_page(end.0, reader.pages.len());
                        reader.scrub_preview = None;
                        self.record_position();
                    }
                    return Effect::None;
                }
                if swipe
                    && dx.abs() >= dy.abs()
                    && let Some(reader) = self.reader.as_mut()
                    && let Overlay::Define(lookup) = &mut reader.overlay
                {
                    // A sideways swipe turns the definition's pages, the way
                    // it turns the article's. The page label is only a tap
                    // target when there is a page to go to.
                    let more = layout.hits.iter().any(|(_, action)| {
                        matches!(action, reader::Action::Page(next) if *next > lookup.page)
                    });
                    if dx > 0 {
                        lookup.page = lookup.page.saturating_sub(1);
                    } else if more {
                        lookup.page += 1;
                    }
                    return Effect::None;
                }
                if swipe {
                    let close = self.reader.as_ref().is_some_and(|reader| {
                        matches!(
                            reader.overlay,
                            Overlay::Appearance(_)
                                | Overlay::Footnote { .. }
                                | Overlay::Link(_)
                                | Overlay::Define(_)
                                | Overlay::Menu
                        )
                    });
                    if close {
                        return if dy >= 40 { self.back() } else { Effect::None };
                    }
                    return self.turn(axis < 0);
                }
                layout
                    .at(end.0, end.1)
                    .filter(|action| {
                        if matches!(action, reader::Action::Image(_)) || self.viewing_photo() {
                            axis.abs() <= 8 && layout.at(start.0, start.1) == Some(*action)
                        } else {
                            true
                        }
                    })
                    .cloned()
                    .map_or(Effect::None, |action| self.reader_action(action))
            }
            Layout::Search(layout) => {
                if axis.abs() >= 40 {
                    return if swipe && start.1 >= search::RESULTS_TOP {
                        self.turn(axis < 0)
                    } else {
                        Effect::None
                    };
                }
                layout
                    .hit_at(end.0, end.1)
                    .map_or(Effect::None, |(_, action)| {
                        self.search_action(action, elapsed)
                    })
            }
        }
    }

    fn library_action(&mut self, action: library::Action, elapsed: Duration) -> Effect {
        use library::Action as A;
        match action {
            A::Tab(tab) => {
                self.library.tab = tab;
                self.library.page = 0;
                self.state.tab = tab as usize;
                self.state.page = 0;
            }
            A::Post(index)
                if elapsed >= Duration::from_millis(500)
                    && self
                        .library
                        .items()
                        .get(index)
                        .is_some_and(|item| !crate::content::is_local_id(item.id)) =>
            {
                self.library.menu = Some(Menu::Row(index))
            }
            A::Post(index) => {
                if let Some(item) = self.library.items().get(index) {
                    return self.open(item.id);
                }
            }
            A::Continue => {
                if let Some(item) = &self.library.continue_reading {
                    return self.open(item.id);
                }
            }
            A::Search => self
                .search
                .start(if self.library.connection == Connection::Online {
                    Scope::Posts
                } else {
                    Scope::Library
                }),
            A::MainMenu => self.library.menu = Some(Menu::Main),
            A::Close => return self.back(),
            A::Settings => {
                self.library.settings_open = true;
                self.library.menu = None;
            }
            A::Exit => return Effect::Exit,
            A::Refresh => {
                self.library.menu = None;
                return Effect::Refresh;
            }
            A::CancelDownload => return Effect::CancelDownload,
            A::SignIn => {
                self.library.menu = None;
                return Effect::SignIn;
            }
            A::Ignore => {}
            A::BulkDownload => {
                self.library.menu = None;
                return Effect::BulkDownload;
            }
            A::Save(index) => {
                if let Some(item) = self.library.items().get(index) {
                    let (id, saved) = (item.id, !item.saved);
                    self.set_saved(id, saved);
                    self.library.menu = None;
                    return Effect::Save(id, saved);
                }
            }
            A::Read(index) => {
                if let Some(item) = self.library.items().get(index) {
                    let state = self.state.posts.entry(item.id).or_default();
                    state.finished = !item.finished;
                    if state.finished {
                        state.fraction = 1.0;
                    } else {
                        state.fraction = 0.0;
                        state.position = Position::default();
                    }
                    self.apply_local_state();
                    self.library.menu = None;
                }
            }
            A::Download(index) => {
                if let Some(item) = self.library.items().get(index) {
                    return Effect::Download(item.id);
                }
            }
            A::Comments(index) => {
                if let Some(id) = self.library.items().get(index).map(|item| item.id) {
                    self.library.menu = None;
                    return Effect::Comments(id);
                }
            }
            A::Setting(index) => {
                let settings = &mut self.library.settings;
                match index {
                    0 => settings.thumbnails = !settings.thumbnails,
                    1 => settings.hide_media = !settings.hide_media,
                    2 | 5 => self.library.menu = Some(Menu::Setting(index)),
                    3 => settings.download_images = !settings.download_images,
                    6 => {
                        settings.sync_read_state = !settings.sync_read_state;
                        self.state.settings = settings.clone();
                        return Effect::Setting(index);
                    }
                    _ => return Effect::Setting(index),
                }
                self.state.settings = settings.clone();
            }
            A::SettingChoice(index, value) => {
                match index {
                    2 => self.library.settings.automatic_download = value,
                    5 => self.library.settings.full_refresh = value,
                    _ => {}
                }
                self.state.settings = self.library.settings.clone();
                self.library.menu = None;
            }
            A::Diagnostics => return Effect::Diagnostics,
        }
        Effect::None
    }

    fn search_action(&mut self, action: search_ui::Action, elapsed: Duration) -> Effect {
        use search_ui::Action as A;
        let request = match action {
            A::Back => return self.back(),
            A::Edit => {
                self.search.edit();
                None
            }
            A::Clear => {
                self.search.draft.clear();
                self.search.edit();
                None
            }
            A::Key(Key::Character(c)) => {
                self.search.type_char(c);
                None
            }
            A::Key(Key::Shift) => {
                self.search.shift = !self.search.shift;
                None
            }
            A::Key(Key::Symbols) => {
                self.search.symbols = !self.search.symbols;
                self.search.shift = false;
                None
            }
            A::Key(Key::Delete) => {
                self.search.delete(elapsed >= Duration::from_millis(500));
                None
            }
            A::Key(Key::Submit) => self.search.submit(),
            A::Recent(index) => self.search.use_recent(index),
            A::Scope(scope) => self.search.show_scope(scope),
            A::Row(index) => match self.search.visible().get(index) {
                Some(Row::Post(post)) => {
                    let id = post.id;
                    self.search.open_failed = false;
                    return self.open(id);
                }
                Some(Row::Publication(publication)) => {
                    self.search.show_publication(publication.clone())
                }
                None => None,
            },
            A::Turn(forward) => return self.turn(forward),
            A::Retry => self.search.retry(),
        };
        request.map_or(Effect::None, Effect::Search)
    }

    /// Opens the definition of the word at a point on the page. Returns
    /// false when there is no word there, or a card or menu is already open.
    pub fn define_at(&mut self, at: (i32, i32)) -> bool {
        // Only on a reading page. The library has its own long press.
        if !matches!(self.layout, Layout::Reader(_)) {
            return false;
        }
        let (Some(reader), Some(dictionary)) = (self.reader.as_mut(), self.dictionary.as_mut())
        else {
            return false;
        };
        if !matches!(reader.overlay, Overlay::None) {
            return false;
        }
        let Some(pressed) = reader::word_at(reader, at.0, at.1, &mut self.gfx.fonts) else {
            return false;
        };
        let mut found = dictionary
            .lookup(&pressed.text, pressed.starts_sentence)
            .or_else(|| dictionary.lookup(&pressed.part, pressed.starts_sentence));
        let (mut text, mut marks) = (pressed.text, pressed.marks);
        // Text with a dash or slash in it is usually two words. Look up the
        // touched one unless the whole thing is an entry, as "and/or" is.
        if found.is_none()
            && let Some((side, side_marks)) = pressed.side
        {
            found = dictionary.lookup(&side, false);
            (text, marks) = (side, side_marks);
        }
        let word = found
            .as_ref()
            .map_or_else(|| dictionary::clean(&text), |found| found.word.clone());
        reader.overlay = Overlay::Define(reader::Lookup {
            blocks: dictionary::blocks(found.as_ref(), &word),
            word,
            marks,
            page: 0,
        });
        true
    }

    fn reader_action(&mut self, action: reader::Action) -> Effect {
        use reader::Action as A;
        match action {
            A::Back => return self.leave_reader(),
            A::Close => return self.back(),
            A::Next => return self.turn(true),
            A::Previous => return self.turn(false),
            _ => {}
        }
        let Some(reader) = self.reader.as_mut() else {
            return Effect::None;
        };
        match action {
            A::Bars => {
                reader.overlay = Overlay::Bars {
                    origin: reader.page,
                }
            }
            A::Menu => reader.overlay = Overlay::Menu,
            A::KindleSettings => {
                reader.overlay = Overlay::None;
                return Effect::KindleSettings;
            }
            A::Appearance(tab) => {
                self.pinned.get_or_insert_with(|| reader.position());
                reader.overlay = Overlay::Appearance(tab);
            }
            A::FontList(page) => reader.overlay = Overlay::Fonts(page),
            A::Footnote(id) => reader.overlay = Overlay::Footnote { id, page: 0 },
            A::Page(page) => {
                if let Overlay::Footnote { id, .. } = reader.overlay {
                    reader.overlay = Overlay::Footnote { id, page };
                } else if let Overlay::Define(lookup) = &mut reader.overlay {
                    lookup.page = page;
                }
            }
            A::Link(url) => {
                if let Some(link) = substack_link(&url, &reader.article.url) {
                    return Effect::Follow(link);
                }
                reader.overlay = Overlay::Link(url);
            }
            A::External(url) => reader.overlay = Overlay::Link(url),
            A::Image(src) => {
                let image = reader
                    .article
                    .cover
                    .iter()
                    .chain(reader.article.blocks.iter().filter_map(|block| {
                        if let crate::content::Block::Image(image) = block {
                            Some(image)
                        } else {
                            None
                        }
                    }))
                    .find(|image| image.src == src);
                if let Some(image) = image {
                    reader.overlay = Overlay::Photo(reader::Photo::new(image.clone()));
                }
            }
            A::PhotoZoom => {
                if let Overlay::Photo(photo) = &mut reader.overlay {
                    if photo.zoomed() {
                        photo.fit();
                    } else {
                        photo.zoom_in();
                    }
                }
            }
            A::Save => {
                reader.saved = !reader.saved;
                let (id, saved) = (reader.article.id, reader.saved);
                self.set_saved(id, saved);
                return Effect::Save(id, saved);
            }
            A::Like => {
                reader.liked = !reader.liked;
                self.state.posts.entry(reader.article.id).or_default().liked = reader.liked;
                return Effect::Like(reader.article.id, reader.liked);
            }
            A::Download => return Effect::Download(reader.article.id),
            A::Comments => return Effect::Comments(reader.article.id),
            A::Scrub | A::Ignore => {}
            A::ServerJump => {
                reader.jump_to_server();
                self.record_position();
            }
            _ => {
                let position = self.pinned.unwrap_or_else(|| reader.position());
                reader.change_setting(
                    &action,
                    &mut self.gfx,
                    self.frame.logical_height(),
                    position,
                );
                if matches!(action, A::Font(_)) {
                    reader.overlay = Overlay::Appearance(reader::Aa::Text);
                }
                self.state.reading = reader.settings.clone();
                if matches!(action, A::Brightness(_) | A::Warmth(_)) {
                    return Effect::Light(reader.light, reader.warmth);
                }
                self.record_position();
            }
        }
        Effect::None
    }

    pub fn apply_device_theme(&mut self, dark: bool) {
        if self.state.reading.dark == dark {
            return;
        }
        if let Some(reader) = &self.reader {
            self.pinned.get_or_insert_with(|| reader.position());
            self.reader_action(reader::Action::Theme(dark));
        } else {
            self.state.reading.set_dark(dark);
        }
    }

    pub fn turn(&mut self, forward: bool) -> Effect {
        if self.viewing_photo() {
            return Effect::None;
        }
        if self.reader.is_none() && self.search.active && !self.search.editing {
            return self
                .search
                .turn(forward)
                .map_or(Effect::None, Effect::Search);
        }
        let Some(reader) = self.reader.as_mut() else {
            return Effect::None;
        };
        reader.overlay = Overlay::None;
        reader.preview = None;
        reader.server_progress = None;
        self.pinned = None;
        if !forward && reader.page == 0 {
            return self.leave_reader();
        }
        if forward && reader.page + 1 == reader.pages.len() {
            let id = reader.article.id;
            let next = self.next_item(id).map(|item| item.id);
            self.close_reader();
            if let Some(id) = next {
                self.state.posts.entry(id).or_default().position = Position::default();
                return self.open(id);
            }
            return Effect::None;
        }
        if forward {
            let elapsed = self.last_page_at.elapsed().as_secs_f32();
            if (3.0..=180.0).contains(&elapsed) && reader.pages[reader.page].words > 0 {
                let speed = reader.pages[reader.page].words as f32 * 60.0 / elapsed;
                self.state.wpm = (0.9 * self.state.wpm as f32 + 0.1 * speed)
                    .clamp(120.0, 500.0)
                    .round() as u32;
                reader.wpm = self.state.wpm;
                self.library.reading_speed = self.state.wpm;
            }
            reader.page += 1;
        } else {
            reader.page -= 1;
        }
        self.last_page_at = Instant::now();
        self.record_position();
        Effect::None
    }
}

fn substack_link(url: &str, publication: &str) -> Option<String> {
    let publication = url::Url::parse(publication).ok()?;
    let url = publication.join(url).ok()?;
    let host = url.host_str()?;
    (url.scheme() == "https"
        && url.path().starts_with("/p/")
        && (host == publication.host_str()?
            || host == "substack.com"
            || host.ends_with(".substack.com")))
    .then(|| url.into())
}
