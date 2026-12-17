use kstack_core::{
    content::{Article, is_local_id},
    gfx::Bitmap,
    model::ListItem,
    store,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use time::OffsetDateTime;

const IMPORTS: &str = "/mnt/us/kstack/data/imports";

pub fn folder(id: u64) -> PathBuf {
    Path::new(IMPORTS).join(id.to_string())
}

pub fn rows() -> Vec<ListItem> {
    let mut rows = Vec::new();
    for entry in fs::read_dir(IMPORTS).into_iter().flatten().flatten() {
        let Some(id) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
            .filter(|id| is_local_id(*id))
        else {
            continue;
        };
        let Ok(article) = article(id) else { continue };
        let added = fs::metadata(folder(id).join("article.json"))
            .and_then(|info| info.modified())
            .ok();
        rows.push((
            added,
            ListItem {
                id,
                title: article.title,
                publication: article.publication,
                author: article.author,
                subtitle: article.subtitle,
                time: date_label(&article.date, OffsetDateTime::now_utc().year()),
                words: article.words,
                downloaded: true,
                saved: true,
                ..ListItem::default()
            },
        ));
    }
    // Newest first, the way the rest of Saved is ordered.
    rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.title.cmp(&b.1.title)));
    rows.into_iter().map(|(_, row)| row).collect()
}

/// "Dec 1" for a date this year and "Dec 2025" for an older one, like feed rows.
fn date_label(date: &str, this_year: i32) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut parts = date.get(..10).unwrap_or_default().split('-');
    let mut number = || parts.next().and_then(|part| part.parse::<i32>().ok());
    match (number(), number(), number()) {
        (Some(year), Some(month @ 1..=12), Some(day @ 1..=31)) => {
            let month = MONTHS[month as usize - 1];
            if year == this_year {
                format!("{month} {day}")
            } else {
                format!("{month} {year}")
            }
        }
        _ => "Imported".into(),
    }
}

pub fn article(id: u64) -> io::Result<Article> {
    let article: Article = store::read(&folder(id).join("article.json"))?;
    if article.id != id || !article.is_local() {
        return Err(io::Error::other(
            "The imported article ID does not match its folder.",
        ));
    }
    Ok(article)
}

pub fn images(id: u64) -> io::Result<Vec<(String, Bitmap)>> {
    let mut images = Vec::new();
    for entry in fs::read_dir(folder(id))? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("png") {
            let name = entry.file_name();
            let bitmap = Bitmap::png(&fs::read(path)?).map_err(io::Error::other)?;
            images.push((format!("local:{id}/{}", name.to_string_lossy()), bitmap));
        }
    }
    Ok(images)
}

#[cfg(test)]
mod tests {
    use super::date_label;

    #[test]
    fn dates_read_like_the_other_rows() {
        assert_eq!(date_label("2026-12-01", 2026), "Dec 1");
        assert_eq!(date_label("2025-03-14", 2026), "Mar 2025");
        assert_eq!(date_label("2026-12-01T10:00:00Z", 2026), "Dec 1");
        assert_eq!(date_label("", 2026), "Imported");
        assert_eq!(date_label("2026-13-01", 2026), "Imported");
        assert_eq!(date_label("December 2026", 2026), "Imported");
    }
}
