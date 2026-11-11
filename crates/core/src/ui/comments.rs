use super::{Graphics, components::Painter};
use crate::{
    gfx::{Frame, INK, Rect, SECONDARY, WIDTH},
    text::{Face, Style},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Comment {
    pub id: u64,
    pub body: Option<String>,
    pub name: Option<String>,
    pub date: String,
    pub children: Vec<Self>,
    pub deleted: bool,
    pub reaction_count: u32,
    pub metadata: Metadata,
    pub children_count: usize,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Metadata {
    pub is_author: bool,
}

pub struct Comments {
    pub rows: Vec<Comment>,
    pub root: Option<usize>,
    pub newest: bool,
    pub page: usize,
}

impl Comments {
    pub fn new(rows: Vec<Comment>) -> Self {
        Self {
            rows,
            root: None,
            newest: false,
            page: 0,
        }
    }

    pub fn back(&mut self) -> bool {
        if self.root.take().is_some() {
            self.page = 0;
            false
        } else {
            true
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Back,
    Sort(bool),
    Thread(usize),
}

pub struct Layout {
    pub hits: Vec<(Rect, Action)>,
    pub pages: usize,
}

enum Row {
    Name(String, String, u32, i32, bool),
    Text(String, i32),
    Replies(usize, usize),
    Rule,
}

impl Row {
    fn height(&self) -> i32 {
        match self {
            Self::Name(..) => 28,
            Self::Text(..) => 27,
            Self::Replies(..) => 42,
            Self::Rule => 17,
        }
    }
}

fn wrap(fonts: &mut crate::text::Fonts, body: &str, width: i32, style: Style) -> Vec<String> {
    let mut output = Vec::new();
    for paragraph in body.lines() {
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let proposed = if current.is_empty() {
                word.to_owned()
            } else {
                format!("{current} {word}")
            };
            if !current.is_empty() && fonts.width(&proposed, style) > width as f32 {
                output.push(std::mem::take(&mut current));
                current.push_str(word);
            } else {
                current = proposed;
            }
        }
        if !current.is_empty() {
            output.push(current);
        }
    }
    output
}

fn collect(
    rows: &mut Vec<Row>,
    comment: &Comment,
    depth: i32,
    root: Option<usize>,
    fonts: &mut crate::text::Fonts,
    style: Style,
) {
    if comment.deleted && comment.children.is_empty() {
        return;
    }
    if comment.deleted {
        rows.push(Row::Text("Comment deleted".into(), depth));
    } else {
        rows.push(Row::Name(
            comment.name.clone().unwrap_or_default(),
            comment.date.split('T').next().unwrap_or_default().into(),
            comment.reaction_count,
            depth,
            comment.metadata.is_author,
        ));
        if let Some(body) = &comment.body {
            for line in wrap(fonts, body, 568 - depth * 20, style) {
                rows.push(Row::Text(line, depth));
            }
        }
    }
    if let Some(root) = root {
        if !comment.children.is_empty() {
            rows.push(Row::Replies(
                root,
                comment.children_count.max(comment.children.len()),
            ));
        }
    } else {
        for reply in &comment.children {
            collect(rows, reply, (depth + 1).min(3), None, fonts, style);
        }
    }
    rows.push(Row::Rule);
}

pub fn render(
    frame: &mut Frame,
    gfx: &mut Graphics,
    view: &Comments,
    library: &crate::model::Library,
) -> Layout {
    let mut p = Painter { frame, gfx };
    super::library::status(&mut p, library);
    let mut hits = vec![(Rect::new(8, 32, 52, 52), Action::Back)];
    p.icon(21, 45, "back", 26, INK);
    p.label(
        64,
        42,
        if view.root.is_some() {
            "Thread"
        } else {
            "Comments"
        },
        22,
        700,
        INK,
    );
    p.rule(0, 87, WIDTH);
    let mut rows = Vec::new();
    let style = Style {
        face: Face::Serif,
        size: 18,
        weight: 400,
        color: INK,
        thickening: 0,
    };
    if let Some(comment) = view.root.and_then(|index| view.rows.get(index)) {
        collect(&mut rows, comment, 0, None, &mut p.gfx.fonts, style);
    } else {
        let mut order: Vec<_> = view.rows.iter().enumerate().collect();
        if view.newest {
            order.sort_by(|(_, a), (_, b)| b.date.cmp(&a.date));
        }
        for (index, comment) in order {
            collect(&mut rows, comment, 0, Some(index), &mut p.gfx.fonts, style);
        }
        p.segments(
            Rect::new(452, 40, 148, 40),
            &["Top", "New"],
            usize::from(view.newest),
        );
        hits.push((Rect::new(452, 35, 74, 52), Action::Sort(false)));
        hits.push((Rect::new(526, 35, 74, 52), Action::Sort(true)));
    }
    let height = p.frame.logical_height();
    let mut page_start = vec![0];
    let mut y = 100;
    for (index, row) in rows.iter().enumerate() {
        if y + row.height() > height - 46 {
            page_start.push(index);
            y = 100;
        }
        y += row.height();
    }
    let pages = page_start.len();
    page_start.push(rows.len());
    let page = view.page.min(pages - 1);
    let mut y = 100;
    for row in &rows[page_start[page]..page_start[page + 1]] {
        match row {
            Row::Name(name, age, likes, depth, author) => {
                let x = 32 + depth * 20;
                if *depth > 0 {
                    p.frame.rect(Rect::new(x - 12, y, 2, 28), crate::gfx::LINE);
                }
                let mut w = p.label(x, y + 2, name, 16, 700, INK);
                if *author {
                    let tag = Rect::new(x + w + 8, y + 2, 64, 20);
                    p.frame.outline(tag, 3, 1, INK, crate::gfx::BG);
                    p.center(tag, "AUTHOR", 12, 700, INK);
                    w += 72;
                }
                p.label(x + w + 8, y + 2, age, 15, 400, SECONDARY);
                p.right(600, y + 2, &format!("♡ {likes}"), 15, 400, SECONDARY);
            }
            Row::Text(text, depth) => {
                let x = 32 + depth * 20;
                if *depth > 0 {
                    p.frame.rect(Rect::new(x - 12, y, 2, 27), crate::gfx::LINE);
                }
                p.frame.set_clip(Some(Rect::new(x, y, 600 - x, 27)));
                p.gfx.fonts.draw(p.frame, x as f32, y + 20, text, style);
                p.frame.set_clip(None);
            }
            Row::Replies(root, count) => {
                p.label(32, y + 8, &format!("{count} replies ›"), 15, 700, INK);
                hits.push((Rect::new(32, y, 200, 52), Action::Thread(*root)));
            }
            Row::Rule => p.rule(32, y + 8, 568),
        }
        y += row.height();
    }
    if rows.is_empty() {
        p.center(
            Rect::new(0, 100, WIDTH, 560),
            "No comments yet.",
            18,
            400,
            SECONDARY,
        );
    }
    p.right(
        600,
        height - 30,
        &format!("{} of {pages}", page + 1),
        14,
        400,
        SECONDARY,
    );
    Layout { hits, pages }
}
