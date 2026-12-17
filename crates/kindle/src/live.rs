use kstack_core::{
    app::{App, Effect},
    content::{Article, Block, is_local_id},
    feed::Feed,
    gfx::{Bitmap, Frame, Rect},
    model::{Connection, Library, Tab},
    queue::{Change, Entry, Queue},
    search::{self, Batch, Failure, Query, Request, Row},
    store,
    ui::{
        auth::{self, Action, Auth, Screen},
        comments::{self, Comment, Comments},
        components::Painter,
    },
};
pub(crate) use kstack_kindle::picture::path as picture_path;
use kstack_kindle::{
    api::Client,
    local, math,
    picture::{self, Size},
    sync,
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use std::{
    collections::{HashSet, VecDeque},
    io::{self, Read},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Response, Server, StatusCode};

const BASE: &str = "/mnt/us/kstack";
const PORT: u16 = 8377;
const FOR_YOU_REQUESTS: u8 = 5;
const FOR_YOU_ARTICLES: usize = 15;

type Outcome<T> = Result<T, String>;

enum Job {
    Start,
    Feed(Tab, Option<String>, bool),
    Article {
        id: u64,
        download: bool,
        images: bool,
        refresh_preview: bool,
    },
    Send(String),
    Complete(String, String),
    Import(String, Sender<bool>),
    Clear,
    StopReadSync,
    Change(u64, Change),
    Flush,
    Comments(u64, Option<String>),
    Thumbnails(Vec<String>),
    Photo(String),
    Follow(String),
    Expiry,
    Sync,
}

enum Done {
    Session(Outcome<bool>),
    Feed(Tab, bool, Outcome<Feed>),
    Article(u64, bool, Outcome<Article>),
    Image(String, Bitmap),
    Download(u64, bool),
    Sent(Outcome<()>),
    SignedIn(Outcome<()>),
    Comments(Outcome<Vec<Comment>>),
    Linked(String, Outcome<Article>),
    Expiry(bool),
    Search(Request, Outcome<Batch>),
    Imports(Vec<u64>),
}

enum Background {
    Thumbnail(String),
    Photo(String),
    /// Fetch a picture into the cache without showing it.
    Prefetch(String),
    DownloadPhotos {
        id: u64,
        urls: VecDeque<String>,
        complete: bool,
    },
}

struct OpenRequest {
    id: u64,
    online: bool,
    refresh_preview: bool,
}

struct Opening {
    id: u64,
    since: Instant,
}

enum Panel {
    Diagnostics(usize),
    Storage,
    ConfirmClear,
    ConfirmSignOut,
}

struct DownloadBatch {
    waiting: VecDeque<u64>,
    current: Option<u64>,
    total: usize,
    finished: usize,
    automatic: bool,
}

struct ForYouLoad {
    first_count: usize,
    remaining: u8,
}

struct SearchWorker {
    requests: Sender<(Request, bool)>,
    generation: Arc<AtomicU64>,
}

impl SearchWorker {
    fn spawn(done: Sender<Done>) -> Self {
        let (requests, incoming) = mpsc::channel::<(Request, bool)>();
        let generation = Arc::new(AtomicU64::new(0));
        let latest = generation.clone();
        thread::spawn(move || {
            let mut client = Client::for_search();
            while let Ok((request, hide_media)) = incoming.recv() {
                if latest.load(Ordering::Relaxed) != request.generation {
                    continue;
                }
                let _ = client.load_session();
                let result = kstack_kindle::search::fetch(&mut client, &request.query, hide_media);
                if latest.load(Ordering::Relaxed) == request.generation {
                    let _ = done.send(Done::Search(request, result));
                }
            }
        });
        Self {
            requests,
            generation,
        }
    }
}

pub struct Live {
    jobs: Sender<Job>,
    cache: Sender<OpenRequest>,
    search: SearchWorker,
    search_covers: Vec<String>,
    done: Receiver<Done>,
    auth: Option<Auth>,
    hits: Vec<(Rect, Action)>,
    handoff: Option<Handoff>,
    feeds: [Feed; Tab::COUNT],
    imports: Vec<kstack_core::model::ListItem>,
    feed_pending: [bool; Tab::COUNT],
    warmed_feed: [bool; Tab::COUNT],
    for_you_load: Option<ForYouLoad>,
    advance_page: Option<(Tab, usize)>,
    pending_downloads: HashSet<u64>,
    pending_opens: HashSet<u64>,
    deferred: Option<Feed>,
    first_draw: Instant,
    touched: bool,
    signed_in: bool,
    startup_reads: Option<Queue>,
    open: Option<Opening>,
    comments: Option<Comments>,
    comment_layout: Option<comments::Layout>,
    panel: Option<Panel>,
    last_progress: Option<(u64, Instant)>,
    last_auto_download: Option<Instant>,
    batch: Option<DownloadBatch>,
    link_from: Option<u64>,
}

impl Live {
    pub fn new(app: &mut App) -> Self {
        let (jobs, incoming) = mpsc::channel();
        let (outgoing, done) = mpsc::channel();
        let (cache, cached_requests) = mpsc::channel();
        let cache_jobs = jobs.clone();
        let cache_done = outgoing.clone();
        let search = SearchWorker::spawn(outgoing.clone());
        thread::spawn(move || cache_worker(cached_requests, cache_jobs, cache_done));
        thread::spawn(move || worker(incoming, outgoing));
        let feeds = std::array::from_fn(|index| {
            store::read(&feed_path(Tab::ALL[index])).unwrap_or_default()
        });
        Self::with_workers(app, jobs, cache, search, done, feeds)
    }

    fn with_workers(
        app: &mut App,
        jobs: Sender<Job>,
        cache: Sender<OpenRequest>,
        search: SearchWorker,
        done: Receiver<Done>,
        feeds: [Feed; Tab::COUNT],
    ) -> Self {
        app.library = Library {
            lists: std::array::from_fn(|index| feeds[index].items.clone()),
            more_posts: std::array::from_fn(|index| feeds[index].cursor.is_some()),
            tab: Tab::from_index(app.state.tab),
            page: app.state.page,
            settings: app.state.settings.clone(),
            reading_speed: app.state.wpm,
            ..std::mem::take(&mut app.library)
        };
        app.images.clear();
        app.articles.clear();
        app.thumbnails = None;
        let imports = local::rows();
        app.library.lists[Tab::Saved as usize].splice(0..0, imports.iter().cloned());
        let _ = jobs.send(Job::Start);
        let open = app.state.current;
        let mut live = Self {
            jobs,
            cache,
            search,
            search_covers: Vec::new(),
            done,
            auth: None,
            hits: Vec::new(),
            handoff: None,
            feeds,
            imports,
            feed_pending: [false; Tab::COUNT],
            warmed_feed: [false; Tab::COUNT],
            for_you_load: None,
            advance_page: None,
            pending_downloads: HashSet::new(),
            pending_opens: HashSet::new(),
            deferred: None,
            first_draw: Instant::now(),
            touched: false,
            signed_in: false,
            startup_reads: Some(Queue::default()),
            open: None,
            comments: None,
            comment_layout: None,
            panel: None,
            last_progress: None,
            last_auto_download: None,
            batch: None,
            link_from: None,
        };
        live.forget_missing_imports(app);
        if let Some(id) = open {
            live.open(id, app.library.connection == Connection::Online, false);
        }
        live
    }

    pub fn showing_auth(&self) -> bool {
        self.auth.is_some() || self.comments.is_some() || self.panel.is_some()
    }

    pub fn draw_auth(&mut self, app: &mut App) {
        if !self.showing_auth() {
            return;
        }
        let mut frame = Frame::new(app.frame.width, app.frame.height);
        if let Some(auth) = &self.auth {
            self.hits = auth::render(&mut frame, &mut app.gfx, auth);
        } else if let Some(comments) = &self.comments {
            self.comment_layout = Some(comments::render(
                &mut frame,
                &mut app.gfx,
                comments,
                &app.library,
            ));
        } else if let Some(panel) = &self.panel {
            draw_panel(&mut frame, &mut app.gfx, panel, app.driver_dark);
        }
        let theme = if !app.state.reading.dark {
            kstack_core::gfx::Theme::Light
        } else if app.driver_dark {
            kstack_core::gfx::Theme::DriverDark
        } else {
            kstack_core::gfx::Theme::Dark
        };
        frame.finish(theme, false);
        app.frame = frame;
    }

    pub fn touch(&mut self) {
        self.touched = true;
    }

    pub fn auth_tap(&mut self, app: &mut App, start: (i32, i32), position: (i32, i32)) -> Effect {
        if let (Some(view), Some(layout)) = (&mut self.comments, &self.comment_layout) {
            let (dx, dy) = (position.0 - start.0, position.1 - start.1);
            let axis = if dx.abs() >= dy.abs() { dx } else { dy };
            if axis.abs() >= 40 {
                view.page = if axis < 0 {
                    (view.page + 1).min(layout.pages - 1)
                } else {
                    view.page.saturating_sub(1)
                };
            } else if let Some((_, action)) = layout
                .hits
                .iter()
                .find(|(rect, _)| rect.contains(position.0, position.1))
            {
                match *action {
                    comments::Action::Back => {
                        if view.back() {
                            self.comments = None;
                        }
                    }
                    comments::Action::Sort(newest) => {
                        view.newest = newest;
                        view.page = 0;
                    }
                    comments::Action::Thread(index) => {
                        view.root = Some(index);
                        view.page = 0;
                    }
                }
            }
            return Effect::None;
        }
        if let Some(panel) = &mut self.panel {
            if position.0 < 60 && position.1 < 92 {
                self.panel = None;
            } else {
                match panel {
                    Panel::Diagnostics(page) => {
                        if position.1 > 740 {
                            if position.0 < 158 {
                                *page = page.saturating_sub(1);
                            } else {
                                *page = (*page + 1).min(8);
                            }
                        } else if position.1 > 94 && position.1 < 155 {
                            app.driver_dark = !app.driver_dark;
                            app.state.driver_dark = app.driver_dark;
                        }
                    }
                    Panel::Storage if position.1 > 168 && position.1 < 242 => {
                        self.panel = Some(Panel::ConfirmClear)
                    }
                    Panel::ConfirmSignOut if position.1 > 216 && position.1 < 288 => {
                        let _ = self.jobs.send(Job::Clear);
                        self.panel = None;
                    }
                    Panel::ConfirmClear
                        if position.1 > 216
                            && position.1 < 288
                            && self.pending_downloads.is_empty()
                            && self.pending_opens.is_empty() =>
                    {
                        for dir in ["posts", "img", "detail"] {
                            let _ = std::fs::remove_dir_all(Path::new(BASE).join("data").join(dir));
                        }
                        app.images.clear();
                        app.articles.clear();
                        for post in app.state.posts.values_mut() {
                            post.downloaded = false;
                        }
                        for item in app.library.lists.iter_mut().flatten() {
                            item.downloaded = false;
                        }
                        self.panel = Some(Panel::Storage);
                    }
                    _ => {}
                }
            }
            return Effect::None;
        }

        let Some(action) = self
            .hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(position.0, position.1))
            .map(|(_, action)| action.clone())
        else {
            return Effect::None;
        };
        let Some(auth) = self.auth.as_mut() else {
            return Effect::None;
        };
        match action {
            Action::Exit => return Effect::Exit,
            Action::Handoff | Action::Restart => {
                auth.screen = Screen::Handoff;
                self.start_handoff();
            }
            Action::Email => {
                self.handoff = None;
                auth.screen = Screen::Email;
                auth.error = None;
                auth.code.clear();
                auth.working = false;
            }
            Action::Send | Action::Resend => {
                if !auth.working
                    && auth.email.contains('@')
                    && !auth.email.chars().any(char::is_whitespace)
                {
                    auth.working = true;
                    auth.error = None;
                    let _ = self.jobs.send(Job::Send(auth.email.clone()));
                } else if !auth.working {
                    auth.error = Some("Enter the email you use for Substack.".into());
                }
            }
            Action::Key(key)
                if auth.screen == Screen::Code && !auth.working && auth.code.len() < 6 =>
            {
                auth.code.push(key);
                if auth.code.len() == 6 {
                    auth.working = true;
                    let _ = self
                        .jobs
                        .send(Job::Complete(auth.email.clone(), auth.code.clone()));
                }
            }
            Action::Key(key) if auth.screen == Screen::Email && auth.email.len() < 254 => {
                auth.email.push(key);
                auth.shift = false;
            }
            Action::Delete if !auth.working => {
                if auth.screen == Screen::Code {
                    auth.code.pop();
                } else {
                    auth.email.pop();
                }
            }
            Action::Shift => auth.shift = !auth.shift,
            Action::Symbols => auth.symbols = !auth.symbols,
            _ => {}
        }
        Effect::None
    }

    pub fn effect(&mut self, app: &mut App, effect: &Effect) {
        self.search
            .generation
            .store(app.search.generation(), Ordering::Relaxed);
        if let Effect::Search(request) = effect {
            self.start_search(app, request);
        }
        self.queue_search_covers(app);
        if let Effect::Follow(url) = effect {
            self.link_from = app.reader.as_ref().map(|reader| reader.article.id);
            let _ = self.jobs.send(Job::Follow(url.clone()));
            return;
        }
        match *effect {
            Effect::Save(id, saved) => self.change(id, Change::Saved(saved)),
            Effect::Like(id, liked) => self.change(id, Change::Liked(liked)),
            Effect::Comments(id) => {
                if is_local_id(id) {
                    return;
                }
                let host = app
                    .articles
                    .get(&id)
                    .and_then(|article| url::Url::parse(&article.url).ok())
                    .filter(|url| url.scheme() == "https")
                    .and_then(|url| url.host_str().map(str::to_owned));
                let _ = self.jobs.send(Job::Comments(id, host));
            }
            Effect::Diagnostics => self.panel = Some(Panel::Diagnostics(0)),
            Effect::SignIn => self.open_auth(),
            Effect::Setting(6) if !app.state.settings.sync_read_state => {
                if let Some(pending) = &mut self.startup_reads {
                    pending.0.clear();
                }
                let _ = self.jobs.send(Job::StopReadSync);
            }
            Effect::Setting(4) => self.panel = Some(Panel::Storage),
            Effect::Open(id) => {
                let online = app.library.connection == Connection::Online;
                self.open(id, online, online);
            }
            Effect::Refresh => {
                if app.library.connection == Connection::WifiOff {
                    let enabled = Command::new("lipc-set-prop")
                        .args(["com.lab126.cmd", "wirelessEnable", "1"])
                        .status()
                        .is_ok_and(|status| status.success());
                    if !enabled {
                        return;
                    }
                    app.library.connection = Connection::Offline;
                    let jobs = self.jobs.clone();
                    thread::spawn(move || restart_when_wifi_connects(jobs));
                    return;
                }
                if !self.signed_in {
                    let _ = self.jobs.send(Job::Start);
                } else if app.library.tab == Tab::ForYou && app.reader.is_none() {
                    self.start_for_you(app, None);
                } else if let Some(feed) = self.deferred.take() {
                    self.apply_feed(app, Tab::Inbox, feed);
                    app.library.page = 0;
                } else {
                    self.request_feeds(app.library.settings.hide_media);
                }
            }
            Effect::Download(id) => {
                if is_local_id(id) {
                    return;
                }
                if app.state.posts.get(&id).is_some_and(|post| post.downloaded) {
                    let _ = std::fs::remove_file(post_path(id));
                    app.state.posts.entry(id).or_default().downloaded = false;
                    for item in app
                        .library
                        .lists
                        .iter_mut()
                        .flatten()
                        .filter(|item| item.id == id)
                    {
                        item.downloaded = false;
                    }
                } else {
                    self.download(
                        id,
                        app.library.settings.download_images,
                        app.library.connection == Connection::Online,
                    );
                }
            }
            Effect::BulkDownload => {
                let ids = app.library.lists[..2]
                    .iter()
                    .flatten()
                    .map(|item| item.id)
                    .collect();
                self.start_batch(app, ids, false);
            }
            Effect::CancelDownload => {
                self.batch = None;
                app.library.downloads = None;
            }
            Effect::Setting(7) if self.auth.is_none() => {
                if self.signed_in {
                    self.panel = Some(Panel::ConfirmSignOut);
                } else {
                    self.open_auth();
                }
            }
            _ => {}
        }
    }

    fn start_search(&self, app: &mut App, request: &Request) {
        if let Query::Library(query) = &request.query {
            let offline = app.library.connection != Connection::Online;
            let mut batch = search::library_matches(&app.library, &app.state, query, |id| {
                !offline
                    || is_local_id(id)
                    || app.articles.contains_key(&id)
                    || post_path(id).is_file()
            });
            if offline {
                for row in &mut batch.rows {
                    if let Row::Post(post) = row {
                        post.downloaded = true;
                    }
                }
            }
            app.search.complete(request, Ok(batch));
        } else if app.library.connection == Connection::WifiOff {
            app.search.complete(request, Err(Failure::Offline));
        } else if self
            .search
            .requests
            .send((request.clone(), app.library.settings.hide_media))
            .is_err()
        {
            app.search.complete(request, Err(Failure::Unavailable));
        }
    }

    fn queue_search_covers(&mut self, app: &App) {
        if !app.search.active
            || app.search.editing
            || app.reader.is_some()
            || app.library.connection != Connection::Online
            || !app.library.settings.thumbnails
        {
            return;
        }
        let urls: Vec<_> = app
            .search
            .visible()
            .iter()
            .filter_map(Row::cover)
            .map(str::to_owned)
            .collect();
        if urls == self.search_covers {
            return;
        }
        self.search_covers = urls;
        let missing: Vec<_> = self
            .search_covers
            .iter()
            .filter(|url| !app.images.contains_key(&format!("thumb:{url}")))
            .cloned()
            .collect();
        if !missing.is_empty() {
            let _ = self.jobs.send(Job::Thumbnails(missing));
        }
    }

    fn change(&self, id: u64, change: Change) {
        if is_local_id(id) {
            return;
        }
        let _ = self.jobs.send(Job::Change(id, change));
        if self.signed_in {
            let _ = self.jobs.send(Job::Flush);
        }
    }

    fn read_change(&mut self, id: u64, change: Change) {
        if is_local_id(id) {
            return;
        }
        if self.signed_in {
            self.change(id, change);
        } else if let Some(pending) = &mut self.startup_reads {
            pending.push(id, change);
        }
    }

    pub fn reading(&mut self, app: &App, old: Option<(u64, usize)>, current: Option<(u64, usize)>) {
        if let Some((id, _)) = current
            && old.is_none_or(|(previous, _)| previous != id)
            && let Some(row) = app.library.lists[Tab::History as usize]
                .iter()
                .find(|row| row.id == id)
        {
            self.feeds[Tab::History as usize].remember_open(row.clone());
            let _ = store::write(&feed_path(Tab::History), &self.feeds[Tab::History as usize]);
        }
        if old == current
            || !app.state.settings.sync_read_state
            || (!self.signed_in && self.startup_reads.is_none())
        {
            return;
        }
        if let Some((id, _)) = old {
            let left = current.is_none_or(|(active, _)| active != id);
            let due = self
                .last_progress
                .is_none_or(|(last, at)| last != id || at.elapsed() >= Duration::from_secs(30));
            if (left || due)
                && let Some(post) = app.state.posts.get(&id)
            {
                self.read_change(id, Change::Position(post.fraction));
                self.last_progress = Some((id, Instant::now()));
                if post.finished {
                    self.read_change(id, Change::Seen);
                }
            }
        }
        if let Some((id, _)) = current
            && old.is_none_or(|(previous, _)| previous != id)
        {
            self.read_change(id, Change::Seen);
        }
    }

    pub fn auto_download(&mut self, app: &mut App) {
        let mode = app.library.settings.automatic_download;
        if mode == 0
            || self.batch.is_some()
            || !self.signed_in
            || app.library.connection != Connection::Online
            || app.library.battery < 15
            || self
                .last_auto_download
                .is_some_and(|previous| previous.elapsed() < Duration::from_secs(3600))
        {
            return;
        }
        self.last_auto_download = Some(Instant::now());
        let inbox = if mode == 2 { 20 } else { 0 };
        let ids: Vec<_> = app.library.lists[1]
            .iter()
            .chain(app.library.lists[0].iter().take(inbox))
            .map(|item| item.id)
            .collect();
        self.start_batch(app, ids, true);
    }

    fn start_batch(&mut self, app: &mut App, ids: Vec<u64>, automatic: bool) {
        let mut seen = HashSet::new();
        let waiting: VecDeque<_> = ids
            .into_iter()
            .filter(|id| {
                seen.insert(*id)
                    && !is_local_id(*id)
                    && !app.state.posts.get(id).is_some_and(|post| post.downloaded)
                    && !self.pending_downloads.contains(id)
            })
            .collect();
        if waiting.is_empty() {
            return;
        }
        let total = waiting.len();
        self.batch = Some(DownloadBatch {
            waiting,
            current: None,
            total,
            finished: 0,
            automatic,
        });
        self.advance_batch(app, None);
    }

    fn advance_batch(&mut self, app: &mut App, finished: Option<u64>) {
        let Some(batch) = &mut self.batch else {
            return;
        };
        if finished.is_some() && batch.current != finished {
            return;
        }
        if finished.is_some() {
            batch.finished += 1;
        }
        if batch.automatic && app.library.battery < 15 {
            self.batch = None;
            app.library.downloads = None;
            return;
        }
        if let Some(id) = batch.waiting.pop_front() {
            batch.current = Some(id);
            app.library.downloads = Some((batch.finished + 1, batch.total));
            self.download(
                id,
                app.library.settings.download_images,
                app.library.connection == Connection::Online,
            );
        } else {
            self.batch = None;
            app.library.downloads = None;
        }
    }

    pub fn library_gesture(&mut self, app: &mut App, forward: bool, stayed_on_page: bool) {
        self.load_for_you_if_empty(app);
        if !forward || app.library.connection != Connection::Online {
            self.advance_page = None;
            return;
        }
        let tab = app.library.tab;
        let page = app.library.page;
        let pages = kstack_core::ui::library::page_count(&app.library);
        if page + 2 >= pages {
            self.next_feed(app, tab);
        }
        if stayed_on_page && page + 1 == pages && app.library.loading_posts[tab as usize] {
            self.advance_page = Some((tab, page));
        } else {
            self.advance_page = None;
        }
    }

    fn next_feed(&mut self, app: &mut App, tab: Tab) {
        let i = tab as usize;
        if tab == Tab::ForYou {
            if let Some(cursor) = self.feeds[i].cursor.clone() {
                self.start_for_you(app, Some(cursor));
            }
            return;
        }
        if self.signed_in
            && (tab != Tab::Inbox || self.deferred.is_none())
            && let Some(cursor) = self.feeds[i].cursor.clone()
            && self.queue_feed(tab, Some(cursor), app.library.settings.hide_media)
        {
            app.library.loading_posts[i] = true;
        }
    }

    fn load_for_you_if_empty(&mut self, app: &mut App) {
        let i = Tab::ForYou as usize;
        if app.library.tab == Tab::ForYou
            && app.reader.is_none()
            && app.library.connection == Connection::Online
            && !self.warmed_feed[i]
            && self.feeds[i].items.is_empty()
        {
            self.start_for_you(app, self.feeds[i].cursor.clone());
        }
    }

    fn start_for_you(&mut self, app: &mut App, cursor: Option<String>) {
        let i = Tab::ForYou as usize;
        let append = cursor.is_some();
        if !self.signed_in || !self.queue_feed(Tab::ForYou, cursor, true) {
            return;
        }
        self.warmed_feed[i] = true;
        self.for_you_load = Some(ForYouLoad {
            first_count: if append { self.feeds[i].items.len() } else { 0 },
            remaining: FOR_YOU_REQUESTS - 1,
        });
        app.library.loading_posts[i] = true;
        app.library.for_you_error = false;
        if !append {
            app.library.page = 0;
            app.state.page = 0;
        }
    }

    fn continue_for_you(&mut self, app: &mut App) {
        let Some(mut load) = self.for_you_load.take() else {
            return;
        };
        let i = Tab::ForYou as usize;
        // Many pages contain only Notes. Ask for one page at a time so the
        // worker can handle other requests between pages.
        if app.library.tab == Tab::ForYou
            && app.reader.is_none()
            && self.open.is_none()
            && load.remaining > 0
            && self.feeds[i].items.len().saturating_sub(load.first_count) < FOR_YOU_ARTICLES
            && let Some(cursor) = self.feeds[i].cursor.clone()
            && self.queue_feed(Tab::ForYou, Some(cursor), true)
        {
            load.remaining -= 1;
            self.for_you_load = Some(load);
            app.library.loading_posts[i] = true;
        }
    }

    fn apply_feed(&mut self, app: &mut App, tab: Tab, mut feed: Feed) {
        if tab == Tab::History {
            for row in &app.library.lists[Tab::History as usize] {
                if app
                    .state
                    .posts
                    .get(&row.id)
                    .is_some_and(|post| post.opened_at != 0 && post.opened_at == row.opened_at)
                {
                    feed.remember_open(row.clone());
                }
            }
            feed.items
                .sort_by_key(|item| std::cmp::Reverse(item.opened_at));
        }
        app.library.more_posts[tab as usize] = feed.cursor.is_some();
        app.library.lists[tab as usize] = feed.items.clone();
        if tab == Tab::Saved {
            app.library.lists[Tab::Saved as usize].splice(0..0, self.imports.iter().cloned());
        }
        if tab == Tab::ForYou {
            let saved: HashSet<_> = app.library.lists[Tab::Saved as usize]
                .iter()
                .map(|item| item.id)
                .collect();
            for item in &mut app.library.lists[tab as usize] {
                item.saved |= saved.contains(&item.id);
            }
        }
        for item in &mut app.library.lists[tab as usize] {
            if let Some(state) = app.state.posts.get(&item.id) {
                item.downloaded |= state.downloaded;
                item.fraction = item.fraction.max(state.fraction);
                item.finished |= state.finished;
                if let Some(saved) = state.saved {
                    item.saved = saved;
                }
            }
        }
        if tab == Tab::Inbox {
            app.library.new_count = 0;
        }
        if app.library.settings.thumbnails && tab == app.library.tab {
            let start = app.library.page * 5;
            let covers = app.library.lists[tab as usize]
                .iter()
                .skip(start)
                .take(5)
                .filter_map(|item| item.cover_url.as_ref())
                .filter(|src| !app.images.contains_key(&format!("thumb:{src}")))
                .cloned()
                .collect::<Vec<_>>();
            if !covers.is_empty() {
                let _ = self.jobs.send(Job::Thumbnails(covers));
            }
        }
        self.feeds[tab as usize] = feed;
        let _ = store::write(&feed_path(tab), &self.feeds[tab as usize]);
    }

    fn open(&mut self, id: u64, online: bool, refresh_preview: bool) {
        if !self.open.as_ref().is_some_and(|open| open.id == id) {
            self.open = Some(Opening {
                id,
                since: Instant::now(),
            });
        }
        if self.pending_opens.insert(id)
            && self
                .cache
                .send(OpenRequest {
                    id,
                    online,
                    refresh_preview,
                })
                .is_err()
        {
            self.pending_opens.remove(&id);
            self.open = None;
        }
    }

    pub fn cancel_open(&mut self, app: &mut App) {
        self.open = None;
        app.library.opening_post = false;
    }

    fn download(&mut self, id: u64, images: bool, refresh_preview: bool) {
        if self.pending_downloads.insert(id) {
            let _ = self.jobs.send(Job::Article {
                id,
                download: true,
                images,
                refresh_preview,
            });
        }
    }

    fn queue_feed(&mut self, tab: Tab, cursor: Option<String>, hide_media: bool) -> bool {
        let pending = &mut self.feed_pending[tab as usize];
        if *pending || self.jobs.send(Job::Feed(tab, cursor, hide_media)).is_err() {
            return false;
        }
        *pending = true;
        true
    }

    fn request_feeds(&mut self, hide_media: bool) {
        for tab in [Tab::Inbox, Tab::Saved, Tab::History] {
            self.queue_feed(tab, None, hide_media);
        }
        let _ = self.jobs.send(Job::Sync);
    }

    /// Puts the imported articles back at the front of Saved after they change on disk.
    fn reload_imports(&mut self, app: &mut App) {
        self.imports = local::rows();
        let saved = &mut app.library.lists[Tab::Saved as usize];
        saved.retain(|item| !is_local_id(item.id));
        saved.splice(0..0, self.imports.iter().cloned());
        for item in saved.iter_mut().take(self.imports.len()) {
            if let Some(state) = app.state.posts.get(&item.id) {
                item.fraction = item.fraction.max(state.fraction);
                item.finished |= state.finished;
            }
        }
        self.forget_missing_imports(app);
    }

    /// Drops the History rows and reading state of imported articles whose
    /// files are gone. Such a row would open nothing.
    fn forget_missing_imports(&mut self, app: &mut App) {
        let reading = app.reader.as_ref().map(|reader| reader.article.id);
        let gone = |id: u64| {
            is_local_id(id) && reading != Some(id) && !self.imports.iter().any(|item| item.id == id)
        };
        for list in &mut app.library.lists {
            list.retain(|item| !gone(item.id));
        }
        app.state.posts.retain(|id, _| !gone(*id));
        let history = &self.feeds[Tab::History as usize];
        if history.items.iter().any(|item| gone(item.id)) {
            let mut kept = history.clone();
            kept.items.retain(|item| !gone(item.id));
            let _ = store::write(&feed_path(Tab::History), &kept);
            self.feeds[Tab::History as usize] = kept;
        }
    }

    fn open_auth(&mut self) {
        self.auth = Some(Auth::default());
        self.start_handoff();
    }

    fn start_handoff(&mut self) {
        self.handoff = None;
        let Some(auth) = self.auth.as_mut() else {
            return;
        };
        auth.address = None;
        auth.pin = None;
        auth.error = None;
        match Handoff::start(self.jobs.clone()) {
            Ok(server) => {
                auth.address = Some(server.address.clone());
                auth.pin = Some(server.pin);
                self.handoff = Some(server);
            }
            Err(error) => auth.error = Some(error),
        }
    }

    pub fn poll(&mut self, app: &mut App) -> bool {
        let mut changed = false;
        if self
            .handoff
            .as_ref()
            .is_some_and(|server| server.finished.load(Ordering::Relaxed))
        {
            self.handoff = None;
            if let Some(auth) = self.auth.as_mut() {
                auth.address = None;
                auth.pin = None;
                changed = true;
            }
        }
        while let Ok(result) = self.done.try_recv() {
            // A cached article can open before the server checks the stored
            // session. Only send these reads if that same session still works.
            if let Done::Session(status) = &result
                && let Some(pending) = self.startup_reads.take()
            {
                if matches!(status, Ok(true)) && app.state.settings.sync_read_state {
                    for entry in pending.0 {
                        let _ = self.jobs.send(Job::Change(entry.id, entry.change));
                    }
                } else {
                    self.last_progress = None;
                }
            }
            if let Done::Feed(tab, _, response) = &result {
                self.feed_pending[*tab as usize] = false;
                app.library.loading_posts[*tab as usize] = false;
                if response.is_err()
                    && self
                        .advance_page
                        .is_some_and(|(pending, _)| pending == *tab)
                {
                    self.advance_page = None;
                }
            }
            match result {
                Done::Session(Ok(true)) | Done::SignedIn(Ok(())) => {
                    self.signed_in = true;
                    self.auth = None;
                    self.handoff = None;
                    app.library.account_label = Some("Substack".into());
                    app.library.connection = Connection::Online;
                    self.request_feeds(app.library.settings.hide_media);
                    self.load_for_you_if_empty(app);
                    let _ = self.jobs.send(Job::Flush);
                    let _ = self.jobs.send(Job::Expiry);
                }
                Done::Expiry(expiring) => app.library.session_expiring = expiring,
                Done::Session(Ok(false)) => {
                    // Articles from the owner's site do not need a Substack account.
                    let _ = self.jobs.send(Job::Sync);
                    self.signed_in = false;
                    app.library.account_label = None;
                    app.library.session_expiring = false;
                    if app.library.lists.iter().all(Vec::is_empty) {
                        self.open_auth();
                    }
                }
                Done::Session(Err(_)) => {
                    if app.library.connection != Connection::WifiOff {
                        app.library.connection = Connection::Offline;
                    }
                    if app.library.lists.iter().all(Vec::is_empty) {
                        self.open_auth();
                    }
                }
                Done::Feed(tab, append, Ok(feed)) => {
                    app.library.connection = Connection::Online;
                    if tab == Tab::Inbox && !append {
                        app.library.last_refresh = Some("Updated just now".into());
                    }
                    let mut merged = if tab == Tab::ForYou && !append {
                        Feed::default()
                    } else {
                        self.feeds[tab as usize].clone()
                    };
                    let first = merged.items.is_empty();
                    let count = feed
                        .items
                        .iter()
                        .filter(|item| !merged.items.iter().any(|old| old.id == item.id))
                        .count();
                    if append {
                        merged.append(feed);
                    } else {
                        merged.merge_first(feed);
                    }
                    if tab == Tab::Inbox
                        && !first
                        && !append
                        && count > 0
                        && (self.touched || self.first_draw.elapsed() >= Duration::from_secs(5))
                    {
                        self.deferred = Some(merged);
                        app.library.new_count = count.min(u32::MAX as usize) as u32;
                    } else {
                        self.apply_feed(app, tab, merged);
                    }
                    if tab == Tab::ForYou {
                        self.continue_for_you(app);
                    }
                    if append
                        && let Some((pending, page)) = self.advance_page
                        && pending == tab
                    {
                        if app.library.tab == tab
                            && app.library.page == page
                            && app.library.menu.is_none()
                            && !app.library.settings_open
                            && app.reader.is_none()
                            && !app.search.active
                            && !self.showing_auth()
                            && page + 1 < kstack_core::ui::library::page_count(&app.library)
                        {
                            app.library.page += 1;
                            app.state.page = app.library.page;
                            self.advance_page = None;
                        } else if !self.feed_pending[tab as usize] {
                            self.advance_page = None;
                        }
                    }
                    let i = tab as usize;
                    if !append && tab != Tab::History && !self.warmed_feed[i] {
                        self.warmed_feed[i] = true;
                        if self.feeds[i].items.len() < 25 {
                            self.next_feed(app, tab);
                        }
                    }
                    if tab == Tab::Saved && !append {
                        self.auto_download(app);
                    }
                }
                Done::Feed(Tab::ForYou, _, Err(_)) => {
                    self.for_you_load = None;
                    app.library.for_you_error = true;
                }
                Done::Feed(_, _, Err(error)) if error.starts_with("HTTP 401") => {
                    self.signed_in = false;
                    self.open_auth();
                }
                Done::Feed(Tab::Inbox, false, Err(_)) => {
                    if app.library.connection != Connection::WifiOff {
                        app.library.connection = Connection::Offline;
                    }
                }
                Done::Feed(_, _, Err(_)) => {}
                Done::Article(id, download, Err(error)) if error.starts_with("HTTP 401") => {
                    if download {
                        self.pending_downloads.remove(&id);
                    } else {
                        self.pending_opens.remove(&id);
                        self.open.take_if(|open| open.id == id);
                    }
                    self.batch = None;
                    app.library.downloads = None;
                    self.signed_in = false;
                    self.open_auth();
                }
                Done::Article(id, download, Ok(article)) => {
                    if !download {
                        self.pending_opens.remove(&id);
                    }
                    app.articles.insert(id, article);
                    if !download && self.open.take_if(|open| open.id == id).is_some() {
                        let old = app
                            .reader
                            .as_ref()
                            .map(|reader| (reader.article.id, reader.page));
                        app.open(id);
                        let current = app
                            .reader
                            .as_ref()
                            .map(|reader| (reader.article.id, reader.page));
                        self.reading(app, old, current);
                    }
                }
                Done::Article(id, download, Err(_)) => {
                    let requested = if download {
                        self.pending_downloads.remove(&id);
                        self.advance_batch(app, Some(id));
                        true
                    } else {
                        self.pending_opens.remove(&id);
                        self.open.take_if(|open| open.id == id).is_some()
                    };
                    if requested && !download && app.search.active && app.reader.is_none() {
                        app.search.open_failed = true;
                    } else if requested && app.library.connection != Connection::WifiOff {
                        app.library.connection = Connection::Offline;
                    }
                }
                Done::Image(src, image) => {
                    app.images.insert(src, image);
                }
                Done::Imports(ids) => {
                    self.reload_imports(app);
                    let reading = app.reader.as_ref().map(|reader| reader.article.id);
                    for id in ids {
                        // Leave the open article alone; it reloads the next time it is opened.
                        if reading != Some(id) {
                            app.articles.remove(&id);
                        }
                    }
                }
                Done::Download(id, download) => {
                    self.pending_downloads.remove(&id);
                    if download {
                        app.state.posts.entry(id).or_default().downloaded = true;
                        for item in app
                            .library
                            .lists
                            .iter_mut()
                            .flatten()
                            .filter(|item| item.id == id)
                        {
                            item.downloaded = true;
                        }
                    }
                    self.advance_batch(app, Some(id));
                }
                Done::Sent(result) => {
                    if let Some(auth) = self.auth.as_mut().filter(|auth| auth.working) {
                        auth.working = false;
                        match result {
                            Ok(()) => {
                                auth.screen = Screen::Code;
                                auth.code.clear();
                                auth.error = None;
                            }
                            Err(error) => auth.error = Some(error),
                        }
                    }
                }
                Done::Linked(url, result) => {
                    if self.link_from.take() == app.reader.as_ref().map(|reader| reader.article.id)
                    {
                        match result {
                            Ok(article) => app.follow(article),
                            Err(_) => {
                                if let Some(reader) = &mut app.reader {
                                    reader.overlay = kstack_core::ui::reader::Overlay::Link(url);
                                }
                            }
                        }
                    }
                }
                Done::Comments(Ok(rows)) => self.comments = Some(Comments::new(rows)),
                Done::Comments(Err(_)) => app.library.connection = Connection::Offline,
                Done::SignedIn(Err(error)) => {
                    if let Some(auth) = self.auth.as_mut() {
                        auth.working = false;
                        auth.code.clear();
                        auth.error = Some(error);
                    }
                }
                Done::Search(request, result) => {
                    let result = result
                        .map(|mut batch| {
                            for row in &mut batch.rows {
                                if let Row::Post(post) = row
                                    && let Some(state) = app.state.posts.get(&post.id)
                                {
                                    search::apply_post_state(post, state);
                                }
                            }
                            batch
                        })
                        .map_err(|_| {
                            if app.library.connection == Connection::Online {
                                Failure::Unavailable
                            } else {
                                Failure::Offline
                            }
                        });
                    if app.search.complete(&request, result) && app.reader.is_none() {
                        changed = true;
                        self.queue_search_covers(app);
                    }
                    continue;
                }
            }
            changed = true;
        }
        let opening = self
            .open
            .as_ref()
            .is_some_and(|open| open.since.elapsed() >= Duration::from_millis(250));
        if app.library.opening_post != opening {
            app.library.opening_post = opening;
            changed = true;
        }
        changed
    }
}

