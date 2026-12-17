use kstack_core::{
    DESIGN_HEIGHT, DESIGN_WIDTH,
    app::Effect,
    content::{self, Article, Block, Equation, Span},
    demo,
    gfx::{Bitmap, Frame, Rect, WIDTH},
    paginate::{self, Item, Position, Reading},
    store::{self, State},
    text::Fonts,
    ui::reader::{self, Action, Overlay},
};
use serde_json::Value;
use std::{path::PathBuf, time::Duration};

#[test]
fn portrait_photo_uses_its_drawn_bounds_and_closes_only_from_outside() {
    let mut app = demo::app(State::default(), DESIGN_WIDTH, DESIGN_HEIGHT, None);
    let article = app.articles.get_mut(&2).unwrap();
    let cover = article.cover.as_mut().unwrap();
    (cover.width, cover.height) = (240, 540);
    app.images.insert(
        cover.src.clone(),
        Bitmap {
            width: 240,
            height: 540,
            pixels: vec![119; 240 * 540],
        },
    );
    app.open(2);
    let reader = app.reader.as_mut().unwrap();
    reader.page = reader
        .pages
        .iter()
        .position(|page| {
            page.items
                .iter()
                .any(|item| matches!(item, Item::Image { .. }))
        })
        .expect("The portrait photo should appear on a page");
    let reader = app.reader.as_ref().unwrap();
    let layout = reader::render(&mut app.frame, &mut app.gfx, reader, &app.images);
    let (bounds, image) = layout
        .hits
        .iter()
        .find(|(_, action)| matches!(action, Action::Image(_)))
        .unwrap();
    let y = bounds.y + bounds.h / 2;
    assert!(bounds.x > reader.settings.margin());
    assert_ne!(layout.at(bounds.x - 1, y), Some(image));
    assert_eq!(layout.at(bounds.x, y), Some(image));
    assert_eq!(layout.at(bounds.x + bounds.w - 1, y), Some(image));
    assert_ne!(layout.at(bounds.x + bounds.w, y), Some(image));
    let page = reader.page;
    app.render();
    let tap = |app: &mut kstack_core::app::App, point| {
        app.gesture(point, point, Duration::from_millis(60))
    };
    let center = (WIDTH / 2, y);
    tap(&mut app, center);
    assert!(app.viewing_photo());
    app.render();
    tap(&mut app, center);
    assert!(app.viewing_photo());
    app.gesture(center, (80, y), Duration::from_millis(130));
    assert!(app.viewing_photo());
    tap(&mut app, (12, y));
    assert!(!app.viewing_photo());
    assert_eq!(app.reader.unwrap().page, page);
}

#[test]
fn pixel_positions_respect_image_edges_on_the_kindle_and_simulator() {
    for width in [632, 1264, 1272] {
        let frame = Frame::new(width, 1696);
        for x in 0..WIDTH {
            let start = frame.pixels_for(x) as usize;
            let end = frame.pixels_for(x + 1) as usize;
            assert_eq!(frame.logical_point(start, start).0, x);
            assert_eq!(frame.logical_point(end - 1, end - 1).1, x);
        }
    }
}

#[test]
fn the_kindle_settings_corner_keeps_the_rest_of_the_top_edge_for_reader_controls() {
    let mut app = demo::app(State::default(), DESIGN_WIDTH, DESIGN_HEIGHT, None);
    app.kindle_quick_settings = true;
    app.open(2);
    app.render();
    let corner = (610, 19);
    let center = (315, 19);
    assert_eq!(
        app.gesture(corner, corner, Duration::from_millis(60)),
        Effect::KindleSettings
    );
    assert!(matches!(
        app.reader.as_ref().unwrap().overlay,
        Overlay::None
    ));
    assert_eq!(
        app.gesture(center, center, Duration::from_millis(60)),
        Effect::None
    );
    assert!(matches!(
        app.reader.as_ref().unwrap().overlay,
        Overlay::Bars { .. }
    ));
}

