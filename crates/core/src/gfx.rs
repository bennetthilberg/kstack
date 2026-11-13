use std::{io, path::Path};

pub const WIDTH: i32 = 632;
pub const HEIGHT: i32 = 840;
pub const BG: u8 = 255;
pub const INK: u8 = 0;
pub const SECONDARY: u8 = 68;
pub const LINE: u8 = 170;
pub const FILL: u8 = 221;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }

    pub(crate) fn intersection(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = (self.x + self.w).min(other.x + other.w);
        let bottom = (self.y + self.h).min(other.y + other.h);
        Self::new(x, y, (right - x).max(0), (bottom - y).max(0))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    Light,
    #[default]
    Dark,
    DriverDark,
}

pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bitmap")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl Bitmap {
    pub fn png(data: &[u8]) -> Result<Self, png::DecodingError> {
        let mut reader = png::Decoder::new(io::Cursor::new(data)).read_info()?;
        let length = reader
            .output_buffer_size()
            .ok_or_else(|| io::Error::other("Image is too large."))?;
        let mut pixels = vec![0; length];
        let info = reader.next_frame(&mut pixels)?;
        if info.color_type != png::ColorType::Grayscale || info.bit_depth != png::BitDepth::Eight {
            return Err(io::Error::other("Expected an 8-bit grayscale image.").into());
        }
        pixels.truncate(info.buffer_size());
        Ok(Self {
            width: info.width as usize,
            height: info.height as usize,
            pixels,
        })
    }
}

pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    photos: Vec<Rect>,
    clip: Rect,
}