// Disk reads get their own lane so a slow feed or image request cannot hold
// up an article already on the Kindle. Check for new opens between photos.
fn cache_worker(requests: Receiver<OpenRequest>, jobs: Sender<Job>, done: Sender<Done>) {
    let mut photos = VecDeque::<(String, bool)>::new();
    loop {
        let request = match requests.try_recv() {
            Ok(request) => request,
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {
                if let Some((url, online)) = photos.pop_front() {
                    if let Some(image) = picture::cached(&picture_path(&url, "img")) {
                        if done.send(Done::Image(url, image)).is_err() {
                            break;
                        }
                    } else if online {
                        let _ = jobs.send(Job::Photo(url));
                    }
                    continue;
                }
                let Ok(request) = requests.recv() else { break };
                request
            }
        };
        let OpenRequest {
            id,
            online,
            refresh_preview,
        } = request;
        if is_local_id(id) {
            let result = local::article(id).and_then(|article| {
                for (src, bitmap) in local::images(id)? {
                    done.send(Done::Image(src, bitmap))
                        .map_err(io::Error::other)?;
                }
                // Articles synced from the site keep their pictures as web addresses.
                for url in photo_urls(&article, 40).into_iter().rev() {
                    if url.starts_with("https://") {
                        photos.retain(|(queued, _)| queued != &url);
                        photos.push_front((url, online));
                    }
                }
                Ok(article)
            });
            if done
                .send(Done::Article(
                    id,
                    false,
                    result.map_err(|error| error.to_string()),
                ))
                .is_err()
            {
                break;
            }
            continue;
        }
        match store::read::<Article>(&post_path(id)) {
            Ok(article) if !refresh_preview || !article.is_preview() => {
                for (src, bitmap) in math::load_cached_bitmaps(&article) {
                    if done.send(Done::Image(src, bitmap)).is_err() {
                        break;
                    }
                }
                for url in photo_urls(&article, 12).into_iter().rev() {
                    photos.retain(|(queued, _)| queued != &url);
                    photos.push_front((url, online));
                }
                if done.send(Done::Article(id, false, Ok(article))).is_err() {
                    break;
                }
            }
            _ if online => {
                if jobs
                    .send(Job::Article {
                        id,
                        download: false,
                        images: true,
                        refresh_preview,
                    })
                    .is_err()
                {
                    break;
                }
            }
            _ => {
                if done
                    .send(Done::Article(
                        id,
                        false,
                        Err("This post is not on the Kindle.".into()),
                    ))
                    .is_err()
                {
                    break;
                }
            }
        }
    }
}

