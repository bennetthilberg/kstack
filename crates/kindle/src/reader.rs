use crate::{
    framebuffer::{self, Framebuffer, Rect as DeviceRect},
    ink::{self, PowerEvents},
    input::{Input, Point, Touch},
    live::Live,
    photo_detail::PhotoDetail,
    screen::{ScreenCover, SettingsWindow},
};
use kstack_core::{
    app::{App, Effect, Feedback, PreparedPage},
    demo,
    dictionary::Dictionary,
    gfx::Rect,
    model::Connection,
    store,
    ui::reader::{Aa, Overlay},
};
use std::{
    path::Path,
    process::{Command, Stdio},
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};
use x11rb::protocol::xproto::Window;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const DATA: &str = "/mnt/us/kstack/data";
const PHOTO_REFRESH: Duration = Duration::from_millis(145);

const WORD_HOLD: Duration = Duration::from_millis(450);

struct Finger {
    start: (i32, i32),
    last: (i32, i32),
    down: Instant,
    panning: bool,
    /// The finger has strayed too far to be holding one word.
    moved: bool,
}

impl Finger {
    fn pan_photo(&mut self, app: &mut App, end: (i32, i32)) -> bool {
        let point = |(x, y): (i32, i32)| (x as f32, y as f32);
        self.panning |= (end.0 - self.start.0)
            .abs()
            .max((end.1 - self.start.1).abs())
            > 8;
        if !self.panning {
            return false;
        }
        let previous = std::mem::replace(&mut self.last, end);
        app.transform_photo(point(previous), point(end), 1.0)
    }
}

#[derive(Default)]
struct PhotoUpdates {
    dirty: bool,
    drawn_at: Option<Instant>,
}

impl PhotoUpdates {
    fn draw(&mut self, app: &mut App, fb: &mut Framebuffer, flush: bool) -> Result<()> {
        if self.dirty
            && (flush
                || self
                    .drawn_at
                    .is_none_or(|time| time.elapsed() >= PHOTO_REFRESH))
        {
            refresh(app, fb, Refresh::Photo, None, None)?;
            self.dirty = false;
            self.drawn_at = Some(Instant::now());
        }
        Ok(())
    }
}

struct KindleSettings {
    dark_before: Option<bool>,
    window: Option<SettingsWindow>,
    opened: bool,
    retry_open: bool,
    wait_until: Instant,
    article_inverted: bool,
    backdrop: Option<BackdropPlacement>,
    backdrop_failed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct BackdropPlacement {
    anchor: Window,
    invert: bool,
}

impl KindleSettings {
    fn poll_window(&mut self, cover: &ScreenCover) -> Result<Option<SettingsWindow>> {
        if let Some(window) = self.window
            && cover.is_visible(window.id)?
        {
            self.wait_until = Instant::now() + Duration::from_millis(200);
            return Ok(Some(window));
        }
        self.window = cover.settings_window()?;
        if self.window.is_some() {
            self.opened = true;
            self.wait_until = Instant::now() + Duration::from_millis(200);
        }
        Ok(self.window)
    }

    fn show_article(
        &mut self,
        cover: &mut ScreenCover,
        fb: &Framebuffer,
        pixels: &[u8],
        anchor: Window,
    ) {
        if self.backdrop_failed {
            return;
        }
        let result = (|| -> Result<()> {
            let invert = self.article_inverted != fb.inverted()?;
            let placement = BackdropPlacement { anchor, invert };
            if self.backdrop == Some(placement) {
                return Ok(());
            }
            if self.backdrop.is_none_or(|old| old.invert != invert) {
                cover.paint_backdrop(pixels, invert)?;
            }
            cover.show_backdrop(anchor)?;
            self.backdrop = Some(placement);
            Ok(())
        })();
        if let Err(error) = result {
            eprintln!("Could not show the article behind Quick Settings: {error}");
            self.hide_article(cover);
            self.backdrop_failed = true;
        }
    }

