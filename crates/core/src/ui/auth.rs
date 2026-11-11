use super::{Graphics, components::Painter, reader::qr};
use crate::{
    gfx::{BG, Frame, INK, LINE, Rect, SECONDARY, WIDTH},
    text::Style,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Handoff,
    Email,
    Code,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Email,
    Handoff,
    Send,
    Resend,
    Key(char),
    Delete,
    Shift,
    Symbols,
    Restart,
    Exit,
}

#[derive(Default)]
pub struct Auth {
    pub screen: Screen,
    pub email: String,
    pub code: String,
    pub address: Option<String>,
    pub pin: Option<u16>,
    pub error: Option<String>,
    pub working: bool,
    pub shift: bool,
    pub symbols: bool,
}

pub fn render(frame: &mut Frame, gfx: &mut Graphics, auth: &Auth) -> Vec<(Rect, Action)> {
    let mut p = Painter { frame, gfx };
    let mut hits = Vec::new();
    let height = p.frame.logical_height();
    let title = match auth.screen {
        Screen::Handoff => "Sign in from a laptop",
        Screen::Email => "Sign in to Substack",
        Screen::Code => "Enter the code",
    };
    p.label(40, 36, title, 28, 700, INK);
    p.icon(562, 41, "exit", 26, INK);
    hits.push((Rect::new(550, 30, 52, 52), Action::Exit));
    match auth.screen {
        Screen::Handoff => {
            p.label(
                40,
                85,
                "You only do this once. kstack keeps you signed in afterwards.",
                17,
                400,
                SECONDARY,
            );
            if let (Some(address), Some(pin)) = (&auth.address, auth.pin) {
                qr(&mut p, Rect::new(390, 138, 202, 202), address);
                for (i, lines) in [
                    &[
                        "On a laptop signed in to Substack",
                        "and on the same wifi, open:",
                    ][..],
                    &[
                        "Follow the steps on the page",
                        "to copy your Substack session.",
                    ][..],
                    &["Type this number when it asks:"][..],
                ]
                .into_iter()
                .enumerate()
                {
                    let y = 141 + i as i32 * 92;
                    p.frame.outline(Rect::new(40, y, 26, 26), 13, 2, INK, BG);
                    p.center(Rect::new(40, y, 26, 26), &(i + 1).to_string(), 14, 700, INK);
                    for (index, line) in lines.iter().enumerate() {
                        p.label(78, y + index as i32 * 22, line, 16, 400, INK);
                    }
                }
                p.label_fit(78, 190, address, 308, Style::ui(17, 600, INK));
                p.label(78, 355, &format!("{pin:04}"), 27, 700, INK);
                p.rule(40, 405, 552);
                p.label(68, 421, "Waiting for your laptop…", 16, 400, SECONDARY);
                p.icon(40, 421, "refresh", 18, SECONDARY);
            } else if !auth.working {
                let rect = Rect::new(40, 142, 552, 56);
                p.button(rect, "Start laptop sign-in", true);
                hits.push((rect, Action::Restart));
            }
            link(
                &mut p,
                &mut hits,
                40,
                473,
                "Use email instead",
                Action::Email,
            );
            if let Some(error) = &auth.error {
                p.label_fit(40, 520, error, 552, Style::ui(16, 500, INK));
            }
        }
        Screen::Email => {
            p.label(
                40,
                85,
                "Type the email you use for Substack.",
                17,
                400,
                SECONDARY,
            );
            p.label(
                40,
                111,
                "Substack will send you a six-digit code.",
                17,
                400,
                SECONDARY,
            );
            p.frame.outline(Rect::new(40, 160, 552, 60), 8, 2, INK, BG);
            p.label_fit(
                56,
                174,
                if auth.email.is_empty() {
                    "Email address"
                } else {
                    &auth.email
                },
                520,
                Style::ui(
                    20,
                    400,
                    if auth.email.is_empty() {
                        SECONDARY
                    } else {
                        INK
                    },
                ),
            );
            let button = Rect::new(40, 236, 552, 56);
            p.button(
                button,
                if auth.working {
                    "Requesting a code…"
                } else {
                    "Email me a code"
                },
                true,
            );
            if !auth.working {
                hits.push((button, Action::Send));
            }
            link(
                &mut p,
                &mut hits,
                40,
                308,
                "Sign in from a laptop instead",
                Action::Handoff,
            );
            if let Some(error) = &auth.error {
                p.label_fit(40, 363, error, 552, Style::ui(16, 500, INK));
            }
            keyboard(&mut p, &mut hits, height, auth);
        }
        Screen::Code => {
            let description = auth.error.clone().unwrap_or_else(|| {
                format!("Sent to {}. It can take a minute to arrive.", auth.email)
            });
            p.label_fit(
                40,
                85,
                &description,
                552,
                Style::ui(17, 400, if auth.error.is_some() { INK } else { SECONDARY }),
            );
            for i in 0..6 {
                let rect = Rect::new(40 + i * 94, 140, 84, 76);
                let filled = i < auth.code.len() as i32;
                let current = i == auth.code.len() as i32;
                p.frame.outline(
                    rect,
                    8,
                    if current { 4 } else { 2 },
                    if filled || current { INK } else { LINE },
                    BG,
                );
                if let Some(digit) = auth.code.get(i as usize..i as usize + 1) {
                    p.center(rect, digit, 34, 600, INK);
                }
            }
            link(
                &mut p,
                &mut hits,
                40,
                233,
                "Send a new code",
                Action::Resend,
            );
            link(
                &mut p,
                &mut hits,
                207,
                233,
                "Use a different email",
                Action::Email,
            );
            link(
                &mut p,
                &mut hits,
                40,
                288,
                "Sign in from a laptop instead",
                Action::Handoff,
            );
            let top = height - 332;
            p.frame.rect(Rect::new(0, top, WIDTH, 2), INK);
            for (index, symbol) in "123456789 0⌫".chars().enumerate() {
                if symbol == ' ' {
                    continue;
                }
                let rect = Rect::new(
                    40 + index as i32 % 3 * 187,
                    top + 16 + index as i32 / 3 * 78,
                    178,
                    68,
                );
                p.frame.outline(rect, 6, 1, LINE, BG);
                p.center(rect, &symbol.to_string(), 28, 400, INK);
                hits.push((
                    rect,
                    if symbol == '⌫' {
                        Action::Delete
                    } else {
                        Action::Key(symbol)
                    },
                ));
            }
        }
    }
    hits
}

