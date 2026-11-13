use crate::{
    framebuffer::{self, Framebuffer, Rect},
    input::{Input, Touch},
    screen::ScreenCover,
};
use fontdue::{Font, FontSettings};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Cursor},
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SHOT: &str = "/mnt/us/kstack-m0/shot.png";
const FONT_DIR: &str = "/usr/java/lib/fonts";
const WAVEFORMS: [(&str, u32, bool); 8] = [
    ("GC16", 2, true),
    ("DU", 1, false),
    ("GL16", 3, false),
    ("GLR16", 4, true),
    ("A2", 6, false),
    ("AUTO", 257, false),
    ("GCK16", 8, true),
    ("GLKW16", 9, true),
];

const SAMPLE: [&[&str]; 2] = [
    &[
        "The rain had stopped before dawn, but a little water",
        "still ran down the stone steps. The keeper stood at",
        "the top and listened. At this hour a boat sounded",
        "closer than it was. He could hear the engine before",
        "he could see the light at the bend.",
        "",
        "By the time the first boat came through, the sky",
        "above the lock was the color of old tin. He pushed",
        "the gate until it met the water. For a moment the",
        "only sound was the chain running over the wheel.",
    ],
    &[
        "The boy came down from the village with two cups",
        "wrapped in a blue cloth. He put one on the wall and",
        "sat beside it. The far bank was empty now. A single",
        "heron stepped out of the grass and stood so still",
        "that the light seemed to move around it.",
        "",
        "They stayed until the tea was cold. The keeper",
        "went back to his cottage with the two empty cups.",
        "The boy set off along the towpath. Behind him, the",
        "water reached the bottom step and went on rising.",
    ],
];

pub(crate) static EXIT: AtomicBool = AtomicBool::new(false);
pub(crate) static SNAPSHOT: AtomicBool = AtomicBool::new(false);

extern "C" fn signal(number: libc::c_int) {
    if number == libc::SIGUSR1 {
        SNAPSHOT.store(true, Ordering::Relaxed);
    } else {
        EXIT.store(true, Ordering::Relaxed);
    }
}

pub(crate) fn install_signals() -> io::Result<()> {
    for number in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGUSR1] {
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = signal as *const () as usize;
        if unsafe { libc::sigaction(number, &action, std::ptr::null_mut()) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

pub(crate) struct PowerEvents {
    child: Child,
    pub(crate) events: Receiver<String>,
}

impl PowerEvents {
    pub(crate) fn start() -> io::Result<Self> {
        let mut command = Command::new("lipc-wait-event");
        command
            .args([
                "-m",
                "-s",
                "0",
                "com.lab126.powerd",
                "goingToScreenSaver,outOfScreenSaver,usbConfigured",
            ])
            .stdout(Stdio::piped());
        let parent = std::process::id();
        // The listener must stop even if the display test gets SIGKILL.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::getppid() as u32 != parent {
                    libc::_exit(1);
                }
                Ok(())
            });
        }
        let mut child = command.spawn()?;
        let stdout = child.stdout.take().expect("power event stream");
        let (sender, events) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self { child, events })
    }
}

impl Drop for PowerEvents {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Card,
    Software,
    Driver,
}

struct Layout {
    width: usize,
    height: usize,
    photo: Rect,
    buttons: [Rect; 4],
}

impl Layout {
    fn new(width: usize, height: usize) -> Self {
        let button_width = (width - 144) / 4;
        let buttons = std::array::from_fn(|index| Rect {
            x: 48 + index * (button_width + 16),
            y: height - 184,
            w: button_width,
            h: 108,
        });
        Self {
            width,
            height,
            photo: Rect {
                x: (width - 320) / 2,
                y: 760,
                w: 320,
                h: 320,
            },
            buttons,
        }
    }

    fn full(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            w: self.width,
            h: self.height,
        }
    }
}

struct Art {
    ui: Font,
    body: Font,
    earth: Vec<u8>,
}