#[test]
fn older_state_gets_the_driver_dark_default_and_keeps_reading_preferences() {
    let mut state: State =
        serde_json::from_str(r#"{"driver_dark":false,"reading":{"size":8,"margin":0}}"#).unwrap();
    assert!(state.driver_dark);
    assert_eq!((state.reading.size, state.reading.margin), (8, 0));
    state.driver_dark = false;
    let saved = serde_json::to_string(&state).unwrap();
    assert!(!serde_json::from_str::<State>(&saved).unwrap().driver_dark);
}

#[test]
fn extracts_reading_blocks_and_notes() {
    let (blocks, notes) = content::parse(
        "<p>Start <b>bold</b> <a href='#footnote-2'>2</a> here.</p>
         <div class='poll-embed'>hidden widget</div><ul><li>First<ul><li>Nested</li></ul></li></ul>
         <div class='footnote'><a class='footnote-number' id='footnote-2'>2</a>
         <div class='footnote-content'><p>End note.</p></div></div>",
    );
    let Block::Paragraph(spans) = &blocks[0] else {
        panic!("Expected a paragraph.");
    };
    assert_eq!(
        spans
            .iter()
            .map(|span| span.text.as_str())
            .collect::<String>(),
        "Start bold 2 here."
    );
    assert!(spans.iter().any(|span| span.bold));
    assert!(spans.iter().any(|span| span.footnote == Some(2)));
    assert!(matches!(blocks[2], Block::ListItem { depth: 1, .. }));
    assert_eq!(blocks.len(), 3);
    assert_eq!(notes[&2].len(), 1);
}

#[test]
fn keeps_the_reading_position_across_reflow_and_reopen() {
    let mut app = demo::app(State::default(), DESIGN_WIDTH, DESIGN_HEIGHT, None);
    app.open(2);
    app.turn(true);
    let position = app.state.posts[&2].position;
    assert!(position > Position::default());
    let mut state: State =
        serde_json::from_str(&serde_json::to_string(&app.state).unwrap()).unwrap();
    state.reading.size = 9;
    let opened = demo::app(state, DESIGN_WIDTH, DESIGN_HEIGHT, None);
    let reader = opened.reader.unwrap();
    assert_eq!(
        reader.page,
        paginate::page_containing(&reader.pages, position)
    );
}

#[test]
fn reopening_does_not_replace_the_saved_character_position() {
    let position = Position { block: 3, byte: 17 };
    let mut state = State {
        current: Some(2),
        ..State::default()
    };
    state.posts.entry(2).or_default().position = position;
    let app = demo::app(state, DESIGN_WIDTH, DESIGN_HEIGHT, None);
    assert_eq!(app.state.posts[&2].position, position);
}

#[test]
fn a_prepared_page_matches_a_fresh_draw_even_if_reading_speed_changes() {
    let mut app = demo::app(State::default(), DESIGN_WIDTH, DESIGN_HEIGHT, None);
    app.open(2);
    for _ in 0..3 {
        let before = app.reader.as_ref().unwrap().page;
        let prepared = app
            .prepare_next_page()
            .expect("The sample has another page.");
        assert_eq!(app.reader.as_ref().unwrap().page, before);
        app.turn(true);
        app.reader.as_mut().unwrap().wpm = 124;
        app.render_prepared(Some(prepared));
        let prepared_pixels = app.frame.pixels.clone();
        app.render();
        assert_eq!(prepared_pixels, app.frame.pixels);
    }
}

#[test]
fn a_paid_body_can_keep_an_excerpt_without_becoming_a_preview() {
    let opening = "<p>Here is the introduction.</p>";
    let extra = "<p>Only paying readers receive the rest of the article.</p>".repeat(30);
    let preview = serde_json::json!({
        "post":{"id":12,"audience":"only_paid","hidden":true,
            "body_html":opening,"truncated_body_text":"Here is the introduction."}
    });
    let mut paid = serde_json::json!({
        "post":{"id":12,"audience":"only_paid","body_html":format!("{opening}{extra}"),
            "truncated_body_text":"Here is the introduction."}
    });
    assert!(Article::from_response(&preview).unwrap().is_preview());
    assert!(Article::from_paid_comparison(&preview, &preview).is_none());
    let full = Article::from_paid_comparison(&paid, &preview).unwrap();
    assert!(!full.is_preview());
    assert_eq!(full.blocks.len(), 31);
    paid["post"]["inboxItem"] = serde_json::json!({"is_preview":true});
    assert!(Article::from_paid_comparison(&paid, &preview).is_none());
}

#[test]
fn a_footnote_closes_to_the_same_reading_page() {
    let mut app = demo::app(State::default(), DESIGN_WIDTH, DESIGN_HEIGHT, None);
    app.open(2);
    let mut note = None;
    for _ in 0..app.reader.as_ref().unwrap().pages.len() {
        app.render();
        let mut preview = Frame::new(DESIGN_WIDTH, DESIGN_HEIGHT);
        let layout = reader::render(
            &mut preview,
            &mut app.gfx,
            app.reader.as_ref().unwrap(),
            &app.images,
        );
        if let Some((hit, _)) = layout
            .hits
            .iter()
            .find(|(_, action)| *action == Action::Footnote(1))
        {
            let tap = (hit.x + hit.w + 9, hit.y + hit.h / 2);
            assert!(!hit.contains(tap.0, tap.1));
            assert_eq!(layout.at(tap.0, tap.1), Some(&Action::Footnote(1)));
            note = Some(tap);
            break;
        }
        app.turn(true);
    }
    let tap = note.expect("The sample has a tappable footnote.");
    let before = app.frame.pixels.clone();
    app.gesture(tap, tap, Duration::from_millis(80));
    assert!(matches!(
        app.reader.as_ref().unwrap().overlay,
        Overlay::Footnote { id: 1, .. }
    ));
    app.render();
    assert_ne!(app.frame.pixels, before);
    app.gesture((30, 30), (30, 30), Duration::from_millis(80));
    app.render();
    assert_eq!(app.frame.pixels, before);
}

#[test]
fn a_link_next_to_a_footnote_keeps_its_own_target() {
    let link = Action::Link("https://example.com".into());
    let layout = reader::Layout {
        hits: vec![
            (Rect::new(0, 0, 632, 840), Action::Next),
            (Rect::new(105, 100, 10, 30), Action::Footnote(1)),
            (Rect::new(122, 100, 60, 30), link.clone()),
        ],
    };
    assert_eq!(layout.at(120, 118), Some(&Action::Footnote(1)));
    assert_eq!(layout.at(127, 118), Some(&link));
    assert_eq!(layout.at(160, 145), Some(&Action::Next));
}

#[test]
fn wrapped_table_rows_keep_their_headers_and_reading_positions() {
    let cell = |text: &str| {
        vec![Span {
            text: text.into(),
            ..Span::default()
        }]
    };
    let mut rows = vec![vec![cell("#"), cell("Author"), cell("Description")]];
    for index in 1..=6 {
        let mut description = cell(&format!("Row {index} {}", "some longer text ".repeat(13)));
        description.push(Span {
            text: "x^2".into(),
            equation: Some(Equation {
                src: "local:math.png".into(),
                width: 64,
                height: 40,
                baseline: 36,
            }),
            ..Span::default()
        });
        rows.push(vec![cell(&index.to_string()), cell("Russell"), description]);
    }
    let article = Article {
        blocks: vec![Block::Table(rows)],
        ..Article::default()
    };
    let settings = Reading::default();
    let mut fonts = Fonts::default();
    let pages = paginate::paginate(&article, &mut fonts, &settings, 350);
    assert!(pages.len() > 1);
    let mut count = 0;
    for page in &pages {
        assert!(matches!(
            page.items[0],
            Item::TableRow { heading: true, .. }
        ));
        for item in &page.items[1..] {
            let Item::TableRow {
                y,
                height,
                cells,
                heading: false,
            } = item
            else {
                panic!("Expected a table row.");
            };
            count += 1;
            assert!(y + height < 326);
            assert!(cells[0].width < cells[2].width / 2);
            assert_eq!(cells[0].lines[0].pieces[0].text, count.to_string());
            assert_eq!(cells[1].lines.len(), 1);
            assert_eq!(cells[1].lines[0].pieces[0].text, "Russell");
            assert!(cells[2].lines.len() > 1);
            assert!(
                cells[2]
                    .lines
                    .iter()
                    .flat_map(|line| &line.pieces)
                    .any(|piece| piece.equation.is_some())
            );
        }
    }
    assert_eq!(count, 6);
    assert!(
        pages
            .windows(2)
            .all(|pair| pair[0].position < pair[1].position)
    );
    let position = pages[1].position;
    let preview = paginate::preview_from(&article, &mut fonts, &settings, 350, position).unwrap();
    let first_body_number = |page: &paginate::Page| {
        let Item::TableRow {
            cells,
            heading: false,
            ..
        } = &page.items[1]
        else {
            panic!("Expected a table row.");
        };
        cells[0].lines[0].pieces[0].text.clone()
    };
    assert_eq!(first_body_number(&preview), first_body_number(&pages[1]));
}

#[test]
fn paginates_local_substack_samples_without_vertical_overflow() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let samples = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("post-"));
    let mut fonts = Fonts::default();
    let mut articles = vec![demo::article("article")];
    for entry in samples {
        let response: Value = store::read(&entry.path()).unwrap();
        let article = Article::from_response(&response).unwrap();
        assert!(
            !article.blocks.is_empty(),
            "Post {} has no blocks.",
            article.id
        );
        articles.push(article);
    }
    for article in articles {
        let settings = Reading::default();
        let pages = paginate::paginate(&article, &mut fonts, &settings, 840);
        assert!(!pages.is_empty());
        for (index, page) in pages.iter().enumerate() {
            for item in &page.items {
                let bottom = match item {
                    Item::Line(line) => line.y + line.height,
                    Item::Publication { y, .. } => y + 26,
                    Item::Image { y, height, .. } => y + height,
                    Item::Rule { y, .. } => y + 2,
                    Item::End { y } => y + 90,
                    Item::CardFrame { y, height, .. } => y + height,
                    Item::TableRow { y, height, .. } => y + height + 1,
                };
                assert!(
                    bottom <= 816,
                    "Post {}, page {}, bottom {bottom}.",
                    article.id,
                    index + 1
                );
            }
        }
    }
}

