use kstack_core::{
    DESIGN_HEIGHT, DESIGN_WIDTH,
    gfx::{Frame, Theme},
    ui::{Graphics, library},
};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut screen = "inbox".to_owned();
    let mut theme = Theme::Dark;
    let mut fixtures = None;
    let mut output = None;
    let mut quantize = true;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--screen" => screen = args.next().ok_or("Enter a screen after --screen.")?,
            "--theme" => {
                theme = match args.next().as_deref() {
                    Some("light") => Theme::Light,
                    Some("dark") => Theme::Dark,
                    _ => return Err("Use light or dark after --theme.".into()),
                }
            }
            "--fixtures" => {
                fixtures = Some(PathBuf::from(
                    args.next().ok_or("Enter a directory after --fixtures.")?,
                ))
            }
            "--out" => {
                output = Some(PathBuf::from(
                    args.next().ok_or("Enter a PNG path after --out.")?,
                ))
            }
            "--full-grey" => quantize = false,
            _ => return Err(format!("Unknown argument: {flag}").into()),
        }
    }
    let output = output.ok_or("Set --out to a PNG path.")?;
    let mut frame = Frame::new(DESIGN_WIDTH, DESIGN_HEIGHT);
    library::render(
        &mut frame,
        &mut Graphics::default(),
        &sim::library(&screen, fixtures.as_deref())?,
        Some(&sim::thumbnails()),
    );
    frame.finish(theme, quantize);
    if let Some(parent) = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    frame.save_png(&output)?;
    Ok(())
}