impl Art {
    fn load() -> Result<Self> {
        fn font(name: &str) -> Result<Font> {
            Ok(Font::from_bytes(
                fs::read(format!("{FONT_DIR}/{name}"))?,
                FontSettings::default(),
            )?)
        }
        let reader =
            png::Decoder::new(Cursor::new(include_bytes!("../assets/earth.png"))).read_info()?;
        let mut reader = reader;
        let mut earth = vec![0; reader.output_buffer_size().ok_or("Invalid photo size.")?];
        let info = reader.next_frame(&mut earth)?;
        assert_eq!((info.width, info.height), (320, 320));
        assert_eq!(info.color_type, png::ColorType::Grayscale);
        Ok(Self {
            ui: font("Amazon-Ember-Regular.ttf")?,
            body: font("Bookerly-Regular.ttf")?,
            earth,
        })
    }
}

struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![255; width * height],
        }
    }

    fn fill(&mut self, rect: Rect, grey: u8) {
        for y in rect.y..(rect.y + rect.h).min(self.height) {
            let x = rect.x.min(self.width);
            let right = (rect.x + rect.w).min(self.width);
            self.pixels[y * self.width + x..y * self.width + right].fill(grey);
        }
    }

    fn invert(&mut self, rect: Rect) {
        for row in rect.y..rect.y + rect.h {
            let start = row * self.width + rect.x;
            for pixel in &mut self.pixels[start..start + rect.w] {
                *pixel = 255 - *pixel;
            }
        }
    }

    fn text(&mut self, font: &Font, size: f32, x: usize, baseline: usize, text: &str) {
        let mut pen = x as f32;
        for letter in text.chars() {
            let (metrics, alpha) = font.rasterize(letter, size);
            let left = pen.round() as i32 + metrics.xmin;
            let top = baseline as i32 - metrics.height as i32 - metrics.ymin;
            for y in 0..metrics.height {
                for x in 0..metrics.width {
                    let tx = left + x as i32;
                    let ty = top + y as i32;
                    if (0..self.width as i32).contains(&tx) && (0..self.height as i32).contains(&ty)
                    {
                        let pixel = &mut self.pixels[ty as usize * self.width + tx as usize];
                        *pixel = (u16::from(*pixel) * u16::from(255 - alpha[y * metrics.width + x])
                            / 255) as u8;
                    }
                }
            }
            pen += metrics.advance_width;
        }
    }

    fn save(&self, path: &str, night: bool) -> Result<()> {
        let temporary = format!("{path}.tmp");
        let mut encoder = png::Encoder::new(
            File::create(&temporary)?,
            self.width as u32,
            self.height as u32,
        );
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        if night {
            let display: Vec<_> = self.pixels.iter().map(|value| 255 - value).collect();
            writer.write_image_data(&display)?;
        } else {
            writer.write_image_data(&self.pixels)?;
        }
        writer.finish()?;
        fs::rename(temporary, path)?;
        Ok(())
    }
}

struct Screen {
    page: Page,
    turns: usize,
    wave: usize,
    dot: Option<(usize, usize)>,
}

impl Screen {
    fn waveform(&self, initial: bool) -> (u32, bool) {
        match self.page {
            Page::Card if !initial => {
                let (_, waveform, full) = WAVEFORMS[self.wave];
                (waveform, full)
            }
            Page::Card => (2, true),
            Page::Software if initial || self.turns.is_multiple_of(4) => (2, true),
            Page::Software => (4, true),
            Page::Driver if initial || self.turns.is_multiple_of(4) => (8, true),
            Page::Driver => (9, true),
        }
    }

    fn driver_night(&self) -> bool {
        self.page == Page::Driver || (self.page == Page::Card && self.wave >= 6)
    }

