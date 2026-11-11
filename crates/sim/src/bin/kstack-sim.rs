use kstack_core::{
    DESIGN_HEIGHT, DESIGN_WIDTH,
    gfx::{Frame, Theme},
    model::Menu,
    ui::{
        Graphics,
        library::{self, Action, Layout},
    },
};
use minifb::{Key, MouseButton, MouseMode, Window, WindowOptions};
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut window = Window::new(
        "kstack",
        DESIGN_WIDTH / 2,
        DESIGN_HEIGHT / 2,
        WindowOptions::default(),
    )?;
    window.set_target_fps(60);
    let mut library = sim::library("inbox", None)?;
    let thumbnails = sim::thumbnails();
    let mut gfx = Graphics::default();

    let mut pixels = vec![0; DESIGN_WIDTH / 2 * (DESIGN_HEIGHT / 2)];
    let mut layout = Layout::default();
    let mut touch: Option<((i32, i32), Instant)> = None;
    let mut dirty = true;
    let mut theme = Theme::Dark;
    while window.is_open() {
        if dirty {
            let mut frame = Frame::new(DESIGN_WIDTH, DESIGN_HEIGHT);
            layout = library::render(&mut frame, &mut gfx, &library, Some(&thumbnails));
            frame.finish(theme, true);
            for (index, pixel) in pixels.iter_mut().enumerate() {
                let x = index % (DESIGN_WIDTH / 2) * 2;
                let y = index / (DESIGN_WIDTH / 2) * 2;
                *pixel = u32::from(frame.pixels[y * frame.width + x]) * 0x010101;
            }
            dirty = false;
        }
        window.update_with_buffer(&pixels, DESIGN_WIDTH / 2, DESIGN_HEIGHT / 2)?;
        if window.is_key_pressed(Key::Escape, minifb::KeyRepeat::No) {
            if !library.settings_open && library.menu.is_none() {
                break;
            }
            library.settings_open = false;
            library.menu = None;
            dirty = true;
        }
        if window.is_key_pressed(Key::T, minifb::KeyRepeat::No) {
            theme = if theme == Theme::Dark {
                Theme::Light
            } else {
                Theme::Dark
            };
            dirty = true;
        }
        let position = window
            .get_mouse_pos(MouseMode::Clamp)
            .map(|(x, y)| (x as i32, y as i32));
        if window.get_mouse_down(MouseButton::Left) {
            if touch.is_none() {
                touch = position.map(|position| (position, Instant::now()));
            }
            continue;
        }
        let Some(((x0, y0), down)) = touch.take() else {
            continue;
        };
        let Some((x, y)) = position else { continue };
        let (dx, dy) = (x - x0, y - y0);
        let axis = if dx.abs() >= dy.abs() { dx } else { dy };
        if axis.abs() >= 40 && down.elapsed() <= Duration::from_millis(700) {
            if library.menu.is_some() && dy >= 40 {
                library.menu = None;
            } else if library.menu.is_none() && !library.settings_open {
                library.page = if axis < 0 {
                    (library.page + 1).min(layout.pages - 1)
                } else {
                    library.page.saturating_sub(1)
                };
            }
        } else if let Some(action) = layout.at(x, y) {
            match action {
                Action::Tab(tab) => {
                    library.tab = tab;
                    library.page = 0;
                }
                Action::MainMenu => library.menu = Some(Menu::Main),
                Action::Close => {
                    library.menu = None;
                    library.settings_open = false;
                }
                Action::Settings => {
                    library.menu = None;
                    library.settings_open = true;
                }
                Action::Exit => break,
                Action::Post(index) if down.elapsed() >= Duration::from_millis(500) => {
                    library.menu = Some(Menu::Row(index))
                }
                Action::Setting(0) => library.settings.thumbnails = !library.settings.thumbnails,
                Action::Setting(1) => library.settings.hide_media = !library.settings.hide_media,
                Action::Setting(3) => {
                    library.settings.download_images = !library.settings.download_images
                }
                Action::Setting(6) => {
                    library.settings.sync_read_state = !library.settings.sync_read_state
                }
                _ => {}
            }
        }
        dirty = true;
    }
    Ok(())
}
