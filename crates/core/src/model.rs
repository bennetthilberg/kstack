use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ListItem {
    pub id: u64,
    pub publication: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author: String,
    pub title: String,
    pub subtitle: String,
    pub time: String,
    pub day: Option<String>,
    #[serde(skip_serializing_if = "is_zero")]
    pub opened_at: u64,
    pub words: u32,
    pub fraction: f32,
    pub server_fraction: Option<f32>,
    pub unread: bool,
    pub finished: bool,
    pub downloaded: bool,
    pub preview: bool,
    pub saved: bool,
    pub comments: u32,
    pub thumbnail: Option<usize>,
    pub cover_url: Option<String>,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl ListItem {
    pub fn minutes(&self, wpm: u32, remaining: bool) -> u32 {
        let fraction = if remaining {
            1.0 - self.fraction.clamp(0.0, 1.0)
        } else {
            1.0
        };
        ((self.words as f32 * fraction / wpm.max(1) as f32).ceil() as u32).max(1)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Inbox,
    Saved,
    History,
    ForYou,
}

impl Tab {
    pub const ALL: [Self; 4] = [Self::Inbox, Self::Saved, Self::History, Self::ForYou];
    pub const COUNT: usize = Self::ALL.len();

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Inbox => "Inbox",
            Self::Saved => "Saved",
            Self::History => "History",
            Self::ForYou => "For You",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Saved => "bookmark",
            Self::History => "history",
            Self::ForYou => "foryou",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    Online,
    Offline,
    WifiOff,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub thumbnails: bool,
    pub hide_media: bool,
    pub automatic_download: u8,
    pub download_images: bool,
    pub full_refresh: u8,
    pub sync_read_state: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            thumbnails: true,
            hide_media: true,
            automatic_download: 0,
            download_images: true,
            full_refresh: 4,
            sync_read_state: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Main,
    Row(usize),
    Setting(usize),
}

pub struct Library {
    pub lists: [Vec<ListItem>; Tab::COUNT],
    pub tab: Tab,
    pub page: usize,
    pub menu: Option<Menu>,
    pub settings_open: bool,
    pub settings: Settings,
    pub connection: Connection,
    pub new_count: u32,
    pub downloads: Option<(usize, usize)>,
    pub session_expiring: bool,
    pub continue_reading: Option<ListItem>,
    pub page_count_hint: [usize; Tab::COUNT],
    pub more_posts: [bool; Tab::COUNT],
    pub loading_posts: [bool; Tab::COUNT],
    pub for_you_error: bool,
    pub opening_post: bool,
    pub reading_speed: u32,
    pub clock: String,
    pub battery: u8,
    pub last_refresh: Option<String>,
    pub pending_downloads: Option<u32>,
    pub account_label: Option<String>,
    pub storage_label: Option<String>,
    pub version_label: String,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            lists: std::array::from_fn(|_| Vec::new()),
            tab: Tab::Inbox,
            page: 0,
            menu: None,
            settings_open: false,
            settings: Settings::default(),
            connection: Connection::Online,
            new_count: 0,
            downloads: None,
            session_expiring: false,
            continue_reading: None,
            page_count_hint: [0; Tab::COUNT],
            more_posts: [false; Tab::COUNT],
            loading_posts: [false; Tab::COUNT],
            for_you_error: false,
            opening_post: false,
            reading_speed: 230,
            clock: String::new(),
            battery: 100,
            last_refresh: None,
            pending_downloads: None,
            account_label: None,
            storage_label: None,
            version_label: format!("kstack {}", env!("CARGO_PKG_VERSION")),
        }
    }
}

impl Library {
    pub fn items(&self) -> &[ListItem] {
        &self.lists[self.tab as usize]
    }
}