    fn draw(&self, layout: &Layout, art: &Art) -> Canvas {
        let mut frame = Canvas::new(layout.width, layout.height);
        let title = match self.page {
            Page::Card => "kstack display test",
            Page::Software => "A · Software dark",
            Page::Driver => "B · Driver dark",
        };
        frame.text(&art.ui, 52.0, 60, 116, title);
        if self.page == Page::Card {
            frame.text(
                &art.ui,
                30.0,
                60,
                180,
                "Count the steps. Tap anywhere above the buttons to change waveform.",
            );
            let step = (layout.width - 120) / 16;
            for i in 0..16 {
                frame.fill(
                    Rect {
                        x: 60 + i * step,
                        y: 225,
                        w: step,
                        h: 150,
                    },
                    i as u8 * 17,
                );
            }
            frame.text(
                &art.ui,
                30.0,
                60,
                437,
                &format!("Waveform · {}", WAVEFORMS[self.wave].0),
            );
            for (index, line) in SAMPLE[0][..5].iter().enumerate() {
                frame.text(&art.body, 42.0, 72, 490 + 54 * index, line);
            }
            for row in 0..layout.photo.h {
                let start = (layout.photo.y + row) * layout.width + layout.photo.x;
                let source = row * layout.photo.w;
                frame.pixels[start..start + layout.photo.w]
                    .copy_from_slice(&art.earth[source..source + layout.photo.w]);
            }
            frame.text(
                &art.ui,
                28.0,
                layout.photo.x + 48,
                1124,
                "Earth from Apollo 17",
            );
        } else {
            frame.text(
                &art.ui,
                30.0,
                60,
                185,
                &format!("Page {} · Tap the text or Next to turn", self.turns + 1),
            );
            for (index, line) in SAMPLE[self.turns % SAMPLE.len()].iter().enumerate() {
                frame.text(&art.body, 42.0, 104, 304 + 62 * index, line);
            }
        }
        for (label, rect) in [
            ("Test card", layout.buttons[0]),
            (
                if self.page == Page::Software {
                    "Try B"
                } else {
                    "Try A"
                },
                layout.buttons[1],
            ),
            ("Next", layout.buttons[2]),
            ("Exit", layout.buttons[3]),
        ] {
            frame.fill(rect, 0);
            frame.fill(
                Rect {
                    x: rect.x + 3,
                    y: rect.y + 3,
                    w: rect.w - 6,
                    h: rect.h - 6,
                },
                255,
            );
            frame.text(&art.ui, 32.0, rect.x + 22, rect.y + 64, label);
        }
        if let Some((x, y)) = self.dot {
            frame.fill(
                Rect {
                    x: x.saturating_sub(7),
                    y: y.saturating_sub(7),
                    w: 15,
                    h: 15,
                },
                0,
            );
        }
        if self.page == Page::Software {
            frame.invert(layout.full());
        } else if self.page == Page::Card && self.driver_night() {
            frame.invert(layout.photo);
        }
        frame
    }
}

fn present(
    fb: &mut Framebuffer,
    screen: &Screen,
    layout: &Layout,
    art: &Art,
    initial: bool,
) -> Result<Canvas> {
    let frame = screen.draw(layout, art);
    let (waveform, full) = screen.waveform(initial);
    fb.draw(&frame.pixels, layout.full(), waveform, full)?;
    Ok(frame)
}

pub fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode] if mode == "--probe" => {
            framebuffer::report()?;
            Input::open(kstack_core::DESIGN_WIDTH, kstack_core::DESIGN_HEIGHT, 0)?;
            return Ok(());
        }
        [mode, state] if mode == "--restore" => return Ok(framebuffer::restore(Path::new(state))?),
        [mode, state] if mode == "--ink" || mode == "--ink-b" || mode == "--ink-a" => {
            return run_screen(Path::new(state), mode);
        }
        _ => {}
    }
    Err("Use the kstack display test launcher.".into())
}

