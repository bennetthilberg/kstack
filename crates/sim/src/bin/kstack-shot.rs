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
    match screen.as_str() {
        "title-page" | "reader" | "reader-light" | "reader-chrome" | "aa" | "aa-layout"
        | "footnote" | "link" | "end" | "blocks-1" | "blocks-2" => {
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