impl Frame {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![BG; width * height],
            photos: Vec::new(),
            clip: Rect::new(0, 0, width as i32, height as i32),
        }
    }

    pub fn scale(&self) -> f32 {
        self.width as f32 / WIDTH as f32
    }

    pub fn logical_height(&self) -> i32 {
        (self.height as f32 / self.scale()).round() as i32
    }

    pub fn pixels_for(&self, units: i32) -> i32 {
        (units as f32 * self.scale()).round() as i32
    }

    pub fn logical_point(&self, x: usize, y: usize) -> (i32, i32) {
        // Map each device pixel back into the rounded edges used by screen_rect.
        let units = |pixel| (((2 * pixel + 1) * WIDTH as usize - 1) / (2 * self.width)) as i32;
        (units(x), units(y))
    }

    pub fn screen_rect(&self, rect: Rect) -> Rect {
        let x = self.pixels_for(rect.x);
        let y = self.pixels_for(rect.y);
        Rect::new(
            x,
            y,
            self.pixels_for(rect.x + rect.w) - x,
            self.pixels_for(rect.y + rect.h) - y,
        )
    }

    pub fn set_clip(&mut self, clip: Option<Rect>) {
        let full = Rect::new(0, 0, self.width as i32, self.height as i32);
        self.clip = clip.map_or(full, |clip| self.screen_rect(clip).intersection(full));
    }

    pub fn rect(&mut self, rect: Rect, grey: u8) {
        let rect = self.screen_rect(rect).intersection(self.clip);
        if rect.w == 0 {
            return;
        }
        for y in rect.y..rect.y + rect.h {
            let start = y as usize * self.width + rect.x as usize;
            self.pixels[start..start + rect.w as usize].fill(grey);
        }
    }

    pub fn rounded(&mut self, rect: Rect, radius: i32, grey: u8) {
        let target = self.screen_rect(rect);
        let rect = target.intersection(self.clip);
        let radius = self.pixels_for(radius).min(target.w.min(target.h) / 2);
        for y in rect.y..rect.y + rect.h {
            let dy = (target.y + radius - y - 1)
                .max(y - (target.y + target.h - radius))
                .max(0);
            let inset = if dy == 0 {
                0
            } else {
                radius - ((radius * radius - dy * dy) as f32).sqrt() as i32
            };
            let start = rect.x.max(target.x + inset);
            let end = (rect.x + rect.w).min(target.x + target.w - inset);
            if end > start {
                let row = y as usize * self.width;
                self.pixels[row + start as usize..row + end as usize].fill(grey);
            }
        }
    }

    pub fn outline(&mut self, rect: Rect, radius: i32, width: i32, grey: u8, fill: u8) {
        self.rounded(rect, radius, grey);
        self.rounded(
            Rect::new(
                rect.x + width,
                rect.y + width,
                rect.w - width * 2,
                rect.h - width * 2,
            ),
            (radius - width).max(0),
            fill,
        );
    }

    pub fn mask(&mut self, x: i32, y: i32, width: usize, height: usize, alpha: &[u8], color: u8) {
        let rect = Rect::new(x, y, width as i32, height as i32).intersection(self.clip);
        for py in rect.y..rect.y + rect.h {
            for px in rect.x..rect.x + rect.w {
                let coverage = alpha[(py - y) as usize * width + (px - x) as usize];
                if coverage == 0 {
                    continue;
                }
                let pixel = &mut self.pixels[py as usize * self.width + px as usize];
                *pixel = blend(*pixel, color, coverage);
            }
        }
    }

    pub fn bitmap(&mut self, dest: Rect, image: &Bitmap, source: Rect, alpha_color: Option<u8>) {
        let target = self.screen_rect(dest);
        let rect = target.intersection(self.clip);
        if target.w <= 0 || target.h <= 0 {
            return;
        }
        for y in rect.y..rect.y + rect.h {
            let sy = source.y + (y - target.y) * source.h / target.h;
            for x in rect.x..rect.x + rect.w {
                let sx = source.x + (x - target.x) * source.w / target.w;
                let src = image.pixels[sy as usize * image.width + sx as usize];
                let pixel = &mut self.pixels[y as usize * self.width + x as usize];
                *pixel = alpha_color.map_or(src, |color| blend(*pixel, color, src));
            }
        }
        if alpha_color.is_none() {
            self.photos.push(rect);
        }
    }

    pub fn invert_pixels(&mut self, rect: Rect) {
        let rect = rect.intersection(Rect::new(0, 0, self.width as i32, self.height as i32));
        if rect.w == 0 {
            return;
        }
        for y in rect.y..rect.y + rect.h {
            let start = y as usize * self.width + rect.x as usize;
            for pixel in &mut self.pixels[start..start + rect.w as usize] {
                *pixel = 255 - *pixel;
            }
        }
    }

    pub fn keep_light(&mut self, rect: Rect) {
        self.photos
            .push(self.screen_rect(rect).intersection(self.clip));
    }

    pub fn occlude_photos(&mut self, overlay: Rect) {
        let overlay = self.screen_rect(overlay);
        let photos = std::mem::take(&mut self.photos);
        for photo in photos {
            let clipped = photo.intersection(overlay);
            if clipped.w == 0 || clipped.h == 0 {
                self.photos.push(photo);
                continue;
            }
            let right = clipped.x + clipped.w;
            let bottom = clipped.y + clipped.h;
            self.photos.extend(
                [
                    Rect::new(photo.x, photo.y, photo.w, clipped.y - photo.y),
                    Rect::new(photo.x, bottom, photo.w, photo.y + photo.h - bottom),
                    Rect::new(photo.x, clipped.y, clipped.x - photo.x, clipped.h),
                    Rect::new(right, clipped.y, photo.x + photo.w - right, clipped.h),
                ]
                .into_iter()
                .filter(|rect| rect.w > 0 && rect.h > 0),
            );
        }
    }

    pub fn finish(&mut self, theme: Theme, quantize: bool) {
        if theme == Theme::Dark {
            self.pixels
                .iter_mut()
                .for_each(|pixel| *pixel = 255 - *pixel);
        }
        if theme != Theme::Light {
            for photo in &self.photos {
                for y in photo.y..photo.y + photo.h {
                    let start = y as usize * self.width + photo.x as usize;
                    for pixel in &mut self.pixels[start..start + photo.w as usize] {
                        *pixel = 255 - *pixel;
                    }
                }
            }
        }
        if quantize {
            for pixel in &mut self.pixels {
                *pixel = ((u16::from(*pixel) + 8) / 17 * 17) as u8;
            }
        }
    }

    pub fn save_png(&self, path: &Path) -> Result<(), png::EncodingError> {
        save_bitmap_png(path, self.width, self.height, &self.pixels)
    }

    pub fn changed_regions(&self, last: &Self) -> Vec<Rect> {
        assert_eq!((self.width, self.height), (last.width, last.height));
        let mut regions = Vec::new();
        let mut current: Option<Rect> = None;
        for y in (0..self.height).step_by(16) {
            let bottom = (y + 16).min(self.height);
            let band = y * self.width..bottom * self.width;
            if self.pixels[band.clone()] == last.pixels[band] {
                regions.extend(current.take());
                continue;
            }
            let mut left = self.width;
            let mut right = 0;
            for x in (0..self.width).step_by(16) {
                let end = (x + 16).min(self.width);
                if (y..bottom).any(|row| {
                    let offset = row * self.width;
                    self.pixels[offset + x..offset + end] != last.pixels[offset + x..offset + end]
                }) {
                    left = left.min(x);
                    right = end;
                }
            }
            if right == 0 {
                regions.extend(current.take());
            } else if let Some(region) = current.as_mut() {
                let right = (region.x + region.w).max(right as i32);
                region.x = region.x.min(left as i32);
                region.w = right - region.x;
                region.h = bottom as i32 - region.y;
            } else {
                current = Some(Rect::new(
                    left as i32,
                    y as i32,
                    (right - left) as i32,
                    (bottom - y) as i32,
                ));
            }
        }
        regions.extend(current);
        regions
    }

    pub fn changed_rows(&self, last: &Self) -> Option<std::ops::Range<usize>> {
        assert_eq!((self.width, self.height), (last.width, last.height));
        let mut rows = self
            .pixels
            .chunks_exact(self.width)
            .zip(last.pixels.chunks_exact(self.width))
            .enumerate();
        let top = rows.find(|(_, (a, b))| a != b)?.0;
        let bottom = rows.rfind(|(_, (a, b))| a != b).map_or(top, |(y, _)| y) + 1;
        Some(top..bottom)
    }
}

impl Bitmap {
    pub fn save_png(&self, path: &Path) -> Result<(), png::EncodingError> {
        save_bitmap_png(path, self.width, self.height, &self.pixels)
    }
}

fn save_bitmap_png(
    path: &Path,
    width: usize,
    height: usize,
    pixels: &[u8],
) -> Result<(), png::EncodingError> {
    let file = io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, width as u32, height as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()
}

fn blend(background: u8, foreground: u8, coverage: u8) -> u8 {
    let coverage = u16::from(coverage);
    ((u16::from(background) * (255 - coverage) + u16::from(foreground) * coverage + 127) / 255)
        as u8
}