fn link(
    p: &mut Painter<'_>,
    hits: &mut Vec<(Rect, Action)>,
    x: i32,
    y: i32,
    label: &str,
    action: Action,
) {
    let width = p.label(x, y + 13, label, 16, 600, INK);
    p.frame.rect(Rect::new(x, y + 32, width, 1), INK);
    hits.push((Rect::new(x, y, width.max(52), 52), action));
}

fn keyboard(p: &mut Painter<'_>, hits: &mut Vec<(Rect, Action)>, height: i32, auth: &Auth) {
    let top = height - 254;
    p.frame.rect(Rect::new(0, top, WIDTH, 2), INK);
    let rows = if auth.symbols {
        ["1234567890", "!#$%&*+-=", "_'/:;?"]
    } else {
        ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
    };
    for (i, row) in rows.into_iter().enumerate() {
        let count = row.chars().count() as i32;
        let x = (WIDTH - count * 62 + 4) / 2;
        for (index, mut c) in row.chars().enumerate() {
            if auth.shift {
                c = c.to_ascii_uppercase();
            }
            key(
                p,
                hits,
                Rect::new(x + index as i32 * 62, top + 10 + 60 * i as i32, 58, 56),
                &c.to_string(),
                22,
                Action::Key(c),
                false,
            );
        }
    }
    key(
        p,
        hits,
        Rect::new(8, top + 130, 75, 56),
        "⇧",
        20,
        Action::Shift,
        false,
    );
    key(
        p,
        hits,
        Rect::new(549, top + 130, 75, 56),
        "⌫",
        20,
        Action::Delete,
        false,
    );
    for (x, w, label, action, primary) in [
        (
            8,
            82,
            if auth.symbols { "ABC" } else { "123" },
            Action::Symbols,
            false,
        ),
        (94, 58, "@", Action::Key('@'), false),
        (156, 286, "space", Action::Key(' '), false),
        (446, 58, ".", Action::Key('.'), false),
        (508, 116, "Done", Action::Send, true),
    ] {
        key(
            p,
            hits,
            Rect::new(x, top + 190, w, 56),
            label,
            16,
            action,
            primary,
        );
    }
}

fn key(
    p: &mut Painter<'_>,
    hits: &mut Vec<(Rect, Action)>,
    rect: Rect,
    label: &str,
    size: u16,
    action: Action,
    primary: bool,
) {
    p.frame
        .outline(rect, 6, 1, LINE, if primary { INK } else { BG });
    p.center(rect, label, size, 500, if primary { BG } else { INK });
    hits.push((rect, action));
}
