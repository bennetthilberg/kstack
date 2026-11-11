use super::components::Painter;
use crate::gfx::{BG, INK, LINE, Rect, SECONDARY, WIDTH};

pub const HEIGHT: i32 = 254;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Character(char),
    Shift,
    Delete,
    Symbols,
    Submit,
}

pub fn draw(
    p: &mut Painter<'_>,
    shift: bool,
    symbols: bool,
    submit: &str,
    enabled: bool,
) -> Vec<(Rect, Key)> {
    let mut hits = Vec::new();
    let top = p.frame.logical_height() - HEIGHT;
    p.frame.rect(Rect::new(0, top, WIDTH, 2), INK);
    let rows = if symbols {
        ["1234567890", "!#$%&*+-=", "_'/:;?"]
    } else {
        ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
    };
    for (i, row) in rows.into_iter().enumerate() {
        let count = row.chars().count() as i32;
        let x = (WIDTH - count * 62 + 4) / 2;
        for (index, mut c) in row.chars().enumerate() {
            if shift {
                c = c.to_ascii_uppercase();
            }
            let rect = Rect::new(x + index as i32 * 62, top + 10 + 60 * i as i32, 58, 56);
            key(p, rect, &c.to_string(), 22, false);
            hits.push((rect, Key::Character(c)));
        }
    }
    for (x, label, action, selected) in [
        (8, "⇧", Key::Shift, shift && !symbols),
        (549, "⌫", Key::Delete, false),
    ] {
        let rect = Rect::new(x, top + 130, 75, 56);
        key(p, rect, label, 20, selected);
        hits.push((rect, action));
    }
    for (x, w, label, action) in [
        (8, 82, if symbols { "ABC" } else { "123" }, Key::Symbols),
        (94, 58, "@", Key::Character('@')),
        (156, 286, "space", Key::Character(' ')),
        (446, 58, ".", Key::Character('.')),
        (508, 116, submit, Key::Submit),
    ] {
        let rect = Rect::new(x, top + 190, w, 56);
        if action == Key::Submit && !enabled {
            p.frame.outline(rect, 6, 1, LINE, BG);
            p.center(rect, label, 16, 500, SECONDARY);
        } else {
            key(p, rect, label, 16, action == Key::Submit);
            hits.push((rect, action));
        }
    }
    hits
}

fn key(p: &mut Painter<'_>, rect: Rect, label: &str, size: u16, primary: bool) {
    p.frame
        .outline(rect, 6, 1, LINE, if primary { INK } else { BG });
    p.center(rect, label, size, 500, if primary { BG } else { INK });
}
