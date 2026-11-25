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

const IMPORTS: &str = "/mnt/us/kstack/data/imports";

fn folder(id: u64) -> PathBuf {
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
        rows.push(ListItem {
            id,
            title: article.title,
            publication: article.publication,
            author: article.author,
            subtitle: article.subtitle,
            time: "Imported".into(),
            words: article.words,
            downloaded: true,
            saved: true,
            ..ListItem::default()
        });
    }
    rows.sort_by(|a, b| a.title.cmp(&b.title).then(a.id.cmp(&b.id)));
    rows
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