    fn hide_article(&mut self, cover: &ScreenCover) {
        cover.hide_backdrop();
        self.backdrop = None;
    }
}

pub fn run(framebuffer_state: &Path, online: bool) -> Result<()> {
    let started = Instant::now();
    let timings = std::env::var_os("KSTACK_TIMINGS").is_some();
    ink::install_signals()?;
    let restore = framebuffer_state.to_owned();
    std::panic::set_hook(Box::new(move |error| {
        eprintln!("{error}");
        let _ = framebuffer::restore(&restore);
    }));

    let mut fb = Framebuffer::open(framebuffer_state)?;
    if fb.width > fb.height {
        return Err("The Kindle framebuffer is in landscape.".into());
    }
    let state_path = Path::new(if online {
        "/mnt/us/kstack/data/state.json"
    } else {
        "/mnt/us/kstack/data/fixture-state.json"
    });
    let state = store::read(state_path).unwrap_or_default();
    let mut app = if online {
        App::new(Default::default(), state, fb.width, fb.height)
    } else {
        demo::prepare(state, fb.width, fb.height, None)
    };
    app.dictionary = Dictionary::open(Path::new("/mnt/us/kstack/dictionary.kdict")).ok();
    let mut cover = ScreenCover::new()?;
    app.kindle_quick_settings = cover.supports_quick_settings();
    let faces = app.gfx.fonts.load_device_faces(
        &[
            Path::new("/usr/java/lib/fonts"),
            Path::new("/mnt/us/fonts"),
            Path::new("/mnt/us/kstack/fonts"),
        ],
        Path::new("/mnt/us/kstack/data/font-faces.json"),
    );
    update_status(&mut app);
    let mut live = if online {
        Some(Live::new(&mut app))
    } else {
        demo::attach_articles(&mut app, Some(Path::new("/mnt/us/kstack/fixtures")));
        app.resume();
        None
    };
    let mut photo_detail = online.then(PhotoDetail::start);
    app.quantize = false;
    eprintln!("Loaded {faces} device font faces.");
    let mut input = Input::open(fb.width, fb.height, fb.rotation)?;
    let power = PowerEvents::start()?;
    input.grab(true)?;
    let mut night = set_theme(&mut app, &fb)?;
    cover.show()?;
    refresh(&mut app, &mut fb, Refresh::Full, None, live.as_mut())?;
    eprintln!(
        "First frame submitted in {} ms after binary start.",
        started.elapsed().as_millis()
    );

    let mut sleeping = false;
    let mut wake = None;
    let mut kindle_settings: Option<KindleSettings> = None;
    let mut finger: Option<Finger> = None;
    let mut feedback = None;
    let mut photo_updates = PhotoUpdates::default();
    let mut page_turns = 0usize;
    let mut pending_write = false;
    let mut last_write = Instant::now();
    let mut opening = None;
    let mut next_page = None;
    let mut prepare_after = Some(Instant::now() + Duration::from_millis(100));
    while !ink::EXIT.load(Ordering::Relaxed) {
        while let Ok(event) = power.events.try_recv() {
            eprintln!("Power event: {event}");
            if event.starts_with("goingToScreenSaver") && !sleeping {
                save(&app, state_path);
                pending_write = false;
                input.grab(false)?;
                if kindle_settings.is_none() {
                    framebuffer::release(framebuffer_state)?;
                } else if let Some(settings) = &mut kindle_settings {
                    settings.hide_article(&cover);
                }
                cover.hide()?;
                sleeping = true;
                finger = None;
                feedback = None;
                photo_updates = PhotoUpdates::default();
                next_page = None;
                prepare_after = None;
            } else if event.starts_with("outOfScreenSaver") && sleeping {
                wake = Some(Instant::now() + Duration::from_millis(400));
            } else if event.starts_with("usbConfigured") {
                save(&app, state_path);
                return Ok(());
            }
        }
        if wake.is_some_and(|time| Instant::now() >= time) {
            wake = None;
            sleeping = false;
            if kindle_settings.is_none() {
                fb.take_over(framebuffer_state)?;
                night = set_theme(&mut app, &fb)?;
                input.grab(true)?;
                update_status(&mut app);
                if let Some(live) = live.as_mut() {
                    live.auto_download(&mut app);
                }
                cover.show()?;
                refresh(&mut app, &mut fb, Refresh::Full, None, live.as_mut())?;
                prepare_after = Some(Instant::now() + Duration::from_millis(100));
            }
        }
        if ink::SNAPSHOT.swap(false, Ordering::Relaxed) {
            std::fs::create_dir_all(DATA)?;
            let temp = Path::new("/mnt/us/kstack/shot.tmp.png");
            app.frame.save_png(temp)?;
            std::fs::rename(temp, "/mnt/us/kstack/shot.png")?;
        }
        if sleeping {
            thread::sleep(Duration::from_millis(20));
            continue;
        }
        if let Some(settings) = &mut kindle_settings {
            if let Some(window) = settings.poll_window(&cover)? {
                if window.quick {
                    settings.show_article(&mut cover, &fb, &app.frame.pixels, window.id);
                } else if settings.backdrop.is_some() {
                    settings.hide_article(&cover);
                }
                thread::sleep(Duration::from_millis(45));
                continue;
            }
            if Instant::now() < settings.wait_until {
                thread::sleep(Duration::from_millis(45));
                continue;
            }
            if !settings.opened && settings.retry_open {
                settings.retry_open = false;
                let _ = Command::new("xrefresh").status();
                thread::sleep(Duration::from_millis(250));
                if cover.open_quick_settings().is_ok() {
                    settings.wait_until = Instant::now() + Duration::from_millis(1200);
                    continue;
                }
            }
            if !settings.opened {
                eprintln!("Kindle Quick Settings did not open.");
                if let Some(reader) = &mut app.reader {
                    reader.overlay = Overlay::Appearance(Aa::Light);
                }
            }
            if let (Some(before), Some(after)) = (settings.dark_before, stock_dark())
                && before != after
            {
                app.apply_device_theme(after);
                save(&app, state_path);
            }
            kindle_settings = None;
            update_frontlight(&mut app);
            let was_off = app.library.connection == Connection::WifiOff;
            update_status(&mut app);
            if was_off
                && app.library.connection == Connection::Offline
                && let Some(live) = live.as_mut()
            {
                live.effect(&mut app, &Effect::Refresh);
            }
            fb.take_over(framebuffer_state)?;
            night = set_theme(&mut app, &fb)?;
            input.grab(true)?;
            cover.show()?;
            cover.hide_backdrop();
            set_status_bar(false);
            refresh(&mut app, &mut fb, Refresh::Repaint, None, live.as_mut())?;
            prepare_after = Some(Instant::now() + Duration::from_millis(100));
        }
        if let Some(live) = live.as_mut() {
            let before = reader_location(&app);
            let started = Instant::now();
            if live.poll(&mut app) {
                next_page = None;
                let after = reader_location(&app);
                let opened = after.is_some_and(|(id, _)| before.map(|entry| entry.0) != Some(id));
                let kind = if opened { Refresh::Full } else { Refresh::Ui };
                refresh(
                    &mut app,
                    &mut fb,
                    kind,
                    feedback.take().map(|(rect, _)| rect),
                    Some(live),
                )?;
                prepare_after = Some(Instant::now() + Duration::from_millis(100));
                if timings && opened {
                    report("open, after worker response", started);
                    if let Some(started) = opening.take() {
                        report("open, including worker", started);
                    }
                }
                pending_write = true;
            }
        }
        if !live.as_ref().is_some_and(Live::showing_auth)
            && let Some(detail) = &mut photo_detail
            && detail.update(&mut app)
        {
            photo_updates.dirty = true;
            photo_updates.draw(&mut app, &mut fb, true)?;
        }
        match input.next()? {
            Some(Touch::Down(x, y)) => {
                let started = Instant::now();
                let position = logical(&app, x, y);
                finger = Some(Finger {
                    start: position,
                    last: position,
                    down: started,
                    panning: false,
                    moved: false,
                });
                let showing_auth = live.as_mut().is_some_and(|live| {
                    live.touch();
                    live.showing_auth()
                });
                if !showing_auth && let Some(hit) = app.feedback_at(position.0, position.1) {
                    let (rect, row) = match hit {
                        Feedback::Row(rect) => (app.frame.screen_rect(rect), true),
                        Feedback::Control(rect) => (app.frame.screen_rect(rect), false),
                    };
                    if row {
                        fb.highlight_row(
                            &app.frame.pixels,
                            device(rect),
                            night,
                            app.state.reading.dark && !night,
                        )?;
                    } else {
                        app.frame.invert_pixels(rect);
                        fb.draw(
                            &app.frame.pixels,
                            device(rect),
                            if night { 9 } else { 1 },
                            night,
                        )?;
                        app.frame.invert_pixels(rect);
                    }
                    feedback = Some((rect, row));
                    if timings {
                        report("press feedback", started);
                    }
                }
            }
            Some(Touch::Move(x, y)) => {
                let end = logical(&app, x, y);
                if let Some(touch) = &mut finger {
                    touch.moved |= (end.0 - touch.start.0)
                        .abs()
                        .max((end.1 - touch.start.1).abs())
                        > 12;
                    if app.viewing_photo() && !live.as_ref().is_some_and(Live::showing_auth) {
                        photo_updates.dirty |= touch.pan_photo(&mut app, end);
                        photo_updates.draw(&mut app, &mut fb, false)?;
                    } else if app.scrub(touch.start, end.0) {
                        next_page = None;
                        refresh(&mut app, &mut fb, Refresh::Ui, None, live.as_mut())?;
                    } else if let Some((rect, true)) = feedback
                        && (end.0 - touch.start.0)
                            .abs()
                            .max((end.1 - touch.start.1).abs())
                            > 8
                    {
                        feedback = None;
                        fb.draw(
                            &app.frame.pixels,
                            device(rect),
                            if night { 9 } else { 257 },
                            night,
                        )?;
                    }
                }
            }
            Some(Touch::Pinch { from, to }) => {
                finger = None;
                if let Some((rect, _)) = feedback.take() {
                    fb.draw(
                        &app.frame.pixels,
                        device(rect),
                        if night { 9 } else { 257 },
                        night,
                    )?;
                }
                if app.viewing_photo() && !live.as_ref().is_some_and(Live::showing_auth) {
                    let (old_mid, old_distance) = pinch_geometry(&app, from);
                    let (mid, distance) = pinch_geometry(&app, to);
                    if old_distance >= 12.0 && distance >= 12.0 {
                        photo_updates.dirty |=
                            app.transform_photo(old_mid, mid, distance / old_distance);
                        photo_updates.draw(&mut app, &mut fb, false)?;
                    }
                } else if let Some(reader) = &mut app.reader
                    && reader.scrub_preview.take().is_some()
                {
                    refresh(&mut app, &mut fb, Refresh::Ui, None, live.as_mut())?;
                }
            }
            Some(Touch::Cancel) => {
                finger = None;
                if app.viewing_photo() {
                    photo_updates.draw(&mut app, &mut fb, true)?;
                } else if let Some(reader) = &mut app.reader
                    && reader.scrub_preview.take().is_some()
                {
                    refresh(&mut app, &mut fb, Refresh::Ui, None, live.as_mut())?;
                }
                if let Some((rect, _)) = feedback.take() {
                    fb.draw(
                        &app.frame.pixels,
                        device(rect),
                        if night { 9 } else { 257 },
                        night,
                    )?;
                }
            }
            Some(Touch::Up(x, y)) => {
                let started = Instant::now();
                let Some(mut touch) = finger.take() else {
                    continue;
                };
                let start = touch.start;
                let end = logical(&app, x, y);
                let photo_before = app.viewing_photo();
                if photo_before && !live.as_ref().is_some_and(Live::showing_auth) {
                    photo_updates.dirty |= touch.pan_photo(&mut app, end);
                    if touch.panning {
                        photo_updates.draw(&mut app, &mut fb, true)?;
                        continue;
                    }
                }
                let previous = reader_location(&app);
                let old_theme = app.state.reading.dark;
                let changing_appearance = app.reader.as_ref().is_some_and(|reader| {
                    matches!(
                        reader.overlay,
                        kstack_core::ui::reader::Overlay::Appearance(_)
                            | kstack_core::ui::reader::Overlay::Fonts(_)
                    )
                });
                let page = app.library.page;
                let tab = app.library.tab;
                let auth = live.as_ref().is_some_and(Live::showing_auth);
                let was_list = !auth && current_list(&app);
                let was_search = app.search.active;
                let effect = if auth {
                    live.as_mut().unwrap().auth_tap(&mut app, start, end)
                } else {
                    app.gesture(start, end, touch.down.elapsed())
                };
                if !auth && let Some(live) = live.as_mut() {
                    if timings && matches!(effect, Effect::Open(_)) {
                        opening = Some(started);
                    }
                    if !matches!(effect, Effect::Open(_)) {
                        live.cancel_open(&mut app);
                        opening = None;
                    }
                    live.effect(&mut app, &effect);
                    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
                    let axis = if dx.abs() >= dy.abs() { dx } else { dy };
                    let forward =
                        was_list && current_list(&app) && tab == app.library.tab && axis <= -40;
                    let stayed_on_page = page == app.library.page;
                    live.library_gesture(&mut app, forward, stayed_on_page);
                } else if live.is_none() {
                    demo::search(&mut app, &effect);
                }
                if effect == Effect::Exit {
                    break;
                }
                if effect == Effect::KindleSettings {
                    save(&app, state_path);
                    pending_write = false;
                    app.render();
                    input.grab(false)?;
                    framebuffer::release(framebuffer_state)?;
                    let mut settings = KindleSettings {
                        dark_before: stock_dark(),
                        window: None,
                        opened: false,
                        retry_open: true,
                        wait_until: Instant::now(),
                        article_inverted: night,
                        backdrop: None,
                        backdrop_failed: false,
                    };
                    cover.hide()?;
                    // The stock status bar must draw before it can receive the swipe.
                    set_status_bar(true);
                    let _ = Command::new("xrefresh").status();
                    thread::sleep(Duration::from_millis(700));
                    let wait = match cover.open_quick_settings() {
                        Ok(()) => Duration::from_millis(1500),
                        Err(error) => {
                            eprintln!("Could not open Kindle Quick Settings: {error}");
                            Duration::ZERO
                        }
                    };
                    settings.wait_until = Instant::now() + wait;
                    kindle_settings = Some(settings);
                    next_page = None;
                    feedback = None;
                    continue;
                }
                if effect == Effect::Refresh {
                    update_status(&mut app);
                }
                if let Effect::Light(brightness, warmth) = effect {
                    set_light(brightness, warmth);
                } else if app
                    .reader
                    .as_ref()
                    .is_some_and(|reader| matches!(reader.overlay, Overlay::Appearance(Aa::Light)))
                {
                    update_frontlight(&mut app);
                }
                let current = reader_location(&app);
                if let Some(live) = live.as_mut() {
                    live.reading(&app, previous, current);
                }
                let changed_article = previous.map(|(id, _)| id) != current.map(|(id, _)| id);
                let photo_after = app.viewing_photo();
                let mut refresh_kind = if photo_before || photo_after {
                    Refresh::Photo
                } else {
                    Refresh::Ui
                };
                let closed_appearance = changing_appearance
                    && app.reader.as_ref().is_some_and(|reader| {
                        matches!(reader.overlay, kstack_core::ui::reader::Overlay::None)
                    });
                if changed_article
                    || closed_appearance
                    || old_theme != app.state.reading.dark
                    || night != (app.driver_dark && app.state.reading.dark)
                {
                    refresh_kind = Refresh::Full;
                    if old_theme != app.state.reading.dark
                        || night != (app.driver_dark && app.state.reading.dark)
                    {
                        night = set_theme(&mut app, &fb)?;
                    }
                    save(&app, state_path);
                    last_write = Instant::now();
                } else if previous != current && current.is_some() {
                    page_turns += 1;
                    let every = usize::from(app.library.settings.full_refresh);
                    refresh_kind =
                        if !app.state.reading.dark && every > 0 && page_turns.is_multiple_of(every)
                        {
                            Refresh::Full
                        } else {
                            Refresh::Text
                        };
                }
                refresh_prepared(
                    &mut app,
                    &mut fb,
                    refresh_kind,
                    feedback.take().map(|(rect, _)| rect),
                    live.as_mut(),
                    next_page.take(),
                )?;
                photo_updates = PhotoUpdates::default();
                prepare_after = Some(Instant::now() + Duration::from_millis(100));
                if timings {
                    if changed_article && current.is_some() {
                        report("open from memory", started);
                    } else if previous != current && current.is_some() {
                        let forward = previous.zip(current).is_some_and(|(a, b)| b.1 > a.1);
                        report(
                            if forward {
                                "article forward"
                            } else {
                                "article back"
                            },
                            started,
                        );
                    } else if !photo_before && photo_after {
                        report("open photo", started);
                    } else if page != app.library.page && current.is_none() {
                        report("list page turn", started);
                    } else if changing_appearance {
                        report("appearance change", started);
                    }
                }
                pending_write |=
                    previous.is_some() || current.is_some() || (!was_search && !app.search.active);
            }
            None => {
                // Holding still on a word shows its definition while the
                // finger is down, as the stock reader does.
                let holding = finger
                    .as_ref()
                    .is_some_and(|touch| !touch.moved && touch.down.elapsed() >= WORD_HOLD);
                if holding
                    && !live.as_ref().is_some_and(Live::showing_auth)
                    && let Some(touch) = finger.as_mut()
                {
                    // One try per press, whether or not a word was there.
                    touch.moved = true;
                    if app.define_at(touch.start) {
                        // Lifting the finger now must not count as a tap.
                        finger = None;
                        next_page = None;
                        refresh(
                            &mut app,
                            &mut fb,
                            Refresh::Ui,
                            feedback.take().map(|(rect, _)| rect),
                            live.as_mut(),
                        )?;
                    }
                } else if finger.is_none()
                    && prepare_after.is_some_and(|time| Instant::now() >= time)
                {
                    prepare_after = None;
                    next_page = app.prepare_next_page();
                } else {
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
        if pending_write && last_write.elapsed() >= Duration::from_secs(1) {
            save(&app, state_path);
            pending_write = false;
            last_write = Instant::now();
        }
    }
    save(&app, state_path);
    Ok(())
}

fn report(action: &str, started: Instant) {
    eprintln!("Timing {action}: {} ms", started.elapsed().as_millis());
}

fn current_list(app: &App) -> bool {
    app.reader.is_none()
        && !app.search.active
        && app.library.menu.is_none()
        && !app.library.settings_open
}

fn reader_location(app: &App) -> Option<(u64, usize)> {
    app.reader
        .as_ref()
        .map(|reader| (reader.article.id, reader.page))
}

fn logical(app: &App, x: usize, y: usize) -> (i32, i32) {
    app.frame.logical_point(x, y)
}

fn pinch_geometry(app: &App, [a, b]: [Point; 2]) -> ((f32, f32), f32) {
    let scale = app.frame.scale();
    let (ax, ay) = (a.0 as f32 / scale, a.1 as f32 / scale);
    let (bx, by) = (b.0 as f32 / scale, b.1 as f32 / scale);
    (((ax + bx) / 2.0, (ay + by) / 2.0), (bx - ax).hypot(by - ay))
}

fn device(rect: Rect) -> DeviceRect {
    DeviceRect {
        x: rect.x as usize,
        y: rect.y as usize,
        w: rect.w as usize,
        h: rect.h as usize,
    }
}

#[derive(Debug)]
enum Refresh {
    Full,
    Repaint,
    Text,
    Photo,
    Ui,
}

fn refresh(
    app: &mut App,
    fb: &mut Framebuffer,
    kind: Refresh,
    feedback: Option<Rect>,
    live: Option<&mut Live>,
) -> Result<()> {
    refresh_prepared(app, fb, kind, feedback, live, None)
}

fn refresh_prepared(
    app: &mut App,
    fb: &mut Framebuffer,
    kind: Refresh,
    feedback: Option<Rect>,
    live: Option<&mut Live>,
    prepared: Option<PreparedPage>,
) -> Result<()> {
    let started = Instant::now();
    let old = app.render_prepared(prepared);
    if let Some(live) = live {
        live.draw_auth(app);
    }
    let whole_screen = matches!(kind, Refresh::Full | Refresh::Repaint);
    let single_region = matches!(kind, Refresh::Text | Refresh::Photo);
    let dark = app.state.reading.dark;
    let (wave, mode) = match (&kind, dark, app.driver_dark) {
        (Refresh::Full, true, true) => (8, true),
        (_, true, true) => (9, true),
        (Refresh::Ui, _, _) => (257, false),
        (Refresh::Photo, _, _) => (2, false),
        (_, true, false) => (3, false),
        (Refresh::Full, false, _) => (2, true),
        (_, false, _) => (4, true),
    };
    if (whole_screen || single_region) && std::env::var_os("KSTACK_TIMINGS").is_some() {
        eprintln!("Display update: {kind:?}, waveform {wave}, full={mode}.");
    }
    if whole_screen {
        fb.draw(
            &app.frame.pixels,
            DeviceRect {
                x: 0,
                y: 0,
                w: fb.width,
                h: fb.height,
            },
            wave,
            mode,
        )?;
    } else if single_region {
        // Submit changed page or photo rows together in one ink update.
        let rows = app.frame.changed_rows(&old);
        let feedback = feedback.map(|r| r.y as usize..(r.y + r.h) as usize);
        let rows = match (rows, feedback) {
            (Some(a), Some(b)) => Some(a.start.min(b.start)..a.end.max(b.end)),
            (a, b) => a.or(b),
        };
        if let Some(rows) = rows {
            fb.draw(
                &app.frame.pixels,
                DeviceRect {
                    x: 0,
                    y: rows.start,
                    w: fb.width,
                    h: rows.len(),
                },
                wave,
                mode,
            )?;
        }
    } else {
        let mut areas = app.frame.changed_regions(&old);
        if let Some(rect) = feedback {
            areas.push(rect);
        }
        for area in areas {
            fb.draw(&app.frame.pixels, device(area), wave, mode)?;
        }
    }
    if mode {
        eprintln!("Frame submitted in {} ms.", started.elapsed().as_millis());
    }
    Ok(())
}

fn save(app: &App, path: &Path) {
    if let Err(error) = store::write(path, &app.state) {
        eprintln!("Could not store reader position: {error}");
    }
}

fn update_status(app: &mut App) {
    if let Ok(output) = Command::new("date").arg("+%H:%M").output() {
        app.library.clock = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    }
    if let Some(battery) =
        property("com.lab126.powerd", "battLevel").and_then(|value| value.parse().ok())
    {
        app.library.battery = battery;
    }
    match property("com.lab126.cmd", "wirelessEnable").as_deref() {
        Some("0") => app.library.connection = Connection::WifiOff,
        Some("1") if app.library.connection == Connection::WifiOff => {
            app.library.connection = Connection::Offline;
        }
        _ => {}
    }
}

fn stock_dark() -> Option<bool> {
    match property("com.lab126.winmgr", "epdcMode").as_deref() {
        Some("Y8") => Some(false),
        Some("Y8INV") => Some(true),
        _ => None,
    }
}

fn set_status_bar(visible: bool) {
    let _ = Command::new(if visible { "start" } else { "stop" })
        .arg("statusbar")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn set_theme(app: &mut App, fb: &Framebuffer) -> Result<bool> {
    app.driver_dark = app.state.driver_dark;
    let night = app.driver_dark && app.state.reading.dark;
    if let Err(error) = fb.night(night) {
        if !night {
            return Err(error.into());
        }
        eprintln!("The Kindle refused driver dark mode: {error}");
        app.driver_dark = false;
        fb.night(false)?;
    }
    Ok(app.driver_dark && app.state.reading.dark)
}

fn update_frontlight(app: &mut App) {
    let Some(reader) = app.reader.as_mut() else {
        return;
    };
    for (name, value) in [
        ("flIntensity", &mut reader.light),
        ("currentAmberLevel", &mut reader.warmth),
    ] {
        if let Some(level) =
            property("com.lab126.powerd", name).and_then(|level| level.parse::<u8>().ok())
        {
            *value = level.min(24);
        }
    }
}

fn property(service: &str, name: &str) -> Option<String> {
    let output = Command::new("lipc-get-prop")
        .args([service, name])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn set_light(brightness: u8, warmth: u8) {
    for (property, value) in [("flIntensity", brightness), ("currentAmberLevel", warmth)] {
        let _ = Command::new("lipc-set-prop")
            .args(["com.lab126.powerd", property, &value.to_string()])
            .status();
    }
}