/// Writes a one-block dictionary in the format `scripts/build-dictionary.py` produces.
fn dictionary_file(name: &str, key: &str, lines: &str) -> PathBuf {
    let text = format!("K\t{key}\n{lines}\n");
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(text.as_bytes(), 6);
    let mut file = b"KDICT\x01\0\0".to_vec();
    file.extend(1u32.to_le_bytes());
    file.extend((20 + packed.len() as u64).to_le_bytes());
    file.extend(&packed);
    file.extend(20u64.to_le_bytes());
    file.extend((packed.len() as u32).to_le_bytes());
    file.extend((key.len() as u16).to_le_bytes());
    file.extend(key.as_bytes());
    let path = std::env::temp_dir().join(format!("kstack-{}-{name}.kdict", std::process::id()));
    std::fs::write(&path, file).unwrap();
    path
}

#[test]
fn holding_a_word_defines_it_and_a_tap_on_the_page_closes_the_card() {
    use kstack_core::dictionary::{self, Dictionary};
    let mut app = demo::app(State::default(), DESIGN_WIDTH, DESIGN_HEIGHT, None);
    app.open(2);
    app.render();
    let (point, pressed) = (200..700)
        .step_by(10)
        .flat_map(|y| (100..500).step_by(20).map(move |x| (x, y)))
        .find_map(|point| {
            reader::word_at(
                app.reader.as_ref().unwrap(),
                point.0,
                point.1,
                &mut app.gfx.fonts,
            )
            .filter(|pressed| pressed.text.len() > 5)
            .map(|pressed| (point, pressed))
        })
        .expect("The sample page has words.");
    let word = dictionary::clean(&pressed.text);
    let path = dictionary_file(
        "hold",
        &word.to_lowercase(),
        &format!(
            "H\t{word}\tnoun\t/tɛst/\nS\tA meaning made up for this test.{}",
            "\nS\tAnother meaning, long enough that five of them cannot share one card with the first, so the definition needs a second page.".repeat(5)
        ),
    );
    let before = app.frame.pixels.clone();

    // Without a dictionary file a long press is an ordinary tap, as it always was.
    assert!(!app.define_at(point));

    app.dictionary = Some(Dictionary::open(&path).unwrap());
    std::fs::remove_file(&path).unwrap();
    // Holding where there is no word does nothing: no card, and no page turn
    // for a finger that just missed. A quick tap there still turns the page.
    assert!(!app.define_at((2, 2)));
    let page = app.reader.as_ref().unwrap().page;
    let gap = (WIDTH - 3, 300);
    assert!(
        reader::word_at(
            app.reader.as_ref().unwrap(),
            gap.0,
            gap.1,
            &mut app.gfx.fonts
        )
        .is_none()
    );
    app.gesture(gap, gap, Duration::from_millis(600));
    assert_eq!(app.reader.as_ref().unwrap().page, page);
    assert!(matches!(
        app.reader.as_ref().unwrap().overlay,
        Overlay::None
    ));
    app.gesture(gap, gap, Duration::from_millis(80));
    assert_eq!(app.reader.as_ref().unwrap().page, page + 1);
    app.turn(false);
    assert_eq!(app.reader.as_ref().unwrap().page, page);
    app.render();
    assert_eq!(
        app.gesture(point, point, Duration::from_millis(600)),
        Effect::None
    );
    let Overlay::Define(lookup) = &app.reader.as_ref().unwrap().overlay else {
        panic!("Holding a word opens its definition.");
    };
    assert_eq!(lookup.word, word);
    assert!(format!("{:?}", lookup.blocks).contains("made up for this test"));
    let mark = lookup.marks[0];
    assert!(mark.contains(point.0, point.1));
    app.render();
    assert_ne!(app.frame.pixels, before);

    // Sideways swipes turn the card's pages and stop at either end.
    let page = |app: &kstack_core::app::App| match &app.reader.as_ref().unwrap().overlay {
        Overlay::Define(lookup) => lookup.page,
        _ => panic!("The card stays open."),
    };
    let card = if mark.y < 400 { 700 } else { 100 };
    let quick = Duration::from_millis(120);
    app.gesture((500, card), (200, card), quick);
    assert_eq!(page(&app), 1);
    app.render();
    let last = app.frame.pixels.clone();
    app.gesture((500, card), (200, card), quick);
    app.render();
    assert_eq!(app.frame.pixels, last);
    app.gesture((200, card), (500, card), quick);
    app.gesture((200, card), (500, card), quick);
    assert_eq!(page(&app), 0);
    app.render();

    // A second hold while the card is open does not stack another one.
    assert!(!app.define_at(point));
    // The card never covers the word, so tapping the word is tapping outside it.
    app.gesture(point, point, Duration::from_millis(80));
    assert!(matches!(
        app.reader.as_ref().unwrap().overlay,
        Overlay::None
    ));
    app.render();
    assert_eq!(app.frame.pixels, before);
}

