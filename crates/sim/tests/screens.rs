use kstack_core::{
    DESIGN_HEIGHT, DESIGN_WIDTH,
    gfx::{Bitmap, Frame, Theme},
    ui::{Graphics, library},
};

#[test]
fn library_screens_match_reference_pixels() {
    let thumbnails = sim::thumbnails();
    let mut graphics = Graphics::default();
    for screen in [
        "inbox",
        "saved",
        "history",
        "for-you",
        "offline",
        "settings",
        "row-menu",
        "main-menu",
    ] {
        let sample = sim::library(screen, None).unwrap();
        for (name, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
            let file = format!(
                "{}/tests/golden/{screen}-{name}.png",
                env!("CARGO_MANIFEST_DIR")
            );
            let reference = Bitmap::png(&std::fs::read(file).unwrap()).unwrap();
            let mut frame = Frame::new(DESIGN_WIDTH, DESIGN_HEIGHT);
            library::render(&mut frame, &mut graphics, &sample, Some(&thumbnails));
            frame.finish(theme, true);
            assert_eq!(
                (frame.width, frame.height),
                (reference.width, reference.height)
            );
            assert!(
                frame.pixels == reference.pixels,
                "The {screen} screen changed in the {name} theme."
            );
        }
    }
}