fn photo_urls(article: &Article, limit: usize) -> Vec<String> {
    article
        .cover
        .iter()
        .chain(article.blocks.iter().filter_map(|block| {
            if let Block::Image(image) = block {
                Some(image)
            } else {
                None
            }
        }))
        .filter(|photo| photo.src.starts_with("https://"))
        .take(limit)
        .map(|photo| photo.src.clone())
        .collect()
}

fn queue_photo(background: &mut VecDeque<Background>, url: String) {
    if !background
        .iter()
        .any(|task| matches!(task, Background::Photo(queued) if queued == &url))
    {
        background.push_front(Background::Photo(url));
    }
}

fn worker(jobs: Receiver<Job>, done: Sender<Done>) {
    let mut client = Client::new();
    let queue_path = Path::new(BASE).join("data/queue.json");
    let mut queue: Queue = store::read(&queue_path).unwrap_or_default();
    let mut background = VecDeque::new();
    loop {
        let job = match jobs.try_recv() {
            Ok(job) => job,
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {
                if let Some(task) = background.pop_front() {
                    if !fetch_background(&mut client, &done, &mut background, task) {
                        break;
                    }
                    continue;
                }
                let Ok(job) = jobs.recv() else { break };
                job
            }
        };
        let result = match job {
            Job::Start => Done::Session(start(&mut client)),
            Job::Feed(tab, cursor, hide_media) => {
                let route = match tab {
                    Tab::Inbox => "inbox/top?inboxType=inbox&surface=inbox_all&limit=20",
                    Tab::Saved => "reader/saved?filter=all",
                    Tab::History => "reader/posts?inboxType=seen&limit=20",
                    Tab::ForYou => "reader/feed?tab=for-you",
                };
                let route = if let Some(cursor) = cursor.as_ref() {
                    format!(
                        "{route}&cursor={}",
                        utf8_percent_encode(cursor, NON_ALPHANUMERIC)
                    )
                } else {
                    route.into()
                };
                let feed = client
                    .request(&route, None)
                    .and_then(|json| Feed::parse(&json, tab, hide_media).map_err(str::to_owned));
                Done::Feed(tab, cursor.is_some(), feed)
            }
            Job::Article {
                id,
                download,
                images,
                refresh_preview,
            } => {
                let result: Outcome<Article> = match store::read::<Article>(&post_path(id)).ok() {
                    Some(article) if !refresh_preview || !article.is_preview() => Ok(article),
                    cached => fetch_article(&mut client, id)
                        .and_then(|article| {
                            store::write(&post_path(id), &article)
                                .map_err(|_| "The post could not be stored.".to_owned())?;
                            Ok(article)
                        })
                        .or_else(|error| cached.ok_or(error)),
                };
                let mut article = match result {
                    Ok(article) => article,
                    Err(error) => {
                        if done.send(Done::Article(id, download, Err(error))).is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let (math_changed, math_bitmaps) =
                    math::resolve_substack_article(&mut client, &mut article, true);
                if math_changed {
                    let _ = store::write(&post_path(id), &article);
                }
                for (src, bitmap) in math_bitmaps {
                    if done.send(Done::Image(src, bitmap)).is_err() {
                        break;
                    }
                }
                let urls = photo_urls(
                    &article,
                    if !images {
                        0
                    } else if download {
                        usize::MAX
                    } else {
                        12
                    },
                )
                .into_iter();
                if done.send(Done::Article(id, download, Ok(article))).is_err() {
                    break;
                }
                if !download {
                    for url in urls.rev() {
                        queue_photo(&mut background, url);
                    }
                    continue;
                }
                let urls = urls.collect::<VecDeque<_>>();
                if !urls.is_empty() {
                    background.push_front(Background::DownloadPhotos {
                        id,
                        urls,
                        complete: true,
                    });
                    continue;
                }
                Done::Download(id, true)
            }
            Job::Send(email) => Done::Sent(client.request_code(&email)),
            Job::Complete(email, code) => Done::SignedIn(client.complete_code(&email, &code)),
            Job::Import(cookie, reply) => {
                let result = import(&mut client, &cookie);
                let _ = reply.send(result.is_ok());
                Done::SignedIn(result)
            }
            Job::Change(id, change) => {
                queue.push(id, change);
                let _ = store::write(&queue_path, &queue);
                continue;
            }
            Job::Flush => {
                let mut index = 0;
                while index < queue.0.len() {
                    let entry = queue.0[index];
                    queue.0[index].attempts = entry.attempts.saturating_add(1);
                    let _ = store::write(&queue_path, &queue);
                    if send_change(&mut client, entry).is_ok() || queue.0[index].attempts >= 3 {
                        queue.0.remove(index);
                    } else {
                        index += 1;
                    }
                    let _ = store::write(&queue_path, &queue);
                }
                continue;
            }
            Job::Expiry => {
                use time::{OffsetDateTime, format_description::well_known::Rfc3339};
                let expiry = client
                    .request("am_i_logged_in", None)
                    .ok()
                    .and_then(|response| response.get("expires").cloned())
                    .and_then(|value| {
                        if let Some(number) = value.as_i64() {
                            OffsetDateTime::from_unix_timestamp(if number > 100_000_000_000 {
                                number / 1000
                            } else {
                                number
                            })
                            .ok()
                        } else {
                            OffsetDateTime::parse(value.as_str()?, &Rfc3339).ok()
                        }
                    });
                Done::Expiry(
                    expiry.is_some_and(|date| (date - OffsetDateTime::now_utc()).whole_days() < 7),
                )
            }
            Job::Follow(url) => {
                let result = (|| {
                    let target = url::Url::parse(&url).map_err(|_| "The post link is invalid.")?;
                    let slug = target
                        .path()
                        .strip_prefix("/p/")
                        .filter(|slug| !slug.is_empty() && !slug.contains('/'))
                        .ok_or("The post link has no article name.")?;
                    let endpoint = format!(
                        "{}://{}/api/v1/posts/{slug}",
                        target.scheme(),
                        target.host_str().unwrap_or_default()
                    );
                    let response = client.public_json(&endpoint)?;
                    let article = Article::from_response(&response)
                        .ok_or("The post link did not return an article.")?;
                    let _ = store::write(&post_path(article.id), &article);
                    Ok(article)
                })();
                Done::Linked(url, result)
            }
            Job::Thumbnails(urls) => {
                for url in urls {
                    if !background
                        .iter()
                        .any(|task| matches!(task, Background::Thumbnail(queued) if queued == &url))
                    {
                        background.push_back(Background::Thumbnail(url));
                    }
                }
                continue;
            }
            Job::Photo(url) => {
                queue_photo(&mut background, url);
                continue;
            }
            Job::Sync => {
                let mut changes = sync::Changes::default();
                let _ = sync::run(&mut client, &mut changes);
                background.extend(changes.photos.into_iter().map(Background::Prefetch));
                if changes.articles.is_empty() {
                    continue;
                }
                Done::Imports(changes.articles)
            }
            Job::Comments(id, host) => {
                let result = host.and_then(|host| client.public_json(
                    &format!("https://{host}/api/v1/post/{id}/comments?all_comments=true&sort=best_first")).ok())
                    .and_then(|value| value.get("comments").cloned())
                    .and_then(|rows| serde_json::from_value(rows).ok())
                    .or_else(|| {
                        let response = client.request(&format!("reader/post/{id}/replies"), None).ok()?;
                        let branches = response.get("commentBranches")?.as_array()?;
                        Some(branches.iter().filter_map(|branch| {
                            let mut row: Comment = serde_json::from_value(branch.get("comment")?.clone()).ok()?;
                            row.children = branch.get("descendantComments")
                                .and_then(|children| serde_json::from_value(children.clone()).ok()).unwrap_or_default();
                            Some(row)
                        }).collect())
                    });
                Done::Comments(result.ok_or("The comments did not load.".into()))
            }
            Job::StopReadSync => {
                queue
                    .0
                    .retain(|entry| !matches!(entry.change, Change::Position(_) | Change::Seen));
                let _ = store::write(&queue_path, &queue);
                continue;
            }
            Job::Clear => {
                background.clear();
                queue.0.clear();
                let _ = store::write(&queue_path, &queue);
                let _ = std::fs::remove_file("/var/local/kstack/cookies.json");
                client = Client::new();
                Done::Session(Ok(false))
            }
        };
        if done.send(result).is_err() {
            break;
        }
    }
}

// Finish at most one image before looking for another reader action.
fn fetch_background(
    client: &mut Client,
    done: &Sender<Done>,
    background: &mut VecDeque<Background>,
    task: Background,
) -> bool {
    match task {
        Background::Thumbnail(url) => picture::fetch(
            client,
            &url,
            &picture_path(&url, "thumb"),
            Size::Thumbnail,
            true,
        )
        .is_none_or(|image| {
            done.send(Done::Image(format!("thumb:{url}"), image))
                .is_ok()
        }),
        Background::Photo(url) => picture::fetch(
            client,
            &url,
            &picture_path(&url, "img"),
            Size::Preview,
            true,
        )
        .is_none_or(|image| done.send(Done::Image(url, image)).is_ok()),
        Background::Prefetch(url) => {
            picture::fetch(
                client,
                &url,
                &picture_path(&url, "img"),
                Size::Preview,
                true,
            );
            true
        }
        Background::DownloadPhotos {
            id,
            mut urls,
            mut complete,
        } => {
            if let Some(url) = urls.pop_front() {
                if let Some(image) = picture::fetch(
                    client,
                    &url,
                    &picture_path(&url, "img"),
                    Size::Preview,
                    true,
                ) {
                    if done.send(Done::Image(url, image)).is_err() {
                        return false;
                    }
                } else {
                    complete = false;
                }
            }
            if urls.is_empty() {
                done.send(Done::Download(id, complete)).is_ok()
            } else {
                background.push_front(Background::DownloadPhotos { id, urls, complete });
                true
            }
        }
    }
}

fn fetch_article(client: &mut Client, id: u64) -> Outcome<Article> {
    let response = client.request(&format!("posts/by-id/{id}?allowMeteredUnlock=false"), None)?;
    let article = Article::from_response(&response)
        .filter(|article| article.id == id)
        .ok_or("Substack returned an empty post.")?;
    if !article.is_preview() {
        return Ok(article);
    }
    let root = response.get("result").unwrap_or(&response);
    let post = root.get("post").unwrap_or(root);
    let publication = root.get("publication").or_else(|| post.get("publication"));
    let subdomain = publication
        .and_then(|publication| publication["subdomain"].as_str())
        .filter(|name| {
            !name.is_empty()
                && name.len() <= 63
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        });
    let slug = post["slug"].as_str().filter(|slug| !slug.is_empty());
    // The central reader can return a preview even when the subscription
    // works on the publication itself. Let the publication check access.
    if let (Some(subdomain), Some(slug)) = (subdomain, slug) {
        let slug = utf8_percent_encode(slug, NON_ALPHANUMERIC);
        let url = format!(
            "https://{subdomain}.substack.com/api/v1/posts/{slug}?allowMeteredUnlock=false"
        );
        if let Ok(published) = client.public_json(&url)
            && let Some(candidate) = Article::from_response(&published)
            && candidate.id == id
        {
            if !candidate.is_preview() {
                return Ok(candidate);
            }
            if Article::has_longer_body(&published, &response)
                && let Ok(preview) = client.public_preview(&url)
                && let Some(full) = Article::from_paid_comparison(&published, &preview)
            {
                return Ok(full);
            }
        }
    }
    Ok(article)
}

fn send_change(client: &mut Client, entry: Entry) -> Outcome<()> {
    use serde_json::json;
    let id = entry.id;
    match entry.change {
        Change::Saved(saved) => client.mutate(
            if saved { "POST" } else { "DELETE" },
            "posts/saved",
            Some(&json!({ "post_id": id })),
        ),
        Change::Liked(liked) => client.mutate(
            if liked { "POST" } else { "DELETE" },
            &format!("post/{id}/reaction"),
            Some(&if liked {
                json!({ "reaction": "❤", "surface": "reader" })
            } else {
                json!({})
            }),
        ),
        Change::Position(progress) => client.mutate(
            "POST",
            &format!(
                "posts/{id}/progress?type=read&progress={:.4}",
                progress.clamp(0.0, 1.0)
            ),
            None,
        ),
        Change::Seen => client.mutate("POST", &format!("posts/{id}/seen"), None),
    }
    .map(|_| ())
}

fn draw_panel(frame: &mut Frame, gfx: &mut kstack_core::ui::Graphics, panel: &Panel, driver: bool) {
    use kstack_core::{
        gfx::{INK, SECONDARY, WIDTH},
        text::Style,
    };
    let mut p = Painter { frame, gfx };
    p.icon(21, 45, "back", 26, INK);
    p.label(
        64,
        42,
        match panel {
            Panel::Diagnostics(_) => "Diagnostics",
            Panel::ConfirmSignOut => "Account",
            _ => "Storage",
        },
        22,
        700,
        INK,
    );
    p.rule(0, 87, WIDTH);
    match panel {
        Panel::Diagnostics(page) => {
            p.label(
                32,
                101,
                &format!("kstack {} · Kindle Paperwhite", env!("CARGO_PKG_VERSION")),
                17,
                700,
                INK,
            );
            p.label(
                32,
                131,
                if driver {
                    "Dark mode: Driver"
                } else {
                    "Dark mode: Software"
                },
                16,
                400,
                SECONDARY,
            );
            let path = Path::new(BASE).join("kstack.log");
            let log = std::fs::read_to_string(path).unwrap_or_default();
            let lines: Vec<_> = log.lines().rev().take(200).collect();
            for (index, line) in lines.iter().skip(page * 23).take(23).enumerate() {
                p.label_fit(
                    32,
                    172 + index as i32 * 24,
                    line,
                    568,
                    Style::ui(14, 400, INK),
                );
            }
            p.button(Rect::new(32, 751, 140, 56), "Previous", false);
            p.button(Rect::new(460, 751, 140, 56), "Next", false);
        }
        Panel::Storage => {
            let mut bytes = 0u64;
            let mut posts = 0;
            for folder in ["posts", "img", "detail"] {
                for entry in std::fs::read_dir(Path::new(BASE).join("data").join(folder))
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    if let Ok(info) = entry.metadata() {
                        bytes += info.len();
                        if folder == "posts" {
                            posts += 1;
                        }
                    }
                }
            }
            p.label(
                32,
                108,
                &format!("{:.1} MB · {posts} posts", bytes as f64 / 1_000_000.0),
                18,
                400,
                SECONDARY,
            );
            p.button(Rect::new(32, 174, 568, 56), "Clear downloads", false);
        }
        Panel::ConfirmSignOut => {
            p.label(32, 108, "Sign out of Substack?", 22, 700, INK);
            p.label(
                32,
                157,
                "Your reading positions stay on this Kindle.",
                16,
                400,
                SECONDARY,
            );
            p.button(Rect::new(32, 222, 568, 56), "Sign out", true);
        }
        Panel::ConfirmClear => {
            p.label(32, 108, "Clear downloaded posts and images?", 22, 700, INK);
            p.label(
                32,
                157,
                "Your reading positions and sign-in stay on this Kindle.",
                16,
                400,
                SECONDARY,
            );
            p.button(Rect::new(32, 222, 568, 56), "Clear downloads", true);
        }
    }
}

fn start(client: &mut Client) -> Outcome<bool> {
    if lipc("com.lab126.cmd", "wirelessEnable").as_deref() == Some("0") {
        return Err("Wi-Fi is off.".into());
    }
    prune_images();
    let file = Path::new(BASE).join("session.txt");
    if let Ok(cookie) = std::fs::read_to_string(&file) {
        import(client, cookie.trim())?;
        let _ = std::fs::remove_file(file);
        return Ok(true);
    }
    if !client
        .load_session()
        .map_err(|_| "The stored session could not be read.")?
    {
        return Ok(false);
    }
    client.logged_in()
}

fn restart_when_wifi_connects(jobs: Sender<Job>) {
    for _ in 0..30 {
        thread::sleep(Duration::from_millis(500));
        if lipc("com.lab126.wifid", "cmState").as_deref() == Some("CONNECTED") {
            break;
        }
    }
    let _ = jobs.send(Job::Start);
}

fn lipc(service: &str, property: &str) -> Option<String> {
    let output = Command::new("lipc-get-prop")
        .args(["-q", service, property])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn import(client: &mut Client, cookie: &str) -> Outcome<()> {
    let mut candidate = Client::new();
    candidate.import_cookie(cookie)?;
    if !candidate.logged_in()? {
        return Err("Substack did not accept the session.".into());
    }
    candidate
        .save_session()
        .map_err(|_| "The Kindle could not store the session.")?;
    *client = candidate;
    Ok(())
}

fn feed_path(tab: Tab) -> PathBuf {
    Path::new(BASE).join("data/lists").join(format!(
        "{}.json",
        tab.name().to_lowercase().replace(' ', "-")
    ))
}
fn post_path(id: u64) -> PathBuf {
    Path::new(BASE)
        .join("data/posts")
        .join(format!("{id}.json"))
}

fn prune_images() {
    use std::time::SystemTime;
    let mut total = 0u64;
    let mut candidates = Vec::new();
    for folder in ["img", "thumb", "detail"] {
        let folder = Path::new(BASE).join("data").join(folder);
        for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(info) = file.metadata() else {
                continue;
            };
            if !info.is_file() {
                continue;
            }
            total = total.saturating_add(info.len());
            if let Ok(updated) = info.modified()
                && SystemTime::now()
                    .duration_since(updated)
                    .is_ok_and(|age| age > Duration::from_secs(60 * 86_400))
            {
                candidates.push(file.path());
            }
        }
    }
    if total > 500 * 1024 * 1024 {
        for path in candidates {
            let _ = std::fs::remove_file(path);
        }
    }
}

struct Handoff {
    address: String,
    pin: u16,
    finished: Arc<AtomicBool>,
}

impl Handoff {
    fn start(jobs: Sender<Job>) -> Outcome<Self> {
        let output = Command::new("ip")
            .args(["-4", "addr", "show", "dev", "wlan0"])
            .output()
            .map_err(|_| "Connect the Kindle to wifi first.")?;
        let listing = String::from_utf8_lossy(&output.stdout);
        let ip = listing
            .lines()
            .map(str::trim)
            .find_map(|line| {
                let ip = line.strip_prefix("inet ")?.split('/').next()?;
                ip.parse::<Ipv4Addr>().ok()
            })
            .ok_or("Connect the Kindle to wifi first.")?;
        let server =
            Server::http((ip, PORT)).map_err(|_| "The Kindle could not start laptop sign-in.")?;
        let mut random = [0; 4];
        getrandom::fill(&mut random)
            .map_err(|_| "The Kindle could not create a sign-in number.")?;
        let pin = (u32::from_ne_bytes(random) % 10_000) as u16;
        let finished = Arc::new(AtomicBool::new(false));
        let stopping = finished.clone();
        thread::spawn(move || serve(server, pin, jobs, stopping));
        Ok(Self {
            address: format!("http://{ip}:{PORT}"),
            pin,
            finished,
        })
    }
}

impl Drop for Handoff {
    fn drop(&mut self) {
        self.finished.store(true, Ordering::Relaxed);
    }
}

const FORM: &str = r#"<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>Sign in to kstack</title><style>body{font:17px system-ui;max-width:36rem;margin:3rem auto;padding:1rem}label,input{display:block;margin:.7rem 0}input{width:100%}button{padding:.5rem 1rem}</style>
<h1>Sign in to kstack</h1><p>Use this page only on your own wifi. The cookie crosses your network without encryption.</p>
<ol><li>Open Substack in a desktop browser where you are signed in.</li>
<li>Open Developer Tools and find Application, then Cookies, then substack.com.</li>
<li>Copy only the value of the cookie named <code>substack.sid</code>.</li></ol>
<form method="post" action="/"><label>Substack cookie<input name="cookie" type="password" maxlength="8192" required autocomplete="off"></label>
<label>Number on the Kindle<input name="pin" inputmode="numeric" maxlength="4" pattern="[0-9]{4}" required></label>
<button>Sign in</button></form>"#;

fn serve(server: Server, pin: u16, jobs: Sender<Job>, stopping: Arc<AtomicBool>) {
    let started = Instant::now();
    let expected = format!("{pin:04}");
    let mut tries = 0;
    while !stopping.load(Ordering::Relaxed)
        && started.elapsed() < Duration::from_secs(600)
        && tries < 5
    {
        let Ok(Some(mut request)) = server.recv_timeout(Duration::from_millis(150)) else {
            continue;
        };
        let (status, body) = match (request.method(), request.url()) {
            (&Method::Get, "/") => (200, FORM),
            (&Method::Post, "/") => {
                tries += 1;
                let mut input = Vec::new();
                let read = request
                    .as_reader()
                    .take(25_000)
                    .read_to_end(&mut input)
                    .is_ok();
                let fields: std::collections::HashMap<_, _> =
                    url::form_urlencoded::parse(&input).into_owned().collect();
                if !read || fields.get("pin") != Some(&expected) {
                    (
                        400,
                        "The number did not match. Go back and enter the number on the Kindle.",
                    )
                } else if let Some(cookie) = fields.get("cookie") {
                    let (reply, answer) = mpsc::channel();
                    let _ = jobs.send(Job::Import(cookie.clone(), reply));
                    if answer.recv_timeout(Duration::from_secs(30)) == Ok(true) {
                        stopping.store(true, Ordering::Relaxed);
                        (200, "The Kindle is signed in. You can close this page.")
                    } else {
                        (
                            400,
                            "Substack did not accept the cookie. Go back and try again.",
                        )
                    }
                } else {
                    (400, "Enter the cookie from Substack.")
                }
            }
            _ => (404, "Page not found."),
        };
        let mut response = Response::from_string(body).with_status_code(StatusCode(status));
        for (name, value) in [
            ("Content-Type", "text/html; charset=utf-8"),
            ("Cache-Control", "no-store"),
            ("Referrer-Policy", "no-referrer"),
            ("X-Frame-Options", "DENY"),
        ] {
            if let Ok(header) = Header::from_bytes(name, value) {
                response.add_header(header);
            }
        }
        let _ = request.respond(response);
    }
    stopping.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use kstack_core::{demo, model::ListItem, store::State};

    #[test]
    fn early_reads_wait_for_the_existing_session() {
        for (status, disable, expected) in [
            (Ok(true), false, true),
            (Ok(false), false, false),
            (Err("Offline.".into()), false, false),
            (Ok(true), true, false),
        ] {
            let (jobs, sent) = mpsc::channel();
            let (cache, _requests) = mpsc::channel();
            let (finished, done) = mpsc::channel();
            let mut app = App::new(Library::default(), State::default(), 632, 842);
            app.state.settings.sync_read_state = true;
            let mut feeds = std::array::from_fn(|_| Feed::default());
            feeds[0].items.push(ListItem {
                id: 42,
                ..ListItem::default()
            });
            let search = SearchWorker::spawn(finished.clone());
            let mut live = Live::with_workers(&mut app, jobs, cache, search, done, feeds);
            assert!(matches!(sent.try_recv(), Ok(Job::Start)));

            live.reading(&app, None, Some((42, 0)));
            assert!(matches!(sent.try_recv(), Err(TryRecvError::Empty)));
            if disable {
                app.state.settings.sync_read_state = false;
                live.effect(&mut app, &Effect::Setting(6));
                assert!(matches!(sent.try_recv(), Ok(Job::StopReadSync)));
                app.state.settings.sync_read_state = true;
            }

            finished.send(Done::Session(status)).unwrap();
            live.poll(&mut app);
            let jobs: Vec<_> = sent.try_iter().collect();
            if expected {
                assert!(matches!(jobs.first(), Some(Job::Change(42, Change::Seen))));
                assert!(jobs.iter().any(|job| matches!(job, Job::Flush)));
            } else {
                assert!(!jobs.iter().any(|job| matches!(job, Job::Change(..))));
            }
        }
    }

    #[test]
    fn a_late_post_does_not_interrupt_navigation() {
        let (jobs, _sent) = mpsc::channel();
        let (cache, requests) = mpsc::channel();
        let (finished, done) = mpsc::channel();
        let mut app = App::new(Library::default(), State::default(), 632, 842);
        let feeds = std::array::from_fn(|_| Feed::default());
        let search = SearchWorker::spawn(finished.clone());
        let mut live = Live::with_workers(&mut app, jobs, cache, search, done, feeds);
        live.open(2, true, true);
        assert_eq!(requests.try_recv().unwrap().id, 2);
        live.cancel_open(&mut app);
        app.library.tab = Tab::Saved;
        finished
            .send(Done::Article(2, false, Ok(demo::article("article"))))
            .unwrap();
        live.poll(&mut app);
        assert_eq!(app.library.tab, Tab::Saved);
        assert!(app.reader.is_none());
        assert!(!app.library.opening_post);
    }
}
