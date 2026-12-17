use kstack_core::{DESIGN_HEIGHT, DESIGN_WIDTH, app::Effect, demo, store};
use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};
use std::{path::PathBuf, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixtures = None;
    let mut path = PathBuf::from("out/sim-state.json");
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--fixtures" => {
                fixtures = Some(PathBuf::from(
                    args.next().ok_or("Enter a fixture directory.")?,
                ))
            }
            "--state" => path = PathBuf::from(args.next().ok_or("Enter a state file path.")?),
            _ => return Err(format!("Unknown argument: {flag}").into()),
        }
    }
    let width = DESIGN_WIDTH / 2;
    let height = DESIGN_HEIGHT / 2;
    let mut window = Window::new("kstack", width, height, WindowOptions::default())?;
    window.set_target_fps(60);
    let state = store::read(&path).unwrap_or_default();
    let mut app = demo::app(state, DESIGN_WIDTH, DESIGN_HEIGHT, fixtures.as_deref());
    app.dictionary =
        kstack_core::dictionary::Dictionary::open(std::path::Path::new("out/dictionary.kdict"))
            .ok();
    let mut pixels = vec![0; width * height];
    let mut touch: Option<((i32, i32), Instant)> = None;
    let mut dirty = true;
    while window.is_open() {
        if dirty {
            app.render();
            for (index, pixel) in pixels.iter_mut().enumerate() {
                let x = index % width * 2;
                let y = index / width * 2;
                *pixel = u32::from(app.frame.pixels[y * DESIGN_WIDTH + x]) * 0x010101;
            }
            dirty = false;
        }
        window.update_with_buffer(&pixels, width, height)?;
        let mut effect = Effect::None;
        if window.is_key_pressed(Key::Escape, KeyRepeat::No) {
            effect = app.back();
            dirty = true;
        }
        if window.is_key_pressed(Key::Left, KeyRepeat::No) {
            effect = app.turn(false);
            dirty = true;
        }
        if window.is_key_pressed(Key::Right, KeyRepeat::No) {
            effect = app.turn(true);
            dirty = true;
        }
        if window.is_key_pressed(Key::T, KeyRepeat::No) {
            app.state.reading.dark = !app.state.reading.dark;
            if let Some(reader) = app.reader.as_mut() {
                reader.settings.dark = app.state.reading.dark;
            }
            dirty = true;
        }
        let position = window
            .get_mouse_pos(MouseMode::Clamp)
            .map(|(x, y)| (x as i32, y as i32));
        if window.get_mouse_down(MouseButton::Left) {
            if let Some((start, _)) = touch {
                if let Some((x, _)) = position {
                    dirty |= app.scrub(start, x);
                }
            } else {
                touch = position.map(|position| (position, Instant::now()));
            }
        } else if let Some((start, down)) = touch.take()
            && let Some(position) = position
        {
            effect = app.gesture(start, position, down.elapsed());
            dirty = true;
        }
        if effect == Effect::Exit {
            break;
        }
        demo::search(&mut app, &effect);
        if dirty && touch.is_none() {
            store::write(&path, &app.state)?;
        }
    }
    store::write(&path, &app.state)?;
    Ok(())
}
