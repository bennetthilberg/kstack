use kstack_core::{
    DESIGN_HEIGHT, DESIGN_WIDTH,
    content::Article,
    gfx::{Bitmap, Frame, Theme},
    paginate::{Item, Position, Reading},
    store::{self, State},
    ui::{
        Graphics, library,
        reader::{self, Reader},
    },
};
use serde_json::json;
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
};

const KINDLE_WIDTH: usize = 1272;
const KINDLE_HEIGHT: usize = 1696;

fn render_article_mode(
    folder: &Path,
    out_dir: &Path,
    state_path: Option<&Path>,
    theme_override: Option<Theme>,
    pages_arg: &str,
    quantize: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let article: Article = store::read(&folder.join("article.json"))?;
    let mut images = HashMap::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("png")
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
            && let Ok(bytes) = fs::read(&path)
            && let Ok(bitmap) = Bitmap::png(&bytes)
        {
            images.insert(format!("local:{}/{name}", article.id), bitmap);
        }
    }

    let mut reading = state_path
        .and_then(|p| store::read::<State>(p).ok())
        .map(|s| s.reading)
        .unwrap_or_else(|| Reading {
            dark: false,
            ..Default::default()
        });
    let theme = match theme_override {
        Some(t) => {
            reading.dark = t != Theme::Light;
            t
        }
        None => {
            if reading.dark {
                Theme::Dark
            } else {
                Theme::Light
            }
        }
    };

    let mut gfx = Graphics::default();
    let probe = Frame::new(KINDLE_WIDTH, KINDLE_HEIGHT);
    let logical_height = probe.logical_height();
    let mut reader = Reader::new(
        article.clone(),
        reading,
        Position::default(),
        &mut gfx,
        logical_height,
    );
    let total_pages = reader.pages.len().max(1);

    let mut page_tags: Vec<Vec<&'static str>> = Vec::with_capacity(total_pages);
    for (idx, page) in reader.pages.iter().enumerate() {
        let mut tags = Vec::new();
        if idx == 0 {
            tags.push("first");
        }
        if idx + 1 == total_pages && total_pages > 1 {
            tags.push("last");
        }
        let mut has_inline_math = false;
        let mut has_display_math = false;
        let mut has_image = false;
        let mut has_table = false;
        let mut has_code = false;
        let mut has_footnote = false;
        for item in &page.items {
            match item {
                Item::Line(line) => {
                    if line.boxed {
                        has_code = true;
                    }
                    for piece in &line.pieces {
                        if piece.equation.is_some() {
                            has_inline_math = true;
                        }
                        if piece.footnote.is_some() {
                            has_footnote = true;
                        }
                    }
                }
                Item::Image { image, .. } => {
                    if image.math {
                        has_display_math = true;
                    } else {
                        has_image = true;
                    }
                }
                Item::TableRow { .. } => has_table = true,
                _ => {}
            }
        }
        if has_inline_math {
            tags.push("math_inline");
        }
        if has_display_math {
            tags.push("math_display");
        }
        if has_image {
            tags.push("image");
        }
        if has_table {
            tags.push("table");
        }
        if has_code {
            tags.push("code");
        }
        if has_footnote {
            tags.push("footnote");
        }
        page_tags.push(tags);
    }

    let selected: BTreeSet<usize> = match pages_arg {
        "all" => (0..total_pages).collect(),
        "auto" => {
            let mut picks = BTreeSet::new();
            picks.insert(0);
            if total_pages > 1 {
                picks.insert(total_pages - 1);
            }
            // Prioritize pages with display math, inline math, tables, images, code, footnotes.
            let priority_categories = [
                ("math_display", 4usize),
                ("math_inline", 4usize),
                ("table", 2usize),
                ("image", 2usize),
                ("code", 2usize),
                ("footnote", 2usize),
            ];
            for (tag, limit) in priority_categories {
                let mut added = 0;
                for (idx, tags) in page_tags.iter().enumerate() {
                    if tags.contains(&tag) && !picks.contains(&idx) {
                        picks.insert(idx);
                        added += 1;
                        if added >= limit || picks.len() >= 12 {
                            break;
                        }
                    }
                }
            }
            // If the article is plain prose with multiple pages, include one middle page too.
            if picks.len() < 3 && total_pages >= 3 {
                picks.insert(total_pages / 2);
            }
            picks
        }
        list => {
            let mut picks = BTreeSet::new();
            for part in list.split(',') {
                let p: usize = part
                    .trim()
                    .parse()
                    .map_err(|_| format!("Invalid page number in --pages: {part}"))?;
                if p >= 1 && p <= total_pages {
                    picks.insert(p - 1);
                }
            }
            picks
        }
    };

    fs::create_dir_all(out_dir)?;
    let mut rendered = Vec::new();
    for idx in selected {
        reader.page = idx;
        let mut frame = Frame::new(KINDLE_WIDTH, KINDLE_HEIGHT);
        reader::render(&mut frame, &mut gfx, &reader, &images);
        frame.finish(theme, quantize);
        let path = out_dir.join(format!("page-{:02}.png", idx + 1));
        frame.save_png(&path)?;
        rendered.push(json!({
            "page": idx + 1,
            "path": path.to_string_lossy(),
            "reasons": page_tags[idx],
        }));
    }

    let summary = json!({
        "id": article.id.to_string(),
        "title": article.title,
        "total_pages": total_pages,
        "theme": if theme == Theme::Light { "light" } else { "dark" },
        "rendered": rendered,
        "pages_with_math": page_tags
            .iter()
            .enumerate()
            .filter(|(_, tags)| tags.contains(&"math_inline") || tags.contains(&"math_display"))
            .map(|(i, _)| i + 1)
            .collect::<Vec<_>>(),
        "pages_with_tables": page_tags
            .iter()
            .enumerate()
            .filter(|(_, tags)| tags.contains(&"table"))
            .map(|(i, _)| i + 1)
            .collect::<Vec<_>>(),
        "pages_with_images": page_tags
            .iter()
            .enumerate()
            .filter(|(_, tags)| tags.contains(&"image"))
            .map(|(i, _)| i + 1)
            .collect::<Vec<_>>(),
    });
    println!("{}", serde_json::to_string_pretty(&summary)?);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut screen = "inbox".to_owned();
    let mut theme = Theme::Dark;
    let mut theme_override = None;
    let mut fixtures = None;
    let mut output = None;
    let mut render_article: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut state_path: Option<PathBuf> = None;
    let mut pages_arg = "auto".to_owned();
    let mut quantize = true;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--screen" => screen = args.next().ok_or("Enter a screen after --screen.")?,
            "--theme" => {
                theme = match args.next().as_deref() {
                    Some("light") => Theme::Light,
                    Some("dark") => Theme::Dark,
                    _ => return Err("Use light or dark after --theme.".into()),
                };
                theme_override = Some(theme);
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
            "--render-article" => {
                render_article = Some(PathBuf::from(
                    args.next()
                        .ok_or("Enter an article folder after --render-article.")?,
                ))
            }
            "--out-dir" => {
                out_dir = Some(PathBuf::from(
                    args.next().ok_or("Enter a directory after --out-dir.")?,
                ))
            }
            "--state" => {
                state_path = Some(PathBuf::from(
                    args.next()
                        .ok_or("Enter a state.json path after --state.")?,
                ))
            }
            "--pages" => {
                pages_arg = args
                    .next()
                    .ok_or("Enter auto, all, or page numbers after --pages.")?
            }
            "--full-grey" => quantize = false,
            _ => return Err(format!("Unknown argument: {flag}").into()),
        }
    }
    if let Some(folder) = render_article {
        let dir = out_dir.ok_or("Set --out-dir when using --render-article.")?;
        return render_article_mode(
            &folder,
            &dir,
            state_path.as_deref(),
            theme_override,
            &pages_arg,
            quantize,
        );
    }
    let output = output.ok_or("Set --out to a PNG path.")?;
    let mut frame = Frame::new(DESIGN_WIDTH, DESIGN_HEIGHT);
    match screen.as_str() {
        "title-page" | "reader" | "reader-light" | "reader-chrome" | "aa" | "aa-layout"
        | "footnote" | "link" | "end" | "blocks-1" | "blocks-2" | "define" | "define-low"
        | "define-missing" => {
            use kstack_core::{
                demo,
                paginate::{self, Item},
                ui::reader::{self, Aa, Overlay, Reader},
            };
            let mut app = demo::app(Default::default(), DESIGN_WIDTH, DESIGN_HEIGHT, None);
            let mut article = demo::article(&screen);
            let settings = paginate::Reading {
                dark: theme != Theme::Light,
                ..Default::default()
            };
            let mut page = Reader::new(
                article.clone(),
                settings,
                Default::default(),
                &mut app.gfx,
                840,
            );
            if screen == "end" {
                page.pages[0].items.push(Item::End { y: 269 });
            }
            if article.title.is_empty() {
                article.title = "Why the Lock-Keepers Left".into();
                page.article = article;
            }
            page.overlay = match screen.as_str() {
                "reader-chrome" => Overlay::Bars { origin: 0 },
                "aa" => Overlay::Appearance(Aa::Text),
                "aa-layout" => Overlay::Appearance(Aa::Layout),
                "footnote" => Overlay::Footnote { id: 1, page: 0 },
                "define" | "define-low" | "define-missing" => {
                    use kstack_core::dictionary::{self, Dictionary};
                    let mut dictionary =
                        Dictionary::open(std::path::Path::new("out/dictionary.kdict"))?;
                    // Press the first word that has an entry, scanning down
                    // from the top or up from the bottom of the page.
                    let rows: Vec<i32> = if screen == "define-low" {
                        (300..800).rev().step_by(10).collect()
                    } else {
                        (220..800).step_by(10).collect()
                    };
                    let pressed = rows
                        .into_iter()
                        .flat_map(|y| (200..600).step_by(25).map(move |x| (x, y)))
                        .filter_map(|(x, y)| reader::word_at(&page, x, y, &mut app.gfx.fonts))
                        .find(|pressed| {
                            pressed.text.len() > 6
                                && dictionary.lookup(&pressed.text, false).is_some()
                        })
                        .ok_or("No word on this page is in the dictionary.")?;
                    let found = if screen == "define-missing" {
                        None
                    } else {
                        dictionary.lookup(&pressed.text, pressed.starts_sentence)
                    };
                    let word = dictionary::clean(&pressed.text);
                    Overlay::Define(reader::Lookup {
                        blocks: dictionary::blocks(found.as_ref(), &word),
                        word,
                        marks: pressed.marks,
                        page: 0,
                    })
                }
                "link" => Overlay::Link(
                    "https://canaltrust.example/archive/reports/1998-efficiency-review.pdf".into(),
                ),
                _ => Overlay::None,
            };
            reader::render(&mut frame, &mut app.gfx, &page, &app.images);
        }
        "signin-email" | "signin-code" | "signin-handoff" => {
            use kstack_core::ui::auth::{self, Auth, Screen};
            let auth = Auth {
                screen: match screen.as_str() {
                    "signin-email" => Screen::Email,
                    "signin-code" => Screen::Code,
                    _ => Screen::Handoff,
                },
                email: "reader@example.com".into(),
                code: "472".into(),
                address: Some("http://192.168.1.42:8377".into()),
                pin: Some(4729),
                ..Auth::default()
            };
            auth::render(&mut frame, &mut Graphics::default(), &auth);
        }
        "comments" | "thread" => {
            use kstack_core::{
                model::Library,
                ui::comments::{self, Comments},
            };
            let rows =
                serde_json::from_str(include_str!("../../../../assets/mockup/comments.json"))?;
            let mut view = Comments::new(rows);
            if screen == "thread" {
                view.root = Some(0);
            }
            let library = Library {
                clock: "9:41".into(),
                battery: 82,
                ..Library::default()
            };
            comments::render(&mut frame, &mut Graphics::default(), &view, &library);
        }
        "search" | "search-edit" | "search-publications" | "search-empty" => {
            use kstack_core::{
                model::Tab,
                search::{Batch, Publication, Query, Row, Scope, Search},
                ui::search,
            };
            let library = sim::library("inbox", fixtures.as_deref())?;
            let scope = if screen == "search-publications" {
                Scope::Publications
            } else {
                Scope::Posts
            };
            let mut view = Search::new(frame.logical_height());
            view.start(scope);
            if screen == "search-edit" {
                for query in ["night trains", "slow machines", "canal automation"] {
                    view.draft = query.into();
                    view.submit();
                    view.back();
                    view.start(scope);
                }
            } else {
                view.draft = if screen == "search-empty" {
                    "cannal authomation"
                } else {
                    "canal automation"
                }
                .into();
                let request = view.submit().unwrap();
                let batch = match scope {
                    Scope::Publications => Batch {
                        rows: [
                            ("Field Theory", "Nora Vale", "fieldtheory"),
                            ("Slow Machines", "Alex Song", "slowmachines"),
                            ("Paper Trail", "Lily Rhodes", "papertrail"),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, (name, author, subdomain))| {
                            Row::Publication(Publication {
                                id: i as u64 + 1,
                                name: name.into(),
                                author: author.into(),
                                subdomain: subdomain.into(),
                                logo: None,
                            })
                        })
                        .collect(),
                        next: None,
                    },
                    _ if screen == "search-empty" => Batch::default(),
                    _ => Batch {
                        rows: library.lists[Tab::Inbox as usize]
                            .iter()
                            .take(20)
                            .cloned()
                            .map(|mut item| {
                                item.unread = false;
                                Row::Post(item)
                            })
                            .collect(),
                        next: Some(Query::Posts {
                            text: view.draft.clone(),
                            page: 1,
                        }),
                    },
                };
                view.complete(&request, Ok(batch));
            }
            search::render(
                &mut frame,
                &mut Graphics::default(),
                &view,
                &library,
                Some(&sim::thumbnails()),
                &Default::default(),
            );
        }
        _ => {
            library::render(
                &mut frame,
                &mut Graphics::default(),
                &sim::library(&screen, fixtures.as_deref())?,
                Some(&sim::thumbnails()),
            );
        }
    }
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
