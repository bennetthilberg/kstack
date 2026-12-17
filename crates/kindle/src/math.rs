//! Renders TeX equations from the feed site's `/api/math` SVGs into crisp high-DPI
//! grayscale bitmaps and caches them on disk so articles read 100% offline.

use crate::api::Client;
use kstack_core::{
    content::{Article, Block, Span, parse_math_src},
    gfx::Bitmap,
    store,
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use resvg::{tiny_skia, usvg};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};

const CACHE_DIR: &str = "/mnt/us/kstack/data/math";
const CONFIG: &str = "/var/local/kstack/feed.json";
const DISPLAY_MAX_EM: u32 = 22;
const LOGICAL_EM: f32 = 48.0;
const RENDER_EM: f32 = 96.0;
const DISPLAY_BASE: f32 = 22.0 / 48.0;
const PAD_PX: u32 = 4;
const MAX_PX: u32 = 2400;

pub const MATH_CACHE_PREFIX: &str = "math-cache:";

#[derive(Deserialize)]
struct FeedConfig {
    url: String,
    token: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct MathMetrics {
    pub width_48: u32,
    pub height_48: u32,
    pub baseline_48: u32,
    pub display_width: u32,
    pub display_height: u32,
}

#[derive(Deserialize)]
struct ApiResponse {
    svg: String,
    width_em: f32,
    height_em: f32,
    ascent_em: f32,
}

fn cache_key(display: bool, max_em: u32, tex: &str) -> String {
    let mut hasher = DefaultHasher::new();
    "v1".hash(&mut hasher);
    display.hash(&mut hasher);
    max_em.hash(&mut hasher);
    tex.trim().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// Rasterize a self-contained MathJax SVG into an 8-bit grayscale Bitmap
/// (0 = black ink, 255 = white paper) at 96 px/em (2x logical 48 px/em).
pub fn rasterize_svg(
    svg: &str,
    width_em: f32,
    height_em: f32,
    ascent_em: f32,
) -> Option<(Bitmap, MathMetrics)> {
    if !width_em.is_finite()
        || !height_em.is_finite()
        || !ascent_em.is_finite()
        || width_em <= 0.0
        || height_em <= 0.0
    {
        return None;
    }
    let concrete = svg.replace("currentColor", "#000000");
    let options = usvg::Options::default();
    let resolvers = usvg::Resolvers::default();
    let tree = usvg::Tree::from_str(&concrete, &options, &resolvers).ok()?;
    let tree_size = tree.size();
    if tree_size.width() <= 0.0 || tree_size.height() <= 0.0 {
        return None;
    }

    let content_w = (width_em * RENDER_EM).ceil().max(1.0);
    let content_h = (height_em * RENDER_EM).ceil().max(1.0);
    let scale_down = ((MAX_PX - PAD_PX * 2) as f32 / content_w)
        .min((MAX_PX - PAD_PX * 2) as f32 / content_h)
        .min(1.0);
    let target_w = (content_w * scale_down).ceil().max(1.0);
    let target_h = (content_h * scale_down).ceil().max(1.0);
    let px_w = (target_w as u32 + PAD_PX * 2).min(MAX_PX);
    let px_h = (target_h as u32 + PAD_PX * 2).min(MAX_PX);

    let mut pixmap = tiny_skia::Pixmap::new(px_w, px_h)?;
    pixmap.fill(tiny_skia::Color::WHITE);

    let sx = target_w / tree_size.width();
    let sy = target_h / tree_size.height();
    let transform =
        tiny_skia::Transform::from_scale(sx, sy).post_translate(PAD_PX as f32, PAD_PX as f32);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let rgba = pixmap.data();
    let mut pixels = Vec::with_capacity((px_w * px_h) as usize);
    for chunk in rgba.chunks_exact(4) {
        let gray = ((u16::from(chunk[0]) + u16::from(chunk[1]) + u16::from(chunk[2])) / 3) as u8;
        pixels.push(gray);
    }

    let bitmap = Bitmap {
        width: px_w as usize,
        height: px_h as usize,
        pixels,
    };
    let ratio = RENDER_EM / LOGICAL_EM;
    let width_48 = (px_w as f32 / ratio).round().max(1.0) as u32;
    let height_48 = (px_h as f32 / ratio).round().max(1.0) as u32;
    let baseline_48 = (ascent_em * LOGICAL_EM * scale_down + PAD_PX as f32 / ratio)
        .round()
        .max(0.0) as u32;
    let display_width = (width_48 as f32 * DISPLAY_BASE).round().max(1.0) as u32;
    let display_height = (height_48 as f32 * DISPLAY_BASE).round().max(1.0) as u32;

    Some((
        bitmap,
        MathMetrics {
            width_48,
            height_48,
            baseline_48,
            display_width,
            display_height,
        },
    ))
}

fn cache_paths(cache_dir: &Path, key: &str) -> (PathBuf, PathBuf) {
    (
        cache_dir.join(format!("{key}.png")),
        cache_dir.join(format!("{key}.json")),
    )
}

fn read_cached(cache_dir: &Path, key: &str) -> Option<(Bitmap, MathMetrics)> {
    let (png_path, meta_path) = cache_paths(cache_dir, key);
    let metrics: MathMetrics = store::read(&meta_path).ok()?;
    let bitmap = Bitmap::png(&fs::read(&png_path).ok()?).ok()?;
    Some((bitmap, metrics))
}

fn write_cached(cache_dir: &Path, key: &str, bitmap: &Bitmap, metrics: MathMetrics) {
    if fs::create_dir_all(cache_dir).is_err() {
        return;
    }
    let (png_path, meta_path) = cache_paths(cache_dir, key);
    let tmp_png = png_path.with_extension("tmp.png");
    if bitmap.save_png(&tmp_png).is_ok() {
        let _ = fs::rename(&tmp_png, &png_path);
    } else {
        let _ = fs::remove_file(&tmp_png);
    }
    let _ = store::write(&meta_path, &metrics);
}

fn fetch_and_cache(
    client: &mut Client,
    base: &str,
    token: &str,
    cache_dir: &Path,
    display: bool,
    tex: &str,
) -> Option<(String, Bitmap, MathMetrics)> {
    let max_em = if display { DISPLAY_MAX_EM } else { 0 };
    let key = cache_key(display, max_em, tex);
    if let Some((bitmap, metrics)) = read_cached(cache_dir, &key) {
        return Some((key, bitmap, metrics));
    }
    let mut url = format!(
        "{}/api/math?tex={}&display={}",
        base.trim_end_matches('/'),
        utf8_percent_encode(tex.trim(), NON_ALPHANUMERIC),
        if display { "1" } else { "0" }
    );
    if max_em > 0 {
        url.push_str(&format!("&max_em={max_em}"));
    }
    let response = client.bearer_json(&url, token).ok()?;
    let payload: ApiResponse = serde_json::from_value(response).ok()?;
    let (bitmap, metrics) = rasterize_svg(
        &payload.svg,
        payload.width_em,
        payload.height_em,
        payload.ascent_em,
    )?;
    write_cached(cache_dir, &key, &bitmap, metrics);
    Some((key, bitmap, metrics))
}

fn collect_from_spans(spans: &[Span], out: &mut Vec<(bool, String)>) {
    for span in spans {
        if let Some(equation) = &span.equation
            && let Some(parsed) = parse_math_src(&equation.src)
        {
            out.push(parsed);
        }
    }
}

fn collect_from_blocks(blocks: &[Block], out: &mut Vec<(bool, String)>) {
    for block in blocks {
        match block {
            Block::Paragraph(spans)
            | Block::Heading(_, spans)
            | Block::ListItem { spans, .. }
            | Block::Quote(spans)
            | Block::PullQuote(spans) => collect_from_spans(spans, out),
            Block::Table(rows) => {
                for row in rows {
                    for cell in row {
                        collect_from_spans(cell, out);
                    }
                }
            }
            Block::Image(image) if image.math => {
                if let Some(parsed) = parse_math_src(&image.src) {
                    out.push(parsed);
                }
            }
            _ => {}
        }
    }
}

fn collect_article_math(article: &Article) -> Vec<(bool, String)> {
    let mut raw = Vec::new();
    collect_from_blocks(&article.blocks, &mut raw);
    for blocks in article.footnotes.values() {
        collect_from_blocks(blocks, &mut raw);
    }
    let mut unique = Vec::new();
    let mut seen = HashMap::new();
    for item in raw {
        if seen.insert(item.clone(), ()).is_none() {
            unique.push(item);
        }
    }
    unique
}

fn apply_to_spans(spans: &mut [Span], resolved: &HashMap<(bool, String), (String, MathMetrics)>) {
    for span in spans {
        if let Some(equation) = span.equation.as_mut()
            && let Some(key) = parse_math_src(&equation.src)
            && let Some((src, metrics)) = resolved.get(&key)
        {
            equation.src = src.clone();
            equation.width = metrics.width_48;
            equation.height = metrics.height_48;
            equation.baseline = metrics.baseline_48;
        }
    }
}

fn apply_to_blocks(
    blocks: &mut [Block],
    resolved: &HashMap<(bool, String), (String, MathMetrics)>,
) {
    for block in blocks {
        match block {
            Block::Paragraph(spans)
            | Block::Heading(_, spans)
            | Block::ListItem { spans, .. }
            | Block::Quote(spans)
            | Block::PullQuote(spans) => apply_to_spans(spans, resolved),
            Block::Table(rows) => {
                for row in rows {
                    for cell in row {
                        apply_to_spans(cell, resolved);
                    }
                }
            }
            Block::Image(image) if image.math => {
                if let Some(key) = parse_math_src(&image.src)
                    && let Some((src, metrics)) = resolved.get(&key)
                {
                    image.src = src.clone();
                    image.width = metrics.display_width;
                    image.height = metrics.display_height;
                    image.caption.clear();
                }
            }
            _ => {}
        }
    }
}

fn apply_resolved(
    article: &mut Article,
    resolved: &HashMap<(bool, String), (String, MathMetrics)>,
) {
    apply_to_blocks(&mut article.blocks, resolved);
    for blocks in article.footnotes.values_mut() {
        apply_to_blocks(blocks, resolved);
    }
}

/// Resolve every `math:` equation in a synced local article, saving PNG assets
/// directly into `folder` (`local:<id>/math-NNN.png`) for instant offline display.
pub fn resolve_local_article(
    client: &mut Client,
    base: &str,
    token: &str,
    article: &mut Article,
    folder: &Path,
) {
    let formulas = collect_article_math(article);
    if formulas.is_empty() {
        return;
    }
    let _ = fs::create_dir_all(folder);
    // Clean up any stale math PNGs from a previous version of this article.
    if let Ok(entries) = fs::read_dir(folder) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("math-") && name.ends_with(".png") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    let cache_dir = Path::new(CACHE_DIR);
    let mut resolved = HashMap::new();
    for (index, (display, tex)) in formulas.into_iter().enumerate() {
        let Some((_, bitmap, metrics)) =
            fetch_and_cache(client, base, token, cache_dir, display, &tex)
        else {
            continue;
        };
        let filename = format!("math-{index:03}.png");
        let dest = folder.join(&filename);
        let tmp = dest.with_extension("tmp.png");
        if bitmap.save_png(&tmp).is_ok() && fs::rename(&tmp, &dest).is_ok() {
            let src = format!("local:{}/{filename}", article.id);
            resolved.insert((display, tex), (src, metrics));
        } else {
            let _ = fs::remove_file(&tmp);
        }
    }
    apply_resolved(article, &resolved);
}

/// Resolve any `math:` equations in a Substack post using the global disk cache
/// (and the feed site's `/api/math` if online and configured). Returns `(src, Bitmap)`
/// pairs ready to insert into `app.images`.
pub fn resolve_substack_article(
    client: &mut Client,
    article: &mut Article,
    online: bool,
) -> (bool, Vec<(String, Bitmap)>) {
    let formulas = collect_article_math(article);
    if formulas.is_empty() {
        return (false, load_cached_bitmaps(article));
    }
    let config = if online {
        store::read::<FeedConfig>(Path::new(CONFIG)).ok()
    } else {
        None
    };
    let cache_dir = Path::new(CACHE_DIR);
    let mut resolved = HashMap::new();
    let mut bitmaps = BTreeMap::new();
    for (display, tex) in formulas {
        let max_em = if display { DISPLAY_MAX_EM } else { 0 };
        let key = cache_key(display, max_em, &tex);
        let entry = if let Some((bitmap, metrics)) = read_cached(cache_dir, &key) {
            Some((key, bitmap, metrics))
        } else if let Some(cfg) = &config {
            fetch_and_cache(client, &cfg.url, &cfg.token, cache_dir, display, &tex)
        } else {
            None
        };
        if let Some((key, bitmap, metrics)) = entry {
            let src = format!("{MATH_CACHE_PREFIX}{key}.png");
            bitmaps.entry(src.clone()).or_insert(bitmap);
            resolved.insert((display, tex), (src, metrics));
        }
    }
    let changed = !resolved.is_empty();
    if changed {
        apply_resolved(article, &resolved);
    }
    let mut all: Vec<(String, Bitmap)> = bitmaps.into_iter().collect();
    for (src, bmp) in load_cached_bitmaps(article) {
        if !all.iter().any(|(existing, _)| existing == &src) {
            all.push((src, bmp));
        }
    }
    (changed, all)
}

fn collect_cached_srcs_from_spans(spans: &[Span], out: &mut Vec<String>) {
    for span in spans {
        if let Some(eq) = &span.equation
            && eq.src.starts_with(MATH_CACHE_PREFIX)
        {
            out.push(eq.src.clone());
        }
    }
}

fn collect_cached_srcs_from_blocks(blocks: &[Block], out: &mut Vec<String>) {
    for block in blocks {
        match block {
            Block::Paragraph(spans)
            | Block::Heading(_, spans)
            | Block::ListItem { spans, .. }
            | Block::Quote(spans)
            | Block::PullQuote(spans) => collect_cached_srcs_from_spans(spans, out),
            Block::Table(rows) => {
                for row in rows {
                    for cell in row {
                        collect_cached_srcs_from_spans(cell, out);
                    }
                }
            }
            Block::Image(image) if image.src.starts_with(MATH_CACHE_PREFIX) => {
                out.push(image.src.clone());
            }
            _ => {}
        }
    }
}

/// Load already-cached `math-cache:<key>.png` bitmaps for a stored Substack post.
pub fn load_cached_bitmaps(article: &Article) -> Vec<(String, Bitmap)> {
    let mut srcs = Vec::new();
    collect_cached_srcs_from_blocks(&article.blocks, &mut srcs);
    for blocks in article.footnotes.values() {
        collect_cached_srcs_from_blocks(blocks, &mut srcs);
    }
    srcs.sort();
    srcs.dedup();
    let cache_dir = Path::new(CACHE_DIR);
    let mut bitmaps = Vec::new();
    for src in srcs {
        let Some(filename) = src.strip_prefix(MATH_CACHE_PREFIX) else {
            continue;
        };
        if let Ok(bytes) = fs::read(cache_dir.join(filename))
            && let Ok(bitmap) = Bitmap::png(&bytes)
        {
            bitmaps.push((src, bitmap));
        }
    }
    bitmaps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rasterizes_mathjax_svg_with_local_font_cache_and_current_color() {
        // Real MathJax SVG output structure with <defs>, <use xlink:href>, and currentColor.
        let svg = r##"<svg style="vertical-align: 0.081ex;" xmlns="http://www.w3.org/2000/svg" width="1.76ex" height="0.968ex" role="img" focusable="false" viewBox="0 -464 778 428" xmlns:xlink="http://www.w3.org/1999/xlink"><defs><path id="MJX-1-TEX-N-2261" d="M56 444Q56 457 70 464H707Q722 456 722 444Q722 430 706 424H72Q56 429 56 444ZM56 237T56 250T70 270H707Q722 262 722 250T707 230H70Q56 237 56 250ZM56 56Q56 71 72 76H706Q722 70 722 56Q722 44 707 36H70Q56 43 56 56Z"></path></defs><g stroke="currentColor" fill="currentColor" stroke-width="0" transform="scale(1,-1)"><g data-mml-node="math"><g data-mml-node="mo"><use data-c="2261" xlink:href="#MJX-1-TEX-N-2261"></use></g></g></g></svg>"##;
        let (bitmap, metrics) = rasterize_svg(svg, 0.778, 0.428, 0.464).expect("svg rasterizes");
        assert!(bitmap.width > 50 && bitmap.height > 30);
        // Must contain actual black/dark ink pixels (not all white).
        let dark = bitmap.pixels.iter().filter(|&&p| p < 128).count();
        assert!(dark > 100, "expected ink pixels, got {dark}");
        assert!(metrics.width_48 > 30 && metrics.height_48 > 15);
        assert!(metrics.baseline_48 >= 20);
    }
}
