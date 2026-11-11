use crate::model::{ListItem, Tab};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Feed {
    pub items: Vec<ListItem>,
    pub cursor: Option<String>,
}

impl Feed {
    pub fn parse(response: &Value, tab: Tab, hide_media: bool) -> Result<Self, &'static str> {
        Self::parse_for(response, Some(tab), hide_media)
    }

    pub fn search(response: &Value, hide_media: bool) -> Result<Self, &'static str> {
        Self::parse_for(response, None, hide_media)
    }

    fn parse_for(
        response: &Value,
        tab: Option<Tab>,
        hide_media: bool,
    ) -> Result<Self, &'static str> {
        let response = response.get("result").unwrap_or(response);
        let post_key = if tab.is_none() && response.get("results").is_some() {
            "results"
        } else {
            "posts"
        };
        let posts = collection(response.get(post_key));
        let posts_by_id: HashMap<_, _> = posts
            .iter()
            .filter_map(|post| id(post).map(|id| (id, *post)))
            .collect();
        let publications: HashMap<_, _> = collection(response.get("publications"))
            .into_iter()
            .filter_map(|publication| id(publication).map(|id| (id, publication)))
            .collect();
        let entries = collection(
            response
                .get("inboxItems")
                .or_else(|| response.get("inbox_items"))
                .or_else(|| response.get("items")),
        );
        if !response.as_object().is_some_and(|object| {
            ["inboxItems", "inbox_items", "items", post_key]
                .iter()
                .any(|key| {
                    object
                        .get(*key)
                        .is_some_and(|v| v.is_array() || v.is_object())
                })
        }) {
            return Err("The feed has no list of posts.");
        }
        let entries = if entries.is_empty() { posts } else { entries };
        let mut used = HashSet::new();
        let mut items = Vec::new();
        for entry in entries {
            let post = entry
                .get("post")
                .or_else(|| id(entry).and_then(|id| posts_by_id.get(&id).copied()))
                .unwrap_or(entry);
            if tab == Some(Tab::ForYou)
                && (entry["type"].as_str() != Some("post")
                    || post["type"].as_str() != Some("newsletter")
                    || text(&post["title"]).is_none()
                    || entry["isMuted"].as_bool() == Some(true))
            {
                continue;
            }
            let Some(id) = id(post).or_else(|| id(entry)) else {
                continue;
            };
            if !used.insert(id) {
                continue;
            }
            let inbox = field(post, &["inboxItem"])
                .or_else(|| field(&entry["context"], &["inboxItemInfo"]))
                .unwrap_or(&Value::Null);
            let value = |keys: &[&str]| {
                field(post, keys)
                    .or_else(|| field(entry, keys))
                    .or_else(|| field(inbox, keys))
            };
            let string = |keys: &[&str]| value(keys).and_then(Value::as_str).unwrap_or_default();
            let kind = string(&["postType", "type"]);
            if tab.is_none() && text(&post["title"]).is_none() {
                continue;
            }
            let words = value(&["wordcount", "word_count"])
                .or_else(|| {
                    entry
                        .get("duration_metadata")
                        .and_then(|value| value.get("word_count"))
                })
                .and_then(Value::as_u64)
                .unwrap_or_default()
                .min(u32::MAX as u64) as u32;
            if kind == "thread"
                || (hide_media && matches!(kind, "podcast" | "video") && words < 300)
            {
                continue;
            }
            let publication = value(&["publication_id", "publicationId"])
                .and_then(number)
                .and_then(|id| publications.get(&id).copied())
                .or_else(|| field(entry, &["publication"]))
                .or_else(|| field(post, &["publication"]));
            let author = [post, entry, inbox]
                .into_iter()
                .flat_map(|row| {
                    ["publishedBylines", "published_bylines", "authors", "author"]
                        .map(|key| byline(&row[key]))
                })
                .find(|name| !name.is_empty())
                .or_else(|| {
                    publication
                        .and_then(|pub_| text(&pub_["author_name"]))
                        .map(str::to_owned)
                })
                .unwrap_or_default();
            let publication = publication
                .and_then(|p| text(&p["name"]))
                .or_else(|| value(&["publisher_name", "publication_name"]).and_then(text))
                .unwrap_or("Substack");
            let timestamp = match tab {
                Some(Tab::Saved) => value(&["saved_at", "savedAt"]).or_else(|| {
                    entry
                        .get("context")
                        .and_then(|value| value.get("timestamp"))
                }),
                Some(Tab::History) => value(&["seen_at", "updated_at", "content_date"]),
                Some(Tab::Inbox) => field(entry, &["content_date", "inbox_date"])
                    .or_else(|| field(post, &["post_date", "postDate"])),
                Some(Tab::ForYou) | None => field(post, &["post_date", "postDate"]),
            }
            .and_then(Value::as_str)
            .unwrap_or_default();
            let (mut label, day) = date_label(timestamp, tab.unwrap_or(Tab::ForYou));
            if tab == Some(Tab::ForYou)
                && let Some(reason) = ["reason", "fallbackReason"]
                    .iter()
                    .find_map(|key| text(&entry["context"][*key]))
                    .filter(|reason| {
                        !reason.starts_with("//")
                            && !reason.contains(['<', '\n'])
                            && reason.chars().count() <= 160
                    })
            {
                label = reason.to_owned();
            }
            let server_fraction = value(&["read_progress", "readProgress"])
                .and_then(Value::as_f64)
                .map(|fraction| fraction.clamp(0.0, 1.0) as f32);
            let fraction = server_fraction.unwrap_or_default();
            let preview = string(&["audience"]) == "only_paid"
                && ["is_preview", "free_unlock_required", "hidden"]
                    .iter()
                    .any(|key| value(&[key]).and_then(Value::as_bool) == Some(true));
            items.push(ListItem {
                id,
                title: string(&["title"]).into(),
                subtitle: string(&["subtitle", "description"]).into(),
                publication: publication.into(),
                author,
                time: label,
                day,
                opened_at: if tab == Some(Tab::History) {
                    OffsetDateTime::parse(timestamp, &Rfc3339)
                        .map(|date| date.unix_timestamp().max(0) as u64)
                        .unwrap_or_default()
                } else {
                    0
                },
                words,
                fraction,
                server_fraction: if matches!(tab, None | Some(Tab::ForYou)) {
                    server_fraction
                } else {
                    Some(fraction)
                },
                unread: tab == Some(Tab::Inbox)
                    && field(entry, &["seen_at"]).is_none()
                    && fraction == 0.0,
                finished: fraction >= 0.97,
                saved: tab == Some(Tab::Saved)
                    || value(&["saved_at", "savedAt"]).is_some()
                    || value(&["is_saved", "isSaved"]).and_then(Value::as_bool) == Some(true),
                cover_url: value(&["cover_image", "cover_photo_url"])
                    .and_then(Value::as_str)
                    .filter(|src| !src.is_empty())
                    .map(str::to_owned),
                preview,
                comments: value(&["comment_count"])
                    .and_then(Value::as_u64)
                    .unwrap_or_default()
                    .min(u32::MAX as u64) as u32,
                ..ListItem::default()
            });
        }
        let cursor = (response["more"].as_bool() != Some(false))
            .then(|| field(response, &["nextCursor", "cursor", "next_cursor"]).and_then(text))
            .flatten()
            .map(str::to_owned);
        Ok(Self { items, cursor })
    }

    pub fn append(&mut self, newer: Self) {
        let mut seen: HashSet<_> = self.items.iter().map(|item| item.id).collect();
        self.items
            .extend(newer.items.into_iter().filter(|item| seen.insert(item.id)));
        self.cursor = newer
            .cursor
            .filter(|cursor| Some(cursor) != self.cursor.as_ref());
    }

    pub fn merge_first(&mut self, first: Self) {
        let first_ids: HashSet<_> = first.items.iter().map(|item| item.id).collect();
        let mut old = std::mem::replace(&mut self.items, first.items);
        let overlaps = old.iter().any(|item| first_ids.contains(&item.id));
        old.retain(|item| !first_ids.contains(&item.id));
        if first.cursor.is_some() {
            if !overlaps || old.is_empty() || self.cursor.is_none() {
                self.cursor = first.cursor;
            }
            self.items.extend(old);
        } else {
            self.cursor = None;
        }
    }

    pub fn remember_open(&mut self, mut item: ListItem) {
        if let Some(index) = self.items.iter().position(|other| other.id == item.id) {
            let previous = &self.items[index];
            if previous.opened_at > item.opened_at {
                return;
            }
            if item.author.is_empty() {
                item.author.clone_from(&previous.author);
            }
            if item.publication.is_empty() || item.publication == "Substack" {
                item.publication.clone_from(&previous.publication);
            }
            self.items.remove(index);
        }
        self.items.push(item);
        self.items
            .sort_by_key(|item| std::cmp::Reverse(item.opened_at));
    }
}

