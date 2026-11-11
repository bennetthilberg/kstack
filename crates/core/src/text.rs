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
            shaper: ShapeContext::new(),
            scaler: ScaleContext::new(),
            runs: HashMap::new(),
            glyphs: HashMap::new(),
        }
    }
}

impl Fonts {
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

        let primary = style.face as usize;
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
