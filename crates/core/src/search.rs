use crate::{
    model::{Library, ListItem},
    store::{PostState, State},
};
use std::{cmp::Reverse, collections::HashSet};

const QUERY_LIMIT: usize = 120;
const RECENT_LIMIT: usize = 4;
pub const ROW_HEIGHT: i32 = 124;
pub const RESULTS_TOP: i32 = 140;
pub const FOOTER_HEIGHT: i32 = 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Posts,
    Publications,
    Library,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::Posts, Self::Publications, Self::Library];

    pub fn label(self) -> &'static str {
        match self {
            Self::Posts => "Posts",
            Self::Publications => "Publications",
            Self::Library => "Library",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Publication {
    pub id: u64,
    pub name: String,
    pub author: String,
    pub subdomain: String,
    pub logo: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Row {
    Post(ListItem),
    Publication(Publication),
}

impl Row {
    pub fn post(&self) -> Option<&ListItem> {
        match self {
            Self::Post(post) => Some(post),
            Self::Publication(_) => None,
        }
    }

    pub fn cover(&self) -> Option<&str> {
        match self {
            Self::Post(post) => post.cover_url.as_deref(),
            Self::Publication(publication) => publication.logo.as_deref(),
        }
    }

    fn id(&self) -> u64 {
        match self {
            Self::Post(post) => post.id,
            Self::Publication(publication) => publication.id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Query {
    Posts {
        text: String,
        page: usize,
    },
    Publications(String),
    Library(String),
    Archive {
        publication: Publication,
        cursor: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub generation: u64,
    pub sequence: u64,
    pub query: Query,
}

#[derive(Default)]
pub struct Batch {
    pub rows: Vec<Row>,
    pub next: Option<Query>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Offline,
    Unavailable,
}

struct Pending {
    sequence: u64,
    advance_from: Option<usize>,
}

#[derive(Default)]
pub struct Results {
    pub rows: Vec<Row>,
    pub page: usize,
    pub failure: Option<Failure>,
    loaded: bool,
    next: Option<Query>,
    pending: Option<Pending>,
}

impl Results {
    pub fn pages(&self, page_size: usize) -> usize {
        self.rows.len().div_ceil(page_size).max(1)
    }

    pub fn more(&self) -> bool {
        self.next.is_some()
    }

    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    pub fn waiting(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| pending.advance_from.is_some())
    }
}

pub struct Search {
    pub active: bool,
    pub editing: bool,
    pub draft: String,
    pub shift: bool,
    pub symbols: bool,
    pub scope: Scope,
    recent: [Vec<String>; Scope::ALL.len()],
    pub open_failed: bool,
    scope_before_edit: Scope,
    page_size: usize,
    submitted: String,
    results: [Results; Scope::ALL.len()],
    archive: Option<(Publication, Results)>,
    generation: u64,
    sequence: u64,
}

impl Search {
    pub fn new(height: i32) -> Self {
        Self {
            active: false,
            editing: false,
            draft: String::new(),
            shift: false,
            symbols: false,
            scope: Scope::Posts,
            recent: Default::default(),
            open_failed: false,
            scope_before_edit: Scope::Posts,
            page_size: ((height - RESULTS_TOP - FOOTER_HEIGHT) / ROW_HEIGHT).clamp(1, 5) as usize,
            submitted: String::new(),
            results: Default::default(),
            archive: None,
            generation: 0,
            sequence: 0,
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn page_size(&self) -> usize {
        self.page_size
    }

    pub fn publication(&self) -> Option<&Publication> {
        self.archive.as_ref().map(|(publication, _)| publication)
    }

    pub fn recent(&self) -> &[String] {
        &self.recent[self.scope as usize]
    }

    pub fn use_recent(&mut self, index: usize) -> Option<Request> {
        self.draft = self.recent().get(index)?.clone();
        self.submit()
    }

    pub fn results(&self) -> &Results {
        if let Some((_, results)) = &self.archive {
            results
        } else {
            &self.results[self.scope as usize]
        }
    }

    fn results_mut(&mut self) -> &mut Results {
        if let Some((_, results)) = &mut self.archive {
            results
        } else {
            &mut self.results[self.scope as usize]
        }
    }

    pub fn visible(&self) -> &[Row] {
        let results = self.results();
        let start = results.page * self.page_size;
        &results.rows[start..(start + self.page_size).min(results.rows.len())]
    }

    pub fn start(&mut self, scope: Scope) {
        self.active = true;
        self.scope = scope;
        self.edit();
    }

    pub fn back(&mut self) {
        self.open_failed = false;
        if self.archive.take().is_some() {
            return;
        }
        if self.editing && !self.submitted.is_empty() {
            self.draft.clone_from(&self.submitted);
            self.scope = self.scope_before_edit;
            self.editing = false;
            return;
        }
        self.active = false;
        self.editing = false;
        self.draft.clear();
        self.submitted.clear();
        self.results = Default::default();
        self.generation += 1;
    }

    pub fn edit(&mut self) {
        if self.editing {
            return;
        }
        self.open_failed = false;
        self.scope_before_edit = self.scope;
        self.editing = true;
        self.shift = false;
        self.symbols = false;
    }

    pub fn type_char(&mut self, c: char) {
        if self.draft.chars().count() < QUERY_LIMIT
            && (!c.is_whitespace() || !self.draft.is_empty())
        {
            self.draft.push(c);
            self.shift = false;
        }
    }

    pub fn delete(&mut self, word: bool) {
        if word {
            let tail = self.draft.trim_end();
            let start = tail
                .char_indices()
                .rev()
                .find(|(_, ch)| ch.is_whitespace())
                .map_or(0, |(index, ch)| index + ch.len_utf8());
            self.draft.truncate(start);
        } else {
            self.draft.pop();
        }
    }

    pub fn submit(&mut self) -> Option<Request> {
        let text = self.draft.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return None;
        }
        let recent = &mut self.recent[self.scope as usize];
        let folded = text.to_lowercase();
        recent.retain(|old| old.to_lowercase() != folded);
        recent.insert(0, text.clone());
        recent.truncate(RECENT_LIMIT);
        self.draft.clone_from(&text);
        self.editing = false;
        self.open_failed = false;
        if self.submitted != text {
            self.submitted = text;
            self.results = Default::default();
            self.generation += 1;
        }
        self.load_first()
    }

    pub fn show_scope(&mut self, scope: Scope) -> Option<Request> {
        self.scope = scope;
        self.open_failed = false;
        if self.editing {
            None
        } else {
            self.load_first()
        }
    }

    pub fn show_publication(&mut self, publication: Publication) -> Option<Request> {
        self.archive = Some((publication, Results::default()));
        self.open_failed = false;
        self.load_first()
    }

    pub fn turn(&mut self, forward: bool) -> Option<Request> {
        self.open_failed = false;
        let page_size = self.page_size;
        let results = self.results_mut();
        if !forward {
            results.page = results.page.saturating_sub(1);
            if let Some(pending) = &mut results.pending {
                pending.advance_from = None;
            }
            return None;
        }
        if results.page + 1 < results.pages(page_size) {
            results.page += 1;
            if results.page + 1 == results.pages(page_size) && results.failure.is_none() {
                return self.request(false);
            }
            return None;
        }
        self.request(true)
    }

    pub fn retry(&mut self) -> Option<Request> {
        self.request(true)
    }

    fn load_first(&mut self) -> Option<Request> {
        if self.results().loaded || self.results().failure.is_some() {
            return None;
        }
        self.request(false)
    }

    fn request(&mut self, advance: bool) -> Option<Request> {
        let results = self.results_mut();
        if let Some(pending) = &mut results.pending {
            if advance {
                pending.advance_from = Some(results.page);
            }
            return None;
        }
        let query = if results.loaded {
            results.next.clone()?
        } else if let Some(publication) = self.publication() {
            Query::Archive {
                publication: publication.clone(),
                cursor: None,
            }
        } else {
            let text = self.submitted.clone();
            match self.scope {
                Scope::Posts => Query::Posts { text, page: 0 },
                Scope::Publications => Query::Publications(text),
                Scope::Library => Query::Library(text),
            }
        };
        self.sequence += 1;
        let sequence = self.sequence;
        let results = self.results_mut();
        results.failure = None;
        results.pending = Some(Pending {
            sequence,
            advance_from: advance.then_some(results.page),
        });
        Some(Request {
            generation: self.generation,
            sequence,
            query,
        })
    }

    /// Accept a response only for the query and result list that requested it.
    pub fn complete(&mut self, request: &Request, response: Result<Batch, Failure>) -> bool {
        if !self.active || request.generation != self.generation {
            return false;
        }
        let (results, visible) = match &request.query {
            Query::Archive { .. } => {
                let Some((_, results)) = &mut self.archive else {
                    return false;
                };
                (results, true)
            }
            query => {
                let scope = match query {
                    Query::Posts { .. } => Scope::Posts,
                    Query::Publications(_) => Scope::Publications,
                    Query::Library(_) => Scope::Library,
                    Query::Archive { .. } => unreachable!(),
                };
                (
                    &mut self.results[scope as usize],
                    self.scope == scope && self.archive.is_none(),
                )
            }
        };
        let Some(pending) = results
            .pending
            .take_if(|pending| pending.sequence == request.sequence)
        else {
            return false;
        };
        match response {
            Ok(batch) => {
                let mut ids: HashSet<_> = results.rows.iter().map(Row::id).collect();
                results
                    .rows
                    .extend(batch.rows.into_iter().filter(|row| ids.insert(row.id())));
                results.next = batch.next.filter(|next| *next != request.query);
                results.loaded = true;
                if pending.advance_from == Some(results.page)
                    && results.page + 1 < results.pages(self.page_size)
                    && visible
                    && !self.editing
                {
                    results.page += 1;
                }
            }
            Err(error) => results.failure = Some(error),
        }
        visible && !self.editing
    }

    pub fn update_post(&mut self, id: u64, state: &PostState) {
        for results in self
            .results
            .iter_mut()
            .chain(self.archive.iter_mut().map(|(_, results)| results))
        {
            if let Some(Row::Post(post)) = results
                .rows
                .iter_mut()
                .find(|row| row.post().is_some_and(|post| post.id == id))
            {
                apply_post_state(post, state);
            }
        }
    }
}

pub fn apply_post_state(post: &mut ListItem, state: &PostState) {
    post.fraction = post.fraction.max(state.fraction);
    post.finished |= state.finished;
    post.saved = state.saved.unwrap_or(post.saved);
    post.downloaded |= state.downloaded;
}

pub fn library_matches(
    library: &Library,
    state: &State,
    query: &str,
    mut available: impl FnMut(u64) -> bool,
) -> Batch {
    fn normalize(text: &str) -> String {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    }

    let query = normalize(query);
    if query.is_empty() {
        return Batch::default();
    }
    let words: Vec<_> = query.split_whitespace().collect();
    let mut matches = Vec::new();
    let mut checked = HashSet::new();
    for post in library.lists.iter().flatten() {
        let title = normalize(&post.title);
        let byline = normalize(&format!("{} {}", post.publication, post.author));
        let subtitle = normalize(&post.subtitle);
        let all = |text: &str| words.iter().all(|word| text.contains(word));
        let score = if title == query {
            5
        } else if title.starts_with(&query) {
            4
        } else if title.contains(&query) {
            3
        } else if all(&title) || all(&byline) {
            2
        } else if words
            .iter()
            .all(|word| title.contains(word) || byline.contains(word) || subtitle.contains(word))
        {
            1
        } else {
            continue;
        };
        matches.push((score, post));
    }
    matches.sort_by_key(|(score, _)| Reverse(*score));
    let rows = matches
        .into_iter()
        .filter_map(|(_, post)| {
            if !checked.insert(post.id) || !available(post.id) {
                return None;
            }
            let mut post = post.clone();
            if let Some(local) = state.posts.get(&post.id) {
                apply_post_state(&mut post, local);
            }
            post.unread = false;
            Some(Row::Post(post))
        })
        .collect();
    Batch { rows, next: None }
}
