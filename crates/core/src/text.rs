use crate::gfx::Frame;
use std::{borrow::Cow, collections::HashMap, sync::Arc};
use swash::{
    CacheKey, FontRef,
    scale::{Render, ScaleContext, Source, image::Image},
    shape::ShapeContext,
    zeno::Vector,
};

#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum Face {
    #[default]
    Ui,
    Serif,
    Italic,
    Mono,
    Literata,
    LiterataItalic,
    Custom,
    CustomItalic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub face: Face,
    pub size: u16,
    pub weight: u16,
    pub color: u8,
    pub thickening: u8,
}

impl Style {
    pub const fn ui(size: u16, weight: u16, color: u8) -> Self {
        Self {
            face: Face::Ui,
            size,
            weight,
            color,
            thickening: 0,
        }
    }
}

struct Font {
    data: Cow<'static, [u8]>,
    offset: u32,
    key: CacheKey,
}

impl Font {
    fn load(data: Cow<'static, [u8]>) -> Option<Self> {
        let offset = FontRef::from_index(&data, 0)?.offset;
        Some(Self {
            data,
            offset,
            key: CacheKey::new(),
        })
    }

    fn reference(&self) -> FontRef<'_> {
        FontRef {
            data: &self.data,
            offset: self.offset,
            key: self.key,
        }
    }
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct MetricsKey {
    face: Face,
    size: u16,
    weight: u16,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct GlyphKey {
    font: usize,
    size: u16,
    weight: u16,
    id: u16,
    quarter: u8,
    thickness: u8,
}

#[derive(Clone, Copy)]
struct Glyph {
    font: usize,
    id: u16,
    x: f32,
    y: f32,
}

struct Run {
    glyphs: Vec<Glyph>,
    width: f32,
}

pub struct Fonts {
    faces: Vec<Font>,
    device_faces: Vec<(Face, u16, usize)>,
    catalog: Vec<(String, std::path::PathBuf)>,
    selected_family: Option<String>,
    shaper: ShapeContext,
    scaler: ScaleContext,
    runs: HashMap<(MetricsKey, String), Arc<Run>>,
    glyphs: HashMap<GlyphKey, Option<Image>>,
}

impl Default for Fonts {
    fn default() -> Self {
        let files: [&[u8]; 4] = [
            include_bytes!("../../../assets/fonts/Inter.ttf"),
            include_bytes!("../../../assets/fonts/Literata.ttf"),
            include_bytes!("../../../assets/fonts/Literata-Italic.ttf"),
            include_bytes!("../../../assets/fonts/JetBrainsMono.ttf"),
        ];
        Self {
            faces: files
                .into_iter()
                .map(|data| Font::load(Cow::Borrowed(data)).expect("Bundled font"))
                .collect(),
            device_faces: Vec::new(),
            catalog: Vec::new(),
            selected_family: None,
            shaper: ShapeContext::new(),
            scaler: ScaleContext::new(),
            runs: HashMap::new(),
            glyphs: HashMap::new(),
        }
    }
}

impl Fonts {
    pub fn load_device_faces(
        &mut self,
        roots: &[&std::path::Path],
        cache: &std::path::Path,
    ) -> usize {
        use std::{path::PathBuf, time::UNIX_EPOCH};
        #[derive(serde::Serialize, serde::Deserialize)]
        struct Inventory {
            stamps: Vec<u64>,
            paths: Vec<PathBuf>,
            #[serde(default)]
            catalog: Vec<(String, PathBuf)>,
        }

        let stamps: Vec<_> = roots
            .iter()
            .map(|root| {
                std::fs::metadata(root)
                    .and_then(|entry| entry.modified())
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |time| time.as_secs())
            })
            .collect();
        let cached = crate::store::read::<Inventory>(cache)
            .ok()
            .filter(|inventory| inventory.stamps == stamps);
        let scan = cached.is_none()
            || cached
                .as_ref()
                .is_some_and(|inventory| inventory.catalog.is_empty());
        if let Some(inventory) = &cached {
            self.catalog = inventory.catalog.clone();
        }
        let paths = cached.filter(|_| !scan).map_or_else(
            || {
                roots
                    .iter()
                    .flat_map(|root| {
                        std::fs::read_dir(root)
                            .into_iter()
                            .flatten()
                            .flatten()
                            .map(|entry| entry.path())
                    })
                    .collect()
            },
            |inventory| inventory.paths,
        );
        let mut matches = Vec::new();
        for path in paths {
            if self.add_device_face(&path, None, scan) {
                matches.push(path);
            }
        }
        if scan {
            let _ = crate::store::write(
                cache,
                &Inventory {
                    stamps,
                    paths: matches.clone(),
                    catalog: self.catalog.clone(),
                },
            );
        }
        if !matches.is_empty() {
            self.runs.clear();
            self.glyphs.clear();
        }
        matches.len()
    }

    pub fn families(&self) -> Vec<String> {
        let mut names = vec![
            "Amazon Ember".to_owned(),
            "Bookerly".to_owned(),
            "Literata".to_owned(),
            "JetBrains Mono".to_owned(),
        ];
        names.extend(self.catalog.iter().map(|(name, _)| name.clone()));
        names.sort_unstable();
        names.dedup();
        names
    }

    pub fn select_family(&mut self, name: &str) {
        if self.selected_family.as_deref() == Some(name) {
            return;
        }
        self.device_faces
            .retain(|(face, _, _)| !matches!(face, Face::Custom | Face::CustomItalic));
        let files: Vec<_> = self
            .catalog
            .iter()
            .filter(|(family, _)| family == name)
            .map(|(_, path)| path.clone())
            .collect();
        for path in files {
            self.add_device_face(&path, Some(name), false);
        }
        self.selected_family = Some(name.to_owned());
        self.runs.clear();
        self.glyphs.clear();
    }

    fn add_device_face(
        &mut self,
        path: &std::path::Path,
        custom: Option<&str>,
        catalog: bool,
    ) -> bool {
        use swash::{StringId, Style as FontStyle};
        if !path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf"))
            || std::fs::metadata(path).is_ok_and(|info| info.len() > 4_000_000)
        {
            return false;
        }
        let Ok(data) = std::fs::read(path) else {
            return false;
        };
        let Some(font) = Font::load(Cow::Owned(data)) else {
            return false;
        };
        let reference = font.reference();
        let name = reference
            .localized_strings()
            .find_by_id(StringId::TypographicFamily, Some("en"))
            .or_else(|| {
                reference
                    .localized_strings()
                    .find_by_id(StringId::Family, Some("en"))
            })
            .map(|name| name.to_string())
            .unwrap_or_default();
        if catalog && !name.is_empty() {
            self.catalog.push((name.clone(), path.to_owned()));
        }
        let attrs = reference.attributes();
        let face = if custom == Some(name.as_str()) {
            if attrs.style() == FontStyle::Italic {
                Face::CustomItalic
            } else {
                Face::Custom
            }
        } else {
            match (name.as_str(), attrs.style()) {
                ("Amazon Ember", FontStyle::Normal) => Face::Ui,
                ("Bookerly", FontStyle::Normal) => Face::Serif,
                ("Bookerly", FontStyle::Italic) => Face::Italic,
                _ => return false,
            }
        };
        let weight = attrs.weight().0;
        if self
            .device_faces
            .iter()
            .any(|&(f, w, _)| f == face && w == weight)
        {
            return false;
        }
        self.device_faces.push((face, weight, self.faces.len()));
        self.faces.push(font);
        true
    }

    fn shape(&mut self, text: &str, style: Style) -> Arc<Run> {
        let key = (
            MetricsKey {
                face: style.face,
                size: style.size,
                weight: style.weight,
            },
            text.to_owned(),
        );
        if let Some(run) = self.runs.get(&key) {
            return run.clone();
        }
        if self.runs.len() >= 8192 {
            self.runs.clear();
        }

        let primary = self
            .device_faces
            .iter()
            .filter(|(face, _, _)| *face == style.face)
            .min_by_key(|(_, weight, _)| weight.abs_diff(style.weight))
            .map_or_else(
                || match style.face {
                    Face::Ui => 0,
                    Face::Serif | Face::Literata | Face::Custom => 1,
                    Face::Italic | Face::LiterataItalic | Face::CustomItalic => 2,
                    Face::Mono => 3,
                },
                |(_, _, index)| *index,
            );
        let mut spans: Vec<(usize, String)> = Vec::new();
        for letter in text.chars() {
            let available = |index: usize| self.faces[index].reference().charmap().map(letter) != 0;
            let font = if available(primary) || letter.is_whitespace() {
                primary
            } else {
                (0..self.faces.len())
                    .find(|&index| available(index))
                    .unwrap_or(primary)
            };
            if let Some((current, span)) = spans.last_mut().filter(|(current, _)| *current == font)
            {
                let _ = current;
                span.push(letter);
            } else {
                spans.push((font, letter.to_string()));
            }
        }
        let mut width = 0.0;
        let mut glyphs = Vec::new();
        for (font, span) in spans {
            let face = self.faces[font].reference();
            let mut shaper = self
                .shaper
                .builder(face)
                .size(f32::from(style.size))
                .variations([
                    ("wght", f32::from(style.weight)),
                    ("opsz", f32::from(style.size)),
                ])
                .build();
            shaper.add_str(&span);
            shaper.shape_with(|cluster| {
                for glyph in cluster.glyphs {
                    glyphs.push(Glyph {
                        font,
                        id: glyph.id,
                        x: width + glyph.x,
                        y: glyph.y,
                    });
                    width += glyph.advance;
                }
            });
        }
        let run = Arc::new(Run { glyphs, width });
        self.runs.insert(key, run.clone());
        run
    }

    pub fn width(&mut self, text: &str, style: Style) -> f32 {
        self.shape(text, style).width
    }

    pub fn draw(&mut self, frame: &mut Frame, x: f32, baseline: i32, text: &str, style: Style) {
        let scale = frame.scale();
        let y = frame.pixels_for(baseline);
        let run = self.shape(text, style);
        let size = (f32::from(style.size) * scale * 4.0).round() as u16;
        for glyph in &run.glyphs {
            let px = ((x + glyph.x) * scale * 4.0).round() as i32;
            let key = GlyphKey {
                font: glyph.font,
                size,
                weight: style.weight,
                id: glyph.id,
                quarter: px.rem_euclid(4) as u8,
                thickness: style.thickening,
            };
            if self.glyphs.len() >= 4096 && !self.glyphs.contains_key(&key) {
                self.glyphs.clear();
            }
            let image = self.glyphs.entry(key).or_insert_with(|| {
                let face = self.faces[glyph.font].reference();
                let mut scaler = self
                    .scaler
                    .builder(face)
                    .size(f32::from(size) / 4.0)
                    .variations([
                        ("wght", f32::from(style.weight)),
                        ("opsz", f32::from(style.size)),
                    ])
                    .build();
                Render::new(&[Source::Outline])
                    .offset(Vector::new(f32::from(key.quarter) / 4.0, 0.0))
                    .embolden(f32::from(style.thickening) * 0.3)
                    .render(&mut scaler, glyph.id)
            });
            if let Some(image) = image {
                let position = image.placement;
                frame.mask(
                    px.div_euclid(4) + position.left,
                    y - position.top - (glyph.y * scale).round() as i32,
                    position.width as usize,
                    position.height as usize,
                    &image.data,
                    style.color,
                );
            }
        }
    }

    pub fn ellipsis(&mut self, text: &str, style: Style, width: f32) -> String {
        if self.width(text, style) <= width {
            return text.to_owned();
        }
        let mut result = String::new();
        for letter in text.chars() {
            result.push(letter);
            if self.width(&format!("{result}…"), style) > width {
                result.pop();
                break;
            }
        }
        format!("{}…", result.trim_end())
    }
}
