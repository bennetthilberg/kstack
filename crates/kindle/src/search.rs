use crate::api::Client;
use kstack_core::{
    feed::Feed,
    search::{Batch, Publication, Query, Row},
};
use serde_json::Value;
use std::collections::HashMap;
use url::form_urlencoded::Serializer;

pub fn fetch(client: &mut Client, query: &Query, hide_media: bool) -> Result<Batch, String> {
    match query {
        Query::Posts { text, page } => {
            let params = Serializer::new(String::new())
                .append_pair("query", text)
                .append_pair("page", &page.to_string())
                .append_pair("includePlatformResults", "true")
                .append_pair("filter", "all")
                .finish();
            let data = client.request(&format!("post/search?{params}"), None)?;
            post_results(&data, text, *page, hide_media)
        }
        Query::Publications(text) => {
            let params = Serializer::new(String::new())
                .append_pair("query", text)
                .finish();
            let data = client.request(&format!("platform/search?{params}"), None)?;
            publication_results(&data)
        }
        Query::Archive {
            publication,
            cursor,
        } => {
            if !valid_subdomain(&publication.subdomain) {
                return Err("Invalid publication address.".into());
            }
            let mut params = Serializer::new(String::new());
            params.append_pair("sort", "new").append_pair("limit", "12");
            if let Some(cursor) = cursor {
                params.append_pair("cursor", cursor);
            }
            let endpoint = format!(
                "https://{}.substack.com/api/v1/archive?{}",
                publication.subdomain,
                params.finish()
            );
            let data = client.public_json(&endpoint)?;
            archive_results(&data, publication, hide_media)
        }
        Query::Library(_) => Ok(Batch::default()),
    }
}

fn post_results(data: &Value, text: &str, page: usize, hide_media: bool) -> Result<Batch, String> {
    let feed = Feed::search(data, hide_media)?;
    let next = (data["more"].as_bool() == Some(true)).then(|| Query::Posts {
        text: text.to_owned(),
        page: page + 1,
    });
    Ok(Batch {
        rows: feed.items.into_iter().map(Row::Post).collect(),
        next,
    })
}

fn publication_results(data: &Value) -> Result<Batch, String> {
    let results = data["results"]
        .as_array()
        .ok_or("Substack did not return publications.")?;
    let mut indexes = HashMap::new();
    let mut rows = Vec::new();
    for result in results {
        let direct = result["type"].as_str() == Some("publication");
        let Some(publication) = publication(result) else {
            continue;
        };
        let id = publication.id;
        if let Some(&index) = indexes.get(&id) {
            if direct {
                rows[index] = Row::Publication(publication);
            }
        } else {
            indexes.insert(id, rows.len());
            rows.push(Row::Publication(publication));
        }
    }
    Ok(Batch { rows, next: None })
}

fn publication(result: &Value) -> Option<Publication> {
    fn text(value: &Value) -> Option<&str> {
        value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }
    let (id, name, author, subdomain, logo) = match result["type"].as_str()? {
        "publication" => {
            let pub_ = &result["publication"];
            (
                pub_["publication_id"].as_u64()?,
                text(&pub_["name"])?,
                text(&pub_["author_name"]),
                text(&pub_["subdomain"])?,
                text(&pub_["logo_url"]),
            )
        }
        "user" => {
            let user = &result["user"];
            let pub_ = &user["pub"];
            let id = pub_["id"].as_u64()?;
            // Substack sometimes returns a writer in place of their primary publication.
            // The archive must confirm the publication ID before we show its posts.
            if user["primary_publication_id"].as_u64() != Some(id)
                || pub_["is_personal_mode"].as_bool() != Some(false)
                || pub_["role"].as_str() != Some("author")
            {
                return None;
            }
            (
                id,
                text(&pub_["name"])?,
                text(&user["name"]),
                text(&user["handle"])?,
                None,
            )
        }
        _ => return None,
    };
    if id == 0 || !valid_subdomain(subdomain) {
        return None;
    }
    Some(Publication {
        id,
        name: name.to_owned(),
        author: author.unwrap_or_default().to_owned(),
        subdomain: subdomain.to_ascii_lowercase(),
        logo: logo.map(str::to_owned),
    })
}