#[test]
fn a_word_split_by_a_line_break_is_looked_up_whole() {
    let mut fonts = Fonts::default();
    let article = Article {
        blocks: vec![Block::Paragraph(vec![Span {
            text: "Bureaucratization ".repeat(40),
            ..Span::default()
        }])],
        ..Article::default()
    };
    let settings = Reading {
        size: 9,
        ..Reading::default()
    };
    let pages = paginate::paginate(&article, &mut fonts, &settings, 840);
    let mut gfx = kstack_core::ui::Graphics::default();
    let mut page = reader::Reader::new(article, settings, Position::default(), &mut gfx, 840);
    page.pages = pages;
    page.page = 0;
    let mut halves = 0;
    for y in (0..840).step_by(8) {
        for x in (0..WIDTH).step_by(8) {
            let Some(pressed) = reader::word_at(&page, x, y, &mut fonts) else {
                continue;
            };
            assert_eq!(pressed.text, "Bureaucratization", "at {x},{y}");
            if pressed.marks.len() == 2 {
                halves += 1;
                assert_ne!(pressed.part, pressed.text);
                assert!(pressed.marks[0].y < pressed.marks[1].y);
            }
        }
    }
    assert!(halves > 0, "The sample should hyphenate at this size.");
}

#[test]
fn a_dash_or_slash_splits_what_was_pressed_into_its_two_words() {
    let mut fonts = Fonts::default();
    let article = Article {
        blocks: vec![Block::Paragraph(vec![Span {
            text: "elephant\u{2014}giraffe and/or \u{2014}".into(),
            ..Span::default()
        }])],
        ..Article::default()
    };
    let settings = Reading::default();
    let pages = paginate::paginate(&article, &mut fonts, &settings, 840);
    let mut gfx = kstack_core::ui::Graphics::default();
    let mut page = reader::Reader::new(article, settings, Position::default(), &mut gfx, 840);
    page.pages = pages;
    page.page = 0;
    let mut seen = Vec::new();
    for x in (0..WIDTH).step_by(3) {
        for y in (0..200).step_by(8) {
            let Some(pressed) = reader::word_at(&page, x, y, &mut fonts) else {
                continue;
            };
            // A dash on its own is not a word.
            assert_ne!(pressed.text, "\u{2014}");
            let (side, marks) = pressed
                .side
                .unwrap_or((pressed.text.clone(), pressed.marks.clone()));
            // The side's mark lies inside the mark for the whole text.
            let (whole, part) = (pressed.marks[0], marks[0]);
            assert!(part.x >= whole.x && part.x + part.w <= whole.x + whole.w + 1);
            if seen.last() != Some(&(pressed.text.clone(), side.clone())) {
                seen.push((pressed.text, side));
            }
        }
    }
    let seen: Vec<(&str, &str)> = seen.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert_eq!(
        seen,
        [
            ("elephant\u{2014}giraffe", "elephant"),
            ("elephant\u{2014}giraffe", "giraffe"),
            ("and/or", "and"),
            ("and/or", "or"),
        ]
    );
}

