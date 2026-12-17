//! Pulls articles added at the owner's kstack site into the imports folder.
//!
//! The site keeps a revision counter that goes up on every add, change, or
//! removal. The Kindle remembers the last revision it applied and asks only
//! for what came after, so a sync with nothing new is one small request.

use crate::{api::Client, local, math};
use kstack_core::{
    content::{self, Article, Block, is_local_id},
    store,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

const CONFIG: &str = "/var/local/kstack/feed.json";
const STATE: &str = "/mnt/us/kstack/data/feed-sync.json";
const PAGE: usize = 3;
const MAX_PAGES: usize = 200;
const MAX_PHOTOS: usize = 60;

#[derive(Deserialize)]
struct Config {
    url: String,
    token: String,
}

#[derive(Default, Deserialize, Serialize)]
struct State {
    /// The site this revision belongs to. A different site starts over.
    url: String,
    rev: u64,
}

#[derive(Deserialize)]
struct Page {
    rev: u64,
    #[serde(default)]
    more: bool,
    #[serde(default)]
    items: Vec<Item>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Item {
    id: String,
    deleted: bool,
    title: String,
    subtitle: String,
    author: String,
    publication: String,
    url: String,
    date: String,
    words: u32,
    html: String,
}

impl Item {
    /// The id as kstack uses it, if it is in the range reserved for imports.
    fn id(&self) -> Option<u64> {
        self.id.parse().ok().filter(|id| is_local_id(*id))
    }

    fn article(self) -> Option<Article> {
        let id = self.id()?;
        let (blocks, footnotes) = content::parse(&self.html);
        if blocks.is_empty() {
            return None;
        }
        Some(Article {
            id,
            title: self.title,
            subtitle: self.subtitle,
            publication: self.publication,
            author: self.author,
            date: self.date,
            url: self.url,
            words: self.words,
            cover: None,
            blocks,
            footnotes,
        })
    }
}

/// What one sync changed on disk.
#[derive(Default)]
pub struct Changes {
    /// Articles that were added, replaced, or removed.
    pub articles: Vec<u64>,
    /// Pictures the new articles show, for the caller to fetch when it has time.
    pub photos: Vec<String>,
}

/// Applies everything new on the site. `changes` is filled in as the work
/// goes, so a sync that fails partway still reports what it finished.
pub fn run(client: &mut Client, changes: &mut Changes) -> Result<(), String> {
    let Ok(config) = store::read::<Config>(Path::new(CONFIG)) else {
        return Ok(());
    };
    let base = config.url.trim_end_matches('/');
    let mut state = store::read::<State>(Path::new(STATE))
        .ok()
        .filter(|state| state.url == base)
        .unwrap_or_else(|| State {
            url: base.to_owned(),
            rev: 0,
        });
    for _ in 0..MAX_PAGES {
        let response = client.bearer_json(
            &format!("{base}/api/feed?after={}&limit={PAGE}", state.rev),
            &config.token,
        )?;
        let page: Page = serde_json::from_value(response)
            .map_err(|_| "The article feed sent something unexpected.")?;
        if page.rev < state.rev || (page.more && page.rev == state.rev) {
            return Err("The article feed did not move forward.".into());
        }
        for item in page.items {
            let Some(id) = item.id() else { continue };
            if item.deleted {
                let _ = fs::remove_dir_all(local::folder(id));
            } else if let Some(mut article) = item.article() {
                let folder = local::folder(id);
                math::resolve_local_article(client, base, &config.token, &mut article, &folder);
                store::write(&folder.join("article.json"), &article)
                    .map_err(|_| "An article could not be stored.")?;
                changes.photos.extend(photos(&article));
            } else {
                continue;
            }
            changes.articles.push(id);
        }
        // Save after each page so an interrupted sync resumes where it stopped.
        state.rev = page.rev;
        store::write(Path::new(STATE), &state).map_err(|_| "The sync position was not saved.")?;
        if !page.more {
            break;
        }
    }
    Ok(())
}

fn photos(article: &Article) -> Vec<String> {
    article
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Image(image) if image.src.starts_with("https://") => Some(image.src.clone()),
            _ => None,
        })
        .take(MAX_PHOTOS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(json: serde_json::Value) -> Item {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn a_feed_item_becomes_an_import_with_its_structure() {
        let article = item(serde_json::json!({
            "id": "11258681660135995547",
            "rev": 4,
            "deleted": false,
            "title": "A title",
            "author": "A. Writer",
            "publication": "example.com",
            "date": "2026-12-01",
            "words": 9,
            "added_at": 1797137183865u64,
            "html": "<h2>Part</h2><p>Body with a note.<a class=\"footnote-anchor\" href=\"#footnote-1\">1</a></p>\
                <figure><img src=\"https://example.com/a.png\" alt=\"\"><figcaption>Cap</figcaption></figure>\
                <div class=\"latex-rendered\" data-attrs=\"{&quot;persistentExpression&quot;:&quot;x^2&quot;}\"></div>\
                <div class=\"footnote\"><a id=\"footnote-1\" class=\"footnote-number\">1</a>\
                <div class=\"footnote-content\"><p>The note.</p></div></div>",
        }))
        .article()
        .unwrap();
        assert_eq!(article.id, 11258681660135995547);
        assert!(article.is_local());
        assert_eq!(article.author, "A. Writer");
        assert!(matches!(article.blocks[0], Block::Heading(2, _)));
        assert_eq!(article.footnotes.len(), 1);
        let photos = photos(&article);
        assert_eq!(photos.len(), 1);
        assert_eq!(photos[0], "https://example.com/a.png");
        assert!(matches!(
            article.blocks.last(),
            Some(Block::Image(image)) if image.math && image.src.starts_with("math:display:")
        ));
    }

    #[test]
    fn ids_outside_the_import_range_are_ignored() {
        // A feed must never be able to overwrite a Substack post, whose ids are small.
        for id in ["42", "-1", "abc", "", "9223372036854775807"] {
            let entry = item(serde_json::json!({ "id": id, "html": "<p>Text</p>" }));
            assert!(entry.id().is_none(), "{id}");
            assert!(entry.article().is_none(), "{id}");
        }
    }

    #[test]
    fn an_item_with_no_content_is_skipped() {
        assert!(
            item(serde_json::json!({ "id": "11258681660135995547", "html": "" }))
                .article()
                .is_none()
        );
    }
}
