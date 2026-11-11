use crate::{
    app::{App, Effect},
    content::{self, Article, Block, Image, Span},
    gfx::Bitmap,
    model::{Library, ListItem},
    search::{self, Batch, Publication, Query, Row},
    store::State,
};
use serde::Deserialize;
use serde_json::Value;
use std::path::Path;

#[derive(Deserialize)]
struct Lists {
    inbox: Vec<ListItem>,
    saved: Vec<ListItem>,
    history: Vec<ListItem>,
    continue_reading: ListItem,
}

const SAMPLE: &str = include_str!("../../../assets/mockup/article.json");

pub fn article(screen: &str) -> Article {
    let data: Value = serde_json::from_str(SAMPLE).expect("Built-in article fixture");
    let get = |key| data.get(key).and_then(Value::as_str).unwrap_or_default();
    let section = match screen {
        "title-page" | "blocks-1" | "blocks-2" | "end" => screen,
        "article" => "article",
        _ => "reader",
    };
    let (mut blocks, footnotes) = content::parse(get(section));
    if screen == "blocks-2" {
        blocks.push(Block::Paywall);
    }
    let header = matches!(section, "article" | "title-page");
    Article {
        id: 2,
        title: if header {
            get("title").into()
        } else {
            String::new()
        },
        subtitle: get("subtitle").into(),
        publication: get("publication").into(),
        author: get("author").into(),
        date: get("date").into(),
        url: get("url").into(),
        words: 3220,
        cover: header.then(|| Image {
            src: "sample:cover".into(),
            width: 1056,
            height: 472,
            caption: vec![Span {
                text: get("cover_caption").into(),
                ..Span::default()
            }],
            math: false,
        }),
        blocks,
        footnotes,
    }
}

pub fn attach_images(app: &mut App) {
    for (id, data) in [
        (
            "sample:cover",
            include_bytes!("../../../assets/mockup/photo-1.png").as_slice(),
        ),
        (
            "sample:control",
            include_bytes!("../../../assets/mockup/photo-2.png").as_slice(),
        ),
    ] {
        app.images.insert(
            id.into(),
            Bitmap::png(data).expect("Built-in article photo"),
        );
    }
    app.thumbnails = Some(
        Bitmap::png(include_bytes!("../../../assets/mockup/thumbnails.png"))
            .expect("Built-in thumbnails"),
    );
}

pub fn attach_articles(app: &mut App, fixtures: Option<&Path>) {
    app.articles.insert(2, article("article"));
    let Some(files) = fixtures.and_then(|root| std::fs::read_dir(root).ok()) else {
        return;
    };
    let mut articles = Vec::new();
    for file in files.flatten() {
        let name = file.file_name();
        if !name.to_string_lossy().starts_with("post-") {
            continue;
        }
        let result = crate::store::read::<Value>(&file.path())
            .ok()
            .and_then(|response| Article::from_response(&response));
        if let Some(article) = result {
            articles.push(article);
        }
    }
    articles.sort_by_key(|post| post.id);
    for article in articles {
        app.library.lists[0].push(ListItem {
            id: article.id,
            title: article.title.clone(),
            publication: article.publication.clone(),
            subtitle: article.subtitle.clone(),
            words: article.words,
            time: article.date.get(..10).unwrap_or(&article.date).to_owned(),
            unread: true,
            ..ListItem::default()
        });
        app.articles.insert(article.id, article);
    }
}

pub fn app(state: State, width: usize, height: usize, fixtures: Option<&Path>) -> App {
    let mut app = prepare(state, width, height, fixtures);
    app.resume();
    app
}

pub fn search(app: &mut App, effect: &Effect) {
    let Effect::Search(request) = effect else {
        return;
    };
    let available = |id| app.articles.contains_key(&id);
    let batch = match &request.query {
        Query::Posts { text, .. } | Query::Library(text) => {
            search::library_matches(&app.library, &app.state, text, available)
        }
        Query::Publications(text) => {
            let text = text.to_lowercase();
            let mut seen = std::collections::HashSet::new();
            let rows = app
                .library
                .lists
                .iter()
                .flatten()
                .filter(|item| {
                    available(item.id)
                        && item.publication.to_lowercase().contains(&text)
                        && seen.insert(&item.publication)
                })
                .map(|post| {
                    Row::Publication(Publication {
                        id: post.id,
                        name: post.publication.clone(),
                        author: post.author.clone(),
                        subdomain: post.publication.to_ascii_lowercase().replace(' ', ""),
                        logo: None,
                    })
                })
                .collect();
            Batch { rows, next: None }
        }
        Query::Archive { publication, .. } => {
            let rows = app
                .library
                .lists
                .iter()
                .flatten()
                .filter(|post| available(post.id) && post.publication == publication.name)
                .map(|post| Row::Post(post.clone()))
                .collect();
            Batch { rows, next: None }
        }
    };
    app.search.complete(request, Ok(batch));
}

pub fn prepare(state: State, width: usize, height: usize, fixtures: Option<&Path>) -> App {
    let lists: Lists = serde_json::from_str(include_str!("../../../assets/mockup/library.json"))
        .expect("Built-in library fixtures");
    let mut library = Library {
        lists: [lists.inbox, lists.saved, lists.history, Vec::new()],
        continue_reading: Some(lists.continue_reading),
        clock: "9:41".into(),
        battery: 82,
        ..Library::default()
    };
    // Only the lock-keeper post has a bundled body.
    if fixtures.is_none() {
        for list in &mut library.lists {
            list.retain(|item| item.id == 2);
        }
        library.continue_reading = None;
    }
    let mut app = App::new(library, state, width, height);
    attach_images(&mut app);
    attach_articles(&mut app, fixtures);
    app
}