fn valid_subdomain(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 63
        && !host.starts_with('-')
        && !host.ends_with('-')
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn archive_results(
    data: &Value,
    publication: &Publication,
    hide_media: bool,
) -> Result<Batch, String> {
    let posts = data["posts"]
        .as_array()
        .ok_or("Substack did not return an archive.")?;
    if posts.iter().any(|post| {
        post["publication_id"]
            .as_u64()
            .is_some_and(|id| id != publication.id)
    }) {
        return Err("Substack returned a different publication.".into());
    }
    let feed = Feed::search(data, hide_media)?;
    let rows = feed
        .items
        .into_iter()
        .map(|mut post| {
            post.publication.clone_from(&publication.name);
            if post.author.is_empty() {
                post.author.clone_from(&publication.author);
            }
            Row::Post(post)
        })
        .collect();
    let next = feed.cursor.map(|cursor| Query::Archive {
        publication: publication.clone(),
        cursor: Some(cursor),
    });
    Ok(Batch { rows, next })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn search_uses_ranked_posts_and_the_next_page_flag() {
        let response = json!({
            "results": [
                { "id": 42, "publication_id": 18, "title": "Useful canals", "type": "newsletter", "publishedBylines": [{"name": "A Writer"}] },
                { "id": 43, "title": "A short podcast", "type": "podcast", "wordcount": 14 },
                { "id": 44, "title": "Private preview", "audience": "only_paid", "is_preview": true },
                { "id": 45, "title": null }
            ],
            "publications": [{"id": 18, "name": "Field Theory"}],
            "more": true
        });
        let page = post_results(&response, "canals", 2, true).unwrap();
        assert_eq!(page.rows.len(), 2);
        let first = page.rows[0].post().unwrap();
        assert_eq!(
            (&*first.publication, &*first.author),
            ("Field Theory", "A Writer")
        );
        assert!(!first.unread);
        assert!(page.rows[1].post().unwrap().preview);
        assert_eq!(
            page.next,
            Some(Query::Posts {
                text: "canals".into(),
                page: 3
            })
        );
    }

    #[test]
    fn primary_publication_and_direct_hit_merge_and_archive_checks_identity() {
        let hits = json!({"results": [
            {"type": "user", "user": {"name": "A Writer", "handle": "writer", "primary_publication_id": 18,
                "pub": {"id": 18, "name": "Field Theory", "role": "author", "is_personal_mode": false}}},
            {"type": "user", "user": {"name": "A Reader", "handle": "reader"}},
            {"type": "publication", "publication": {"publication_id": 18, "name": "Field Theory", "subdomain": "fieldtheory"}},
            {"type": "publication", "publication": {"publication_id": 20, "name": "Bad URL", "subdomain": "other.com/path"}}
        ]});
        let results = publication_results(&hits).unwrap();
        assert_eq!(results.rows.len(), 1);
        let Row::Publication(publication) = &results.rows[0] else {
            panic!("Expected a publication")
        };
        assert_eq!(publication.subdomain, "fieldtheory");
        let archive = json!({"posts": [{"id": 123, "title": "Archive post", "publication_id": 18}], "nextCursor": "abc=="});
        let posts = archive_results(&archive, publication, true).unwrap();
        assert_eq!(posts.rows[0].post().unwrap().publication, "Field Theory");
        assert!(
            matches!(posts.next, Some(Query::Archive { cursor: Some(cursor), .. }) if cursor == "abc==")
        );
        let wrong = json!({"posts": [{"id": 123, "title": "Wrong post", "publication_id": 20}]});
        assert!(archive_results(&wrong, publication, true).is_err());
    }
}
