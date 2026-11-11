use crate::{
    gfx::{BG, Bitmap, Frame, INK, LINE, Rect, SECONDARY, WIDTH},
    text::{Fonts, Style},
};

const ICON_SIZE: i32 = 52;
const ICON_NAMES: &str = include_str!("../../../../assets/icons/line-icons.txt");

pub struct Graphics {
    pub fonts: Fonts,
    icons: Bitmap,
}

impl Default for Graphics {
    fn default() -> Self {
        Self {
            fonts: Fonts::default(),
            icons: Bitmap::png(include_bytes!("../../../../assets/icons/line-icons.png"))
                .expect("Bundled line icons"),
        }
    }
}

pub struct Painter<'a> {
    pub frame: &'a mut Frame,
    pub gfx: &'a mut Graphics,
}

impl Painter<'_> {
    pub fn label(&mut self, x: i32, y: i32, text: &str, size: u16, weight: u16, color: u8) -> i32 {
        let style = Style::ui(size, weight, color);
        self.gfx
            .fonts
            .draw(self.frame, x as f32, y + i32::from(size), text, style);
        self.gfx.fonts.width(text, style).ceil() as i32
    }

    pub fn label_fit(&mut self, x: i32, y: i32, text: &str, width: i32, style: Style) {
        let text = self.gfx.fonts.ellipsis(text, style, width as f32);
        self.gfx.fonts.draw(
            self.frame,
            x as f32,
            y + i32::from(style.size),
            &text,
            style,
        );
    }

    pub fn center(&mut self, rect: Rect, text: &str, size: u16, weight: u16, color: u8) {
        let style = Style::ui(size, weight, color);
        let x = rect.x as f32 + (rect.w as f32 - self.gfx.fonts.width(text, style)) / 2.0;
        let baseline = rect.y + (rect.h + i32::from(size)) / 2 - 2;
        self.gfx.fonts.draw(self.frame, x, baseline, text, style);
    }

    pub fn right(&mut self, right: i32, y: i32, text: &str, size: u16, weight: u16, color: u8) {
        let style = Style::ui(size, weight, color);
        let x = right as f32 - self.gfx.fonts.width(text, style);
        self.gfx
            .fonts
            .draw(self.frame, x, y + i32::from(size), text, style);
    }

    pub fn uppercase(&mut self, x: i32, y: i32, text: &str) {
        let style = Style::ui(13, 700, SECONDARY);
        let mut pen = x as f32;
        for letter in text.to_uppercase().chars() {
            let mut buffer = [0; 4];
            let letter = letter.encode_utf8(&mut buffer);
            self.gfx.fonts.draw(self.frame, pen, y + 13, letter, style);
            pen += self.gfx.fonts.width(letter, style) + 1.04;
        }
    }

    pub fn icon(&mut self, x: i32, y: i32, name: &str, size: i32, color: u8) {
        let Some(index) = ICON_NAMES.lines().position(|item| item == name) else {
            return;
        };
        self.frame.bitmap(
            Rect::new(x, y, size, size),
            &self.gfx.icons,
            Rect::new(0, index as i32 * ICON_SIZE, ICON_SIZE, ICON_SIZE),
            Some(color),
        );
    }

    pub fn rule(&mut self, x: i32, y: i32, width: i32) {
        self.frame.rect(Rect::new(x, y, width, 1), LINE);
    }

    pub fn progress(&mut self, x: i32, y: i32, fraction: f32) {
        self.frame.outline(Rect::new(x, y, 120, 8), 4, 1, INK, BG);
        self.frame.rounded(
            Rect::new(
                x + 1,
                y + 1,
                (fraction.clamp(0.0, 1.0) * 118.0).round() as i32,
                6,
            ),
            3,
            INK,
        );
    }

    pub fn toggle(&mut self, x: i32, y: i32, selected: bool) {
        let background = if selected { INK } else { BG };
        self.frame
            .outline(Rect::new(x, y, 52, 30), 15, 2, INK, background);
        self.frame.rounded(
            Rect::new(x + if selected { 27 } else { 5 }, y + 5, 20, 20),
            10,
            if selected { BG } else { INK },
        );
    }

    pub fn day_label(&mut self, y: i32, label: &str) {
        self.uppercase(32, y + 15, label);
        self.rule(0, y + 43, WIDTH);
    }

    pub fn sheet(&mut self, height: i32) -> i32 {
        let bottom = self.frame.logical_height();
        let top = bottom - height;
        self.frame
            .occlude_photos(Rect::new(0, top, WIDTH, height + 1));
        self.frame.rect(Rect::new(0, top, WIDTH, height + 1), BG);
        self.frame.rect(Rect::new(0, top, WIDTH, 2), INK);
        self.frame
            .rounded(Rect::new((WIDTH - 48) / 2, top + 11, 48, 4), 2, LINE);
        top + 24
    }

    pub fn action_row(&mut self, y: i32, icon: &str, name: &str, value: Option<&str>, last: bool) {
        self.icon(32, y + 17, icon, 26, INK);
        self.label(74, y + 17, name, 18, 400, INK);
        if let Some(value) = value {
            self.right(600, y + 19, value, 15, 400, SECONDARY);
        }
        if !last {
            self.rule(32, y + 59, WIDTH - 64);
        }
    }

    pub fn button(&mut self, rect: Rect, label: &str, primary: bool) {
        let (background, foreground) = if primary { (INK, BG) } else { (BG, INK) };
        self.frame.outline(rect, 8, 2, INK, background);
        self.center(rect, label, 18, 700, foreground);
    }

    pub fn segments(&mut self, rect: Rect, labels: &[&str], selected: usize) {
        self.frame.outline(rect, 8, 2, INK, BG);
        let mut left = rect.x + 2;
        for (index, label) in labels.iter().enumerate() {
            let right = rect.x + 2 + (rect.w - 4) * (index as i32 + 1) / labels.len() as i32;
            let cell = Rect::new(left, rect.y + 2, right - left, rect.h - 4);
            if index == selected {
                self.frame.rect(cell, INK);
            }
            self.center(
                cell,
                label,
                17,
                600,
                if index == selected { BG } else { INK },
            );
            if index != 0 {
                self.frame.rect(Rect::new(left, cell.y, 2, cell.h), INK);
            }
            left = right;
        }
    }

    pub fn stepper(&mut self, rect: Rect, count: i32, selected: i32) {
        self.button(Rect::new(rect.x, rect.y, 64, rect.h), "−", false);
        self.button(
            Rect::new(rect.x + rect.w - 64, rect.y, 64, rect.h),
            "+",
            false,
        );
        let width = (rect.w - 156) / count;
        for i in 0..count {
            self.frame.outline(
                Rect::new(
                    rect.x + 78 + i * width,
                    rect.y + (rect.h - 16) / 2,
                    width - 4,
                    16,
                ),
                2,
                1,
                INK,
                if i <= selected { INK } else { BG },
            );
        }
    }
}
