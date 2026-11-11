use kstack_core::{
    gfx::Bitmap,
    model::{Connection, Library, ListItem, Menu, Tab},
};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
struct Sample {
    inbox: Vec<ListItem>,
    saved: Vec<ListItem>,
    history: Vec<ListItem>,
    offline: Vec<ListItem>,
    continue_reading: ListItem,
}

pub fn thumbnails() -> Bitmap {
    Bitmap::png(include_bytes!("../../../assets/mockup/thumbnails.png"))
        .expect("Fixture thumbnails")
}

pub fn library(
    screen: &str,
    fixtures: Option<&Path>,
) -> Result<Library, Box<dyn std::error::Error>> {
    let custom = fixtures
        .map(|root| root.join("library.json"))
        .filter(|file| file.is_file());
    let source = match custom {
        Some(file) => std::fs::read_to_string(file)?,
        None => include_str!("../../../assets/mockup/library.json").to_owned(),
    };
    let sample: Sample = serde_json::from_str(&source)?;
    let mut library = Library {
        lists: [sample.inbox, sample.saved, sample.history, Vec::new()],
        continue_reading: Some(sample.continue_reading),
        new_count: 3,
        clock: "9:41".into(),
        battery: 82,
        page_count_hint: [6, 3, 9, 0],
        last_refresh: Some("Updated 2 min ago".into()),
        pending_downloads: Some(23),
        storage_label: Some("84 MB · 61 posts".into()),
        account_label: Some("reader@example.com".into()),
        version_label: "kstack 0.1.0 · Kindle PW 12 · fw 5.20.2".into(),
        ..Library::default()
    };
    match screen {
        "inbox" => {}
        "saved" => {
            library.tab = Tab::Saved;
            library.new_count = 0;
        }
        "history" => {
            library.tab = Tab::History;
            library.new_count = 0;
        }
        "for-you" => {
            library.tab = Tab::ForYou;
            library.new_count = 0;
            library.lists[Tab::ForYou as usize] = library.lists[Tab::Inbox as usize].clone();
        }
        "offline" => {
            library.connection = Connection::Offline;
            library.lists[0] = sample.offline;
            library.new_count = 0;
            library.page_count_hint[0] = 0;
        }
        "row-menu" => library.menu = Some(Menu::Row(0)),
        "main-menu" => library.menu = Some(Menu::Main),
        "settings" => {
            library.settings_open = true;
            library.settings.automatic_download = 1;
            library.settings.full_refresh = 6;
        }
        _ => return Err(format!("Unknown screen: {screen}").into()),
    }
    Ok(library)
}
