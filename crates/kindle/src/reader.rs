use crate::{
    framebuffer::{self, Framebuffer, Rect as DeviceRect},
    ink::{self, PowerEvents},
    input::{Input, Touch},
    live::Live,
    screen::ScreenCover,
};
use kstack_core::{
    app::{App, Effect, PreparedPage},
    demo,
    gfx::Rect,
    model::Connection,
    store,
};
use std::{
    path::Path,
    process::Command,
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const DATA: &str = "/mnt/us/kstack/data";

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
    app.quantize = false;
    eprintln!("Loaded {faces} device font faces.");
    let mut input = Input::open(fb.width, fb.height, fb.rotation)?;
    let power = PowerEvents::start()?;
    let cover = ScreenCover::new()?;
    input.grab(true)?;
    let mut night = app.driver_dark && app.state.reading.dark;
    fb.night(night)?;
    cover.show()?;
    refresh(&mut app, &mut fb, Refresh::Full, None, live.as_mut())?;
    eprintln!(
        "First frame submitted in {} ms after binary start.",
        started.elapsed().as_millis()
    );

    let mut sleeping = false;
    let mut wake = None;
    let mut finger: Option<((i32, i32), Instant)> = None;
    let mut feedback = None;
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
                cover.hide()?;
                sleeping = true;
                finger = None;
                feedback = None;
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
            fb.night(night)?;
            input.grab(true)?;
            update_status(&mut app);
            if let Some(live) = live.as_mut() {
                live.auto_download(&mut app);
            }
            cover.show()?;
            refresh(&mut app, &mut fb, Refresh::Full, None, live.as_mut())?;
            prepare_after = Some(Instant::now() + Duration::from_millis(100));
            sleeping = false;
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
        if let Some(live) = live.as_mut() {
            let before = reader_location(&app);
            let started = Instant::now();
            if live.poll(&mut app) {
                next_page = None;
                let after = reader_location(&app);
                let opened = after.is_some_and(|(id, _)| before.map(|entry| entry.0) != Some(id));
                let kind = if opened { Refresh::Full } else { Refresh::Ui };
                refresh(&mut app, &mut fb, kind, None, Some(live))?;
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
        match input.next()? {
            Some(Touch::Down(x, y)) => {
                let started = Instant::now();
                let position = logical(&app, x, y);
                finger = Some((position, started));
                let showing_auth = live.as_mut().is_some_and(|live| {
                    live.touch();
                    live.showing_auth()
                });
                if !showing_auth && let Some(rect) = app.feedback_at(position.0, position.1) {
                    let rect = app.frame.screen_rect(rect);
                    app.frame.invert_pixels(rect);
                    fb.draw(
                        &app.frame.pixels,
                        device(rect),
                        if night { 9 } else { 1 },
                        night,
                    )?;
                    app.frame.invert_pixels(rect);
                    feedback = Some(rect);
                    if timings {
                        report("press feedback", started);
                    }
                }
            }
            Some(Touch::Move(x, y)) => {
                if let Some((start, _)) = finger
                    && app.scrub(start, logical(&app, x, y).0)
                {
                    next_page = None;
                    refresh(&mut app, &mut fb, Refresh::Ui, None, live.as_mut())?;
                }
            }
            Some(Touch::Up(x, y)) => {
                let started = Instant::now();
                let Some((start, down)) = finger.take() else {
                    continue;
                };
                let end = logical(&app, x, y);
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
                let effect = if auth {
                    live.as_mut().unwrap().auth_tap(&mut app, start, end)
                } else {
                    app.gesture(start, end, down.elapsed())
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
                }
                if effect == Effect::Exit {
                    break;
                }
                if effect == Effect::Refresh {
                    update_status(&mut app);
                }
                if let Effect::Light(brightness, warmth) = effect {
                    set_light(brightness, warmth);
                }
                let current = reader_location(&app);
                if let Some(live) = live.as_mut() {
                    live.reading(&app, previous, current);
                }
                let changed_article = previous.map(|(id, _)| id) != current.map(|(id, _)| id);
                let mut refresh_kind = Refresh::Ui;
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
                    let next_night = app.driver_dark && app.state.reading.dark;
                    if next_night != night {
                        night = next_night;
                        fb.night(night)?;
                    }
                    save(&app, state_path);
                    last_write = Instant::now();
                } else if previous != current && current.is_some() {
                    page_turns += 1;
                    let every = usize::from(app.library.settings.full_refresh);
                    refresh_kind = if every > 0 && page_turns.is_multiple_of(every) {
                        Refresh::Full
                    } else {
                        Refresh::Text
                    };
                }
                refresh_prepared(
                    &mut app,
                    &mut fb,
                    refresh_kind,
                    feedback.take(),
                    live.as_mut(),
                    next_page.take(),
                )?;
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
                    } else if page != app.library.page && current.is_none() {
                        report("list page turn", started);
                    } else if changing_appearance {
                        report("appearance change", started);
                    }
                }
                pending_write = true;
            }
            None => {
                if finger.is_none() && prepare_after.is_some_and(|time| Instant::now() >= time) {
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
    app.reader.is_none() && app.library.menu.is_none() && !app.library.settings_open
}

fn reader_location(app: &App) -> Option<(u64, usize)> {
    app.reader
        .as_ref()
        .map(|reader| (reader.article.id, reader.page))
}

fn logical(app: &App, x: usize, y: usize) -> (i32, i32) {
    (
        (x as f32 / app.frame.scale()).round() as i32,
        (y as f32 / app.frame.scale()).round() as i32,
    )
}

fn device(rect: Rect) -> DeviceRect {
    DeviceRect {
        x: rect.x as usize,
        y: rect.y as usize,
        w: rect.w as usize,
        h: rect.h as usize,
    }
}

enum Refresh {
    Full,
    Text,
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
    let full = matches!(kind, Refresh::Full);
    let text = matches!(kind, Refresh::Text);
    let night = app.driver_dark && app.state.reading.dark;
    let (wave, mode) = match (kind, night) {
        (Refresh::Full, true) => (8, true),
        (Refresh::Full, false) => (2, true),
        (_, true) => (9, true),
        (Refresh::Text, false) => (4, true),
        (Refresh::Ui, false) => (257, false),
    };
    if full {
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
    } else if text {
        // One ink update avoids queuing a separate waveform for each
        // paragraph and footer on the same page turn.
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
    if property("com.lab126.cmd", "wirelessEnable").as_deref() == Some("0") {
        app.library.connection = Connection::WifiOff;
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