fn field<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .filter_map(|key| value.get(key))
        .find(|field| !field.is_null())
}

fn id(value: &Value) -> Option<u64> {
    field(value, &["post_id", "postId", "id"]).and_then(number)
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn text(value: &Value) -> Option<&str> {
    value
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn byline(value: &Value) -> String {
    fn name(value: &Value) -> Option<&str> {
        text(value).or_else(|| field(value, &["name", "author_name"]).and_then(text))
    }
    match value {
        Value::Array(values) => values
            .iter()
            .filter_map(name)
            .collect::<Vec<_>>()
            .join(", "),
        _ => name(value).unwrap_or_default().to_owned(),
    }
}

fn collection(value: Option<&Value>) -> Vec<&Value> {
    match value {
        Some(Value::Array(rows)) => rows.iter().collect(),
        Some(Value::Object(rows)) => rows.values().collect(),
        _ => Vec::new(),
    }
}

fn date_label(timestamp: &str, tab: Tab) -> (String, Option<String>) {
    let Ok(date) = OffsetDateTime::parse(timestamp, &Rfc3339) else {
        return (
            timestamp.split('T').next().unwrap_or_default().to_owned(),
            None,
        );
    };
    let now = OffsetDateTime::now_utc().to_offset(date.offset());
    let days = (now.date() - date.date()).whole_days().max(0);
    let elapsed = now - date;
    let month = date.month().to_string();
    let short_date = if date.year() == now.year() {
        format!("{} {}", &month[..3], date.day())
    } else {
        format!("{} {}", &month[..3], date.year())
    };
    match tab {
        Tab::Inbox if elapsed.whole_minutes() < 60 => {
            (format!("{}m ago", elapsed.whole_minutes().max(0)), None)
        }
        Tab::Inbox if elapsed.whole_hours() < 24 => {
            (format!("{}h ago", elapsed.whole_hours()), None)
        }
        Tab::Inbox if days == 1 => ("Yesterday".into(), None),
        Tab::Inbox if days < 7 => (date.weekday().to_string(), None),
        Tab::Inbox | Tab::ForYou => (short_date, None),
        Tab::Saved if days == 0 => ("Saved today".into(), None),
        Tab::Saved if days < 7 => (format!("Saved {days}d ago"), None),
        Tab::Saved => (format!("Saved {short_date}"), None),
        Tab::History => {
            let group = match days {
                0 => "Today".into(),
                1 => "Yesterday".into(),
                _ => format!("{}, {short_date}", date.weekday()),
            };
            (
                format!("Opened {}:{:02}", date.hour(), date.minute()),
                Some(group),
            )
        }
    }
}
