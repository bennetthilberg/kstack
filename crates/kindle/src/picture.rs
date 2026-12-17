use crate::api::Client;
use image::{DynamicImage, GrayImage};
use kstack_core::gfx::Bitmap;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};
use url::Url;

#[derive(Clone, Copy)]
pub enum Size {
    Thumbnail,
    Preview,
    Detail { width: usize, height: usize },
}

const DETAIL_WIDTH: u32 = 2560;
const DETAIL_HEIGHT: u32 = 3200;
const CDN: &str = "https://substackcdn.com/image/fetch";

/// Where the cached copy of a picture lives. `folder` is "img", "thumb", or "detail".
pub fn path(src: &str, folder: &str) -> PathBuf {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    src.hash(&mut hash);
    Path::new("/mnt/us/kstack/data")
        .join(folder)
        .join(format!("{:016x}.png", hash.finish()))
}

pub fn cached(path: &Path) -> Option<Bitmap> {
    let bitmap = Bitmap::png(&fs::read(path).ok()?).ok()?;
    if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(std::time::SystemTime::now());
    }
    Some(bitmap)
}

pub fn fetch(
    client: &mut Client,
    src: &str,
    path: &Path,
    size: Size,
    online: bool,
) -> Option<Bitmap> {
    let better = |bitmap: &Bitmap| match size {
        Size::Detail { width, height } => {
            bitmap.width >= width
                && bitmap.height >= height
                && (bitmap.width > width || bitmap.height > height)
        }
        _ => true,
    };
    if let Some(bitmap) = cached(path).filter(&better) {
        return Some(bitmap);
    }
    if !online {
        return None;
    }
    let data = client.image(&request_url(src, size)).ok()?;
    let mut reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4500);
    limits.max_image_height = Some(4500);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let pixels = match size {
        Size::Thumbnail => decoded
            .resize_to_fill(184, 184, image::imageops::FilterType::Triangle)
            .into_luma8(),
        Size::Preview => decoded.thumbnail(1056, 1400).into_luma8(),
        Size::Detail { .. } => {
            let gray = decoded.into_luma8();
            if gray.width() > DETAIL_WIDTH || gray.height() > DETAIL_HEIGHT {
                DynamicImage::ImageLuma8(gray)
                    .thumbnail(DETAIL_WIDTH, DETAIL_HEIGHT)
                    .into_luma8()
            } else {
                gray
            }
        }
    };
    let bitmap = if matches!(size, Size::Detail { .. }) {
        // Keep the extra grayscale detail until the display samples it.
        Bitmap {
            width: pixels.width() as usize,
            height: pixels.height() as usize,
            pixels: pixels.into_raw(),
        }
    } else {
        dither(pixels)
    };
    if !better(&bitmap) {
        return None;
    }
    if fs::create_dir_all(path.parent()?).is_ok() {
        let temp = path.with_extension("tmp.png");
        if bitmap
            .save_png(&temp)
            .and_then(|()| fs::rename(&temp, path).map_err(Into::into))
            .is_err()
        {
            let _ = fs::remove_file(&temp);
        }
    }
    Some(bitmap)
}

fn request_url(src: &str, size: Size) -> String {
    let decoded;
    let original = if matches!(size, Size::Detail { .. })
        && let Some((_, encoded)) = src
            .strip_prefix("https://substackcdn.com/image/fetch/")
            .and_then(|path| path.split_once('/'))
    {
        decoded = percent_encoding::percent_decode_str(encoded).decode_utf8_lossy();
        decoded.as_ref()
    } else {
        src
    };
    let hosted = Url::parse(original).ok().is_some_and(|url| {
        url.scheme() == "https"
            && match url.host_str() {
                Some("substack-post-media.s3.amazonaws.com") => true,
                Some("bucketeer-e05bbc84-baa3-437e-9518-adb32be77984.s3.amazonaws.com") => {
                    matches!(size, Size::Detail { .. })
                }
                _ => false,
            }
    });
    if !hosted {
        return src.to_owned();
    }
    let transforms = match size {
        Size::Thumbnail => "w_184,h_184,c_fill,f_jpg,q_60".into(),
        Size::Preview => "w_1056,c_limit,f_jpg,q_60".into(),
        Size::Detail { .. } => format!("w_{DETAIL_WIDTH},h_{DETAIL_HEIGHT},c_limit,f_webp,q_90"),
    };
    format!(
        "{CDN}/{transforms}/{}",
        utf8_percent_encode(original, NON_ALPHANUMERIC)
    )
}

fn dither(image: GrayImage) -> Bitmap {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let mut grey: Vec<f32> = image.into_raw().into_iter().map(f32::from).collect();
    let mut pixels = vec![0; width * height];
    for y in 0..height {
        for x in 0..width {
            let index = y * width + x;
            let color = (grey[index] / 17.0).round().clamp(0.0, 15.0) as u8 * 17;
            pixels[index] = color;
            let error = (grey[index] - f32::from(color)) / 16.0;
            if x + 1 < width {
                grey[index + 1] += 7.0 * error;
            }
            if y + 1 < height {
                if x > 0 {
                    grey[index + width - 1] += 3.0 * error;
                }
                grey[index + width] += 5.0 * error;
                if x + 1 < width {
                    grey[index + width + 1] += error;
                }
            }
        }
    }
    Bitmap {
        width,
        height,
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_uses_the_original_instead_of_an_existing_small_cdn_copy() {
        let original =
            "https://substack-post-media.s3.amazonaws.com/public/images/chart_2200x2998.png";
        let preview = request_url(original, Size::Preview);
        let size = Size::Detail {
            width: 1024,
            height: 1400,
        };
        let detail = request_url(&preview, size);
        assert!(preview.contains("w_1056,c_limit,f_jpg,q_60"));
        assert!(detail.contains("w_2560,h_3200,c_limit,f_webp,q_90"));
        assert_eq!(detail, request_url(original, size));
        assert_eq!(
            request_url("https://example.com/plot.png", size),
            "https://example.com/plot.png"
        );
    }
}
