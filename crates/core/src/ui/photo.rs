use crate::{
    content::Image,
    gfx::{Bitmap, Frame, Rect, WIDTH},
};

const TOOLBAR_HEIGHT: i32 = 52;
const MAX_ZOOM: f32 = 4.0;

#[derive(Clone, Debug)]
pub struct Photo {
    pub image: Image,
    zoom: f32,
    offset: (f32, f32),
}

impl Photo {
    pub fn new(image: Image) -> Self {
        Self {
            image,
            zoom: 1.0,
            offset: (0.0, 0.0),
        }
    }

    pub fn viewport(height: i32) -> Rect {
        Rect::new(0, TOOLBAR_HEIGHT, WIDTH, height - TOOLBAR_HEIGHT)
    }

    pub fn zoomed(&self) -> bool {
        self.zoom > 1.0
    }

    pub fn fit(&mut self) {
        self.zoom = 1.0;
        self.offset = (0.0, 0.0);
    }

    pub fn zoom_in(&mut self) {
        self.zoom = 2.0;
        self.offset = (0.0, 0.0);
    }

    fn size(&self, view: Rect, bitmap: &Bitmap) -> (i32, i32) {
        let fit = fitted(view, bitmap);
        (
            (fit.w as f32 * self.zoom).round() as i32,
            (fit.h as f32 * self.zoom).round() as i32,
        )
    }

    pub fn bounds(&self, view: Rect, bitmap: &Bitmap) -> Rect {
        let (w, h) = self.size(view, bitmap);
        let x = ((view.w - w) as f32 / 2.0 + self.offset.0).floor() as i32;
        let y = ((view.h - h) as f32 / 2.0 + self.offset.1).floor() as i32;
        Rect::new(view.x + x, view.y + y, w, h)
    }

    pub fn transform(
        &mut self,
        view: Rect,
        bitmap: &Bitmap,
        from: (f32, f32),
        to: (f32, f32),
        scale: f32,
    ) -> bool {
        let before = self.bounds(view, bitmap);
        let was_zoomed = self.zoomed();
        let zoom = (self.zoom * scale).clamp(1.0, MAX_ZOOM);
        let ratio = zoom / self.zoom;
        self.zoom = zoom;
        let (w, h) = self.size(view, bitmap);
        let move_axis = |from: f32, to: f32, offset: f32, start: i32, extent: i32, size: i32| {
            let center = start as f32 + extent as f32 / 2.0;
            let limit = (size - extent).max(0) as f32 / 2.0;
            // Keep the part of the photo under the old midpoint under the new one.
            (to - center - (from - center - offset) * ratio).clamp(-limit, limit)
        };
        self.offset = (
            move_axis(from.0, to.0, self.offset.0, view.x, view.w, w),
            move_axis(from.1, to.1, self.offset.1, view.y, view.h, h),
        );
        self.bounds(view, bitmap) != before || self.zoomed() != was_zoomed
    }
}

pub fn fitted(rect: Rect, bitmap: &Bitmap) -> Rect {
    let scale = (rect.w as f32 / bitmap.width as f32).min(rect.h as f32 / bitmap.height as f32);
    let w = (bitmap.width as f32 * scale)
        .round()
        .clamp(1.0, rect.w as f32) as i32;
    let h = (bitmap.height as f32 * scale)
        .round()
        .clamp(1.0, rect.h as f32) as i32;
    Rect::new(rect.x + (rect.w - w) / 2, rect.y + (rect.h - h) / 2, w, h)
}

pub fn draw(frame: &mut Frame, dest: Rect, bitmap: &Bitmap, math: bool) {
    frame.bitmap(
        dest,
        bitmap,
        Rect::new(0, 0, bitmap.width as i32, bitmap.height as i32),
        None,
    );
    if math {
        frame.occlude_photos(dest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_its_anchor_and_panning_stops_at_image_edges() {
        let bitmap = Bitmap {
            width: 632,
            height: 632,
            pixels: Vec::new(),
        };
        let view = Photo::viewport(840);
        let mut photo = Photo::new(Image {
            src: String::new(),
            width: 632,
            height: 632,
            caption: Vec::new(),
            math: false,
        });
        let at = (230.0, 390.0);
        let original = photo.bounds(view, &bitmap);
        assert!(photo.transform(view, &bitmap, at, at, 2.0));
        let zoomed = photo.bounds(view, &bitmap);
        assert_eq!((zoomed.w, zoomed.h), (original.w * 2, original.h * 2));
        assert_eq!(zoomed.x, 2 * original.x - at.0 as i32);
        assert_eq!(zoomed.y, 2 * original.y - at.1 as i32);
        assert!(photo.transform(view, &bitmap, at, (3000.0, -3000.0), 1.0));
        let edge = photo.bounds(view, &bitmap);
        assert_eq!(edge.x, 0);
        assert_eq!(edge.y + edge.h, 840);
        assert!(!photo.transform(view, &bitmap, at, (3000.0, -3000.0), 1.0));
        assert!(photo.transform(view, &bitmap, at, at, 0.1));
        assert_eq!(photo.bounds(view, &bitmap), original);
    }
}