fn run_screen(state: &Path, mode: &str) -> Result<()> {
    let started = Instant::now();
    install_signals()?;
    let state_for_panic = state.to_owned();
    std::panic::set_hook(Box::new(move |error| {
        eprintln!("{error}");
        let _ = framebuffer::restore(&state_for_panic);
    }));
    let art = Art::load()?;
    let mut fb = Framebuffer::open(state)?;
    if fb.width < 1160 || fb.height < 1340 || fb.width > fb.height {
        return Err("The display test needs a portrait Paperwhite screen.".into());
    }
    let layout = Layout::new(fb.width, fb.height);
    let mut input = Input::open(fb.width, fb.height, fb.rotation)?;
    let power = PowerEvents::start()?;
    let cover = ScreenCover::new()?;
    input.grab(true)?;
    let mut screen = Screen {
        page: match mode {
            "--ink-a" => Page::Software,
            "--ink-b" => Page::Driver,
            _ => Page::Card,
        },
        turns: 0,
        wave: 0,
        dot: None,
    };
    let mut night = screen.driver_night();
    fb.night(night)?;
    cover.show()?;
    let mut frame = present(&mut fb, &screen, &layout, &art, true)?;
    eprintln!(
        "First frame submitted in {} ms after binary start.",
        started.elapsed().as_millis()
    );
    let mut sleep = false;
    let mut wake = None;
    let mut pressed = None;
    while !EXIT.load(Ordering::Relaxed) {
        while let Ok(event) = power.events.try_recv() {
            eprintln!("Power event: {event}");
            if event.starts_with("goingToScreenSaver") && !sleep {
                input.grab(false)?;
                cover.hide()?;
                sleep = true;
                pressed = None;
            } else if event.starts_with("outOfScreenSaver") && sleep {
                wake = Some(Instant::now() + Duration::from_millis(400));
            } else if event.starts_with("usbConfigured") {
                return Ok(());
            }
        }
        if wake.is_some_and(|time| Instant::now() >= time) {
            wake = None;
            input.grab(true)?;
            fb.night(night)?;
            cover.show()?;
            frame = present(&mut fb, &screen, &layout, &art, true)?;
            sleep = false;
        }
        if SNAPSHOT.swap(false, Ordering::Relaxed) {
            frame.save(SHOT, night)?;
        }
        if sleep {
            thread::sleep(Duration::from_millis(20));
            continue;
        }

        match input.next()? {
            Some(Touch::Down(x, y)) => {
                pressed = layout.buttons.iter().position(|rect| rect.contains(x, y));
                if let Some(index) = pressed {
                    let button = layout.buttons[index];
                    frame.invert(button);
                    fb.draw(&frame.pixels, button, if night { 9 } else { 1 }, night)?;
                    frame.invert(button);
                }
            }
            Some(Touch::Up(x, y)) => {
                let released = layout.buttons.iter().position(|rect| rect.contains(x, y));
                if pressed != released {
                    if let Some(index) = pressed.take() {
                        fb.draw(
                            &frame.pixels,
                            layout.buttons[index],
                            if night { 9 } else { 1 },
                            night,
                        )?;
                    }
                    continue;
                }
                let previous = screen.page;
                match released {
                    Some(0) => {
                        screen.page = Page::Card;
                        screen.wave = 0;
                        screen.dot = None;
                    }
                    Some(1) => {
                        screen.page = if screen.page == Page::Software {
                            Page::Driver
                        } else {
                            Page::Software
                        };
                        screen.turns = 0;
                        screen.dot = None;
                    }
                    Some(3) => break,
                    _ if screen.page == Page::Card => {
                        screen.wave = (screen.wave + 1) % WAVEFORMS.len();
                        screen.dot = released.is_none().then_some((x, y));
                    }
                    _ => screen.turns += 1,
                }
                pressed = None;
                if night != screen.driver_night() {
                    night = screen.driver_night();
                    fb.night(night)?;
                }
                frame = present(&mut fb, &screen, &layout, &art, previous != screen.page)?;
            }
            Some(Touch::Pinch { .. } | Touch::Cancel) => {
                if let Some(index) = pressed.take() {
                    fb.draw(
                        &frame.pixels,
                        layout.buttons[index],
                        if night { 9 } else { 1 },
                        night,
                    )?;
                }
            }
            Some(Touch::Move(_, _)) => {}
            None => thread::sleep(Duration::from_millis(5)),
        }
    }
    Ok(())
}