#[test]
fn a_long_definition_never_covers_the_word_wherever_it_is_on_the_page() {
    use kstack_core::dictionary::Dictionary;
    let mut app = demo::app(State::default(), DESIGN_WIDTH, DESIGN_HEIGHT, None);
    app.open(2);
    let article = Article {
        blocks: vec![Block::Paragraph(vec![Span {
            text: "Bureaucratization ".repeat(300),
            ..Span::default()
        }])],
        ..Article::default()
    };
    let reader = app.reader.as_mut().unwrap();
    reader.pages = paginate::paginate(&article, &mut app.gfx.fonts, &reader.settings, 840);
    reader.page = 0;
    app.render();
    let path = dictionary_file(
        "room",
        "bureaucratization",
        &format!(
            "H\tbureaucratization\tnoun\t\n{}",
            "S\tA meaning long enough that a handful of them fill the tallest card there is, and then some.\n".repeat(5).trim_end()
        ),
    );
    app.dictionary = Some(Dictionary::open(&path).unwrap());
    std::fs::remove_file(&path).unwrap();
    let mut rows = 0;
    for y in (30..800).step_by(14) {
        // Tapping outside the card closes it, so a tap on any corner of the
        // word's highlight must close it too.
        for corner in 0..2 {
            if !app.define_at((300, y)) {
                continue;
            }
            rows += 1;
            app.render();
            let Overlay::Define(lookup) = &app.reader.as_ref().unwrap().overlay else {
                panic!("The card is open.");
            };
            let mark = if corner == 0 {
                lookup.marks[0]
            } else {
                *lookup.marks.last().unwrap()
            };
            let point = if corner == 0 {
                (mark.x + 2, mark.y + 1)
            } else {
                (mark.x + mark.w - 3, mark.y + mark.h - 2)
            };
            app.gesture(point, point, Duration::from_millis(80));
            assert!(
                matches!(app.reader.as_ref().unwrap().overlay, Overlay::None),
                "The card covers the word at y {y}."
            );
            app.render();
        }
    }
    assert!(rows > 30, "The page should be full of words.");
}
