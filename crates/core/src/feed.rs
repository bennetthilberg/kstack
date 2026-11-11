use crate::model::{ListItem, Tab};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Feed {
    pub items: Vec<ListItem>,
    pub cursor: Option<String>,
}

impl Feed {
    pub fn parse(response: &Value, tab: Tab, hide_media: bool) -> Result<Self, &'static str> {
        let response = response.get("result").unwrap_or(response);
        let posts = collection(response.get("posts"));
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
            ["inboxItems", "inbox_items", "items", "posts"]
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
            let Some(id) = id(post).or_else(|| id(entry)) else {
                continue;
            };
            if !used.insert(id) {
                continue;
            }
            let value = |keys: &[&str]| field(post, keys).or_else(|| field(entry, keys));
            let string = |keys: &[&str]| value(keys).and_then(Value::as_str).unwrap_or_default();
            let kind = string(&["postType", "type"]);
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
                .and_then(Value::as_u64)
                .and_then(|id| publications.get(&id).copied())
                .or_else(|| post.get("publication"));
            let publication = publication
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .or_else(|| value(&["publisher_name", "publication_name"]).and_then(Value::as_str))
                .unwrap_or("Substack");
            let timestamp = match tab {
                Tab::Saved => field(entry, &["saved_at", "savedAt"]).or_else(|| {
                    entry
                        .get("context")
                        .and_then(|value| value.get("timestamp"))
                }),
                Tab::History => field(entry, &["seen_at", "updated_at", "content_date"]),
                Tab::Inbox => field(entry, &["content_date", "inbox_date"])
                    .or_else(|| field(post, &["post_date", "postDate"])),
            }
            .and_then(Value::as_str)
            .unwrap_or_default();
            let (label, day) = date_label(timestamp, tab);
            let fraction = entry
                .get("read_progress")
                .and_then(Value::as_f64)
                .unwrap_or_default()
                .clamp(0.0, 1.0) as f32;
            let preview = string(&["audience"]) == "only_paid"
                && (value(&["is_preview", "free_unlock_required", "hidden"])
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    || field(post, &["truncated_body_text"]).is_some());
            items.push(ListItem {
                id,
                title: string(&["title"]).into(),
                subtitle: string(&["subtitle", "description"]).into(),
                publication: publication.into(),
                time: label,
                day,
                words,
                fraction,
                server_fraction: Some(fraction),
                unread: tab == Tab::Inbox
                    && field(entry, &["seen_at"]).is_none()
                    && fraction == 0.0,
                finished: fraction >= 0.97,
                saved: tab == Tab::Saved
                    || field(entry, &["saved_at", "savedAt"]).is_some()
                    || entry.get("is_saved").and_then(Value::as_bool) == Some(true),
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
        let cursor = field(response, &["nextCursor", "cursor", "next_cursor"])
            .and_then(Value::as_str)
            .filter(|cursor| !cursor.is_empty())
            .map(str::to_owned);
        Ok(Self { items, cursor })
    }

    pub fn append(&mut self, newer: Self) {
        let mut seen: HashSet<_> = self.items.iter().map(|item| item.id).collect();
        self.items
            .extend(newer.items.into_iter().filter(|item| seen.insert(item.id)));
        self.cursor = newer.cursor;
    }

    pub fn merge_first(&mut self, first: Self) {
        let first_ids: HashSet<_> = first.items.iter().map(|item| item.id).collect();
        let mut old = std::mem::replace(&mut self.items, first.items);
        if first.cursor.is_some() {
            old.retain(|item| !first_ids.contains(&item.id));
            self.items.extend(old);
        }
        self.cursor = first.cursor;
    }
}

fn field<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .filter_map(|key| value.get(key))
        .find(|field| !field.is_null())
}

fn id(value: &Value) -> Option<u64> {
    field(value, &["post_id", "postId", "id"])
        .and_then(|id| id.as_u64().or_else(|| id.as_str()?.parse().ok()))
}

fn collection(value: Option<&Value>) -> Vec<&Value> {
    match value {
        Some(Value::Array(rows)) => rows.iter().collect(),
        Some(Value::Object(rows)) => rows.values().collect(),
        _ => Vec::new(),
    }
}

fn date_label(timestamp: &str, tab: Tab) -> (String, Option<String>) {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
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
        Tab::Inbox => (short_date, None),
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
