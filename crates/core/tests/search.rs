use kstack_core::{
    app::{App, Effect},
    demo,
    model::{Library, ListItem, Tab},
    search::{Batch, Failure, Query, Row, Scope, Search, library_matches},
    store::State,
};
use std::time::Duration;

fn post(id: u64, title: &str) -> ListItem {
    ListItem {
        id,
        title: title.into(),
        ..ListItem::default()
    }
}

#[test]
fn a_late_response_cannot_replace_a_new_query_or_a_closed_search() {
    let mut view = Search::new(840);
    view.start(Scope::Posts);
    view.draft = "old".into();
    let old = view.submit().unwrap();
    view.edit();
    view.draft = "new".into();
    let current = view.submit().unwrap();
    assert!(!view.complete(&old, Err(Failure::Unavailable)));
    assert!(view.results().loading());
    view.back();
    assert!(!view.complete(&current, Ok(Batch::default())));
    assert!(!view.active);
}

#[test]
fn next_batch_deduplicates_and_keeps_the_page_requested_by_the_reader() {
    let mut view = Search::new(840);
    view.start(Scope::Posts);
    view.draft = "canals".into();
    let first = view.submit().unwrap();
    let next = Query::Posts {
        text: "canals".into(),
        page: 1,
    };
    view.complete(
        &first,
        Ok(Batch {
            rows: (1..=10).map(|id| Row::Post(post(id, "Canals"))).collect(),
            next: Some(next.clone()),
        }),
    );
    let prefetch = view.turn(true).unwrap();
    assert_eq!(prefetch.query, next);
    assert_eq!(view.results().page, 1);
    assert!(view.turn(true).is_none());
    assert!(view.results().waiting());
    view.complete(
        &prefetch,
        Ok(Batch {
            rows: (10..=15).map(|id| Row::Post(post(id, "Canals"))).collect(),
            next: Some(next),
        }),
    );
    assert_eq!(view.results().page, 2);
    assert_eq!(view.visible().first().unwrap().post().unwrap().id, 11);
    assert_eq!(view.results().rows.len(), 15);
    assert!(!view.results().more());
}

#[test]
fn search_opens_with_a_keyboard_and_returns_to_the_result_and_library_tab() {
    let mut app = App::new(Library::default(), State::default(), 632, 840);
    app.library.tab = Tab::Saved;
    app.state.tab = Tab::Saved as usize;
    app.articles.insert(2, demo::article("article"));
    let tap = |app: &mut App, point| {
        app.render();
        app.gesture(point, point, Duration::from_millis(70))
    };
    assert_eq!(tap(&mut app, (534, 56)), Effect::None);
    assert!(app.search.editing);
    assert_eq!(tap(&mut app, (308, 113)), Effect::None);
    app.render();
    assert!(app.feedback_at(34, 624).is_none());
    assert_eq!(tap(&mut app, (34, 624)), Effect::None);
    let Effect::Search(request) = tap(&mut app, (567, 807)) else {
        panic!("Expected a search request")
    };
    assert_eq!(request.query, Query::Library("q".into()));
    app.search.complete(
        &request,
        Ok(Batch {
            rows: vec![Row::Post(post(2, "Result"))],
            next: None,
        }),
    );
    tap(&mut app, (180, 188));
    assert_eq!(app.state.current, Some(2));
    assert_eq!(app.back(), Effect::None);
    assert!(app.search.active);
    assert_eq!(app.search.draft, "q");
    assert_eq!(app.search.visible()[0].post().unwrap().id, 2);
    app.search.edit();
    assert!(app.search.show_scope(Scope::Posts).is_none());
    assert!(app.search.recent().is_empty());
    app.back();
    assert_eq!(app.search.scope, Scope::Library);
    app.back();
    assert!(!app.search.active);
    assert_eq!(app.library.tab, Tab::Saved);
}

#[test]
fn library_search_ranks_titles_and_skips_duplicates_and_uncached_posts() {
    let mut library = Library::default();
    library.lists[0] = vec![
        post(1, "Building Ships"),
        post(2, "Canal Boats at Night"),
        post(3, "Canal Boats"),
    ];
    library.lists[0][0].publication = "Canal Boats".into();
    library.lists[1] = vec![post(2, "Canal Boats at Night"), post(4, "Canal Boats")];
    let results = library_matches(&library, &State::default(), "CANAL-boats", |id| id != 4);
    let ids: Vec<_> = results
        .rows
        .iter()
        .map(|row| row.post().unwrap().id)
        .collect();
    assert_eq!(ids, [3, 2, 1]);
}
