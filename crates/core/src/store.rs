use crate::{
    model::Settings,
    paginate::{Position, Reading},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{collections::BTreeMap, fs, io, path::Path};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PostState {
    pub position: Position,
    pub fraction: f32,
    pub finished: bool,
    pub opened_at: u64,
    pub saved: Option<bool>,
    pub liked: bool,
    pub downloaded: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct State {
    pub current: Option<u64>,
    pub tab: usize,
    pub page: usize,
    pub reading: Reading,
    pub settings: Settings,
    pub posts: BTreeMap<u64, PostState>,
    pub wpm: u32,
    // Earlier versions saved the display experiment here under a different name.
    #[serde(rename = "driver_dark_refresh")]
    pub driver_dark: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            current: None,
            tab: 0,
            page: 0,
            reading: Reading::default(),
            settings: Settings::default(),
            posts: BTreeMap::new(),
            wpm: 230,
            driver_dark: true,
        }
    }
}

pub fn read<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    serde_json::from_reader(io::BufReader::new(fs::File::open(path)?)).map_err(io::Error::other)
}

pub fn write<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("No directory for the data file."))?;
    fs::create_dir_all(parent)?;
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = std::path::PathBuf::from(temporary);
    // JSON emits small fragments. Buffer them before writing to Kindle USB
    // storage, where each write crosses the filesystem process.
    let mut file = io::BufWriter::new(fs::File::create(&temporary)?);
    serde_json::to_writer(&mut file, value).map_err(io::Error::other)?;
    io::Write::flush(&mut file)?;
    drop(file);
    fs::rename(&temporary, path)
}
