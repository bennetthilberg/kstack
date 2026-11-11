use kstack_core::{
    app::App,
    feed::Feed,
    model::{Library, ListItem, Tab},
};
use serde_json::json;
use std::time::Duration;

#[test]
fn saved_posts_keep_the_author_and_the_publication_from_the_wrapper() {
    let page = Feed::parse(
        &json!({"items":[
            {
                "post": {
                    "id":1, "title":"First post",
                    "publishedBylines":[{"name":"Ana"},{"name":"Bryn"}],
                    "inboxItem":{"read_progress":0.25}
                },
                "publication":{"name":"First newsletter","author_name":"Editor"}
            },
            {
                "post": {"id":2, "title":"Second post"},
                "publication":{"name":"Second newsletter","author_name":"Cam"}
            }
        ], "nextCursor":"older"}),
        Tab::Saved,
        true,
    )
    .unwrap();
    assert_eq!(page.items[0].author, "Ana, Bryn");
    assert_eq!(page.items[0].publication, "First newsletter");
    assert_eq!(page.items[0].fraction, 0.25);
    assert_eq!(page.items[1].author, "Cam");
    assert_eq!(page.cursor.as_deref(), Some("older"));
}

#[test]
fn paging_deduplicates_and_refresh_keeps_the_next_unfetched_page() {
    let parse = |ids: &[u64], cursor: &str, more: bool| {
        Feed::parse(
            &json!({
                "posts":ids.iter().map(|id| json!({"id":id})).collect::<Vec<_>>(),
                "cursor":cursor, "more":more
            }),
            Tab::Inbox,
            true,
        )
        .unwrap()
    };
    let mut feed = parse(&[2, 3], "second", true);
    feed.append(parse(&[3, 4], "third", true));
    feed.merge_first(parse(&[1, 2], "second", true));
    assert_eq!(
        feed.items.iter().map(|p| p.id).collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
    assert_eq!(feed.cursor.as_deref(), Some("third"));
    feed.append(parse(&[4, 5], "last", false));
    assert_eq!(
        feed.items.iter().map(|p| p.id).collect::<Vec<_>>(),
        [1, 2, 3, 4, 5]
    );
    assert!(feed.cursor.is_none());
}

#[test]
fn history_uses_the_seen_time_and_keeps_the_latest_open() {
    let mut feed = Feed::parse(
        &json!({
            "inboxItems":[{"post_id":1,"seen_at":"2026-01-02T11:00:00Z",
                "published_bylines":[{"name":"Dee"}],"publisher_name":"A newsletter"}]
        }),
        Tab::History,
        true,
    )
    .unwrap();
    let mut row = feed.items[0].clone();
    assert!(row.opened_at > 0);
    assert_eq!(row.author, "Dee");
    row.opened_at += 100;
    row.author.clear();
    feed.remember_open(row.clone());
    assert_eq!(feed.items.len(), 1);
    assert_eq!(feed.items[0].opened_at, row.opened_at);
    assert_eq!(feed.items[0].author, "Dee");
}

#[test]
fn a_slow_swipe_pages_the_list_instead_of_opening_a_row_menu() {
    let mut library = Library::default();
    library.lists[Tab::Inbox as usize] = (1..=10)
        .map(|id| ListItem {
            id,
            ..ListItem::default()
        })
        .collect();
    let mut app = App::new(library, Default::default(), 1272, 1696);
    app.render();
    app.gesture((500, 180), (100, 180), Duration::from_secs(1));
    assert_eq!(app.library.page, 1);
    assert!(app.library.menu.is_none());
}
