//! Offline word lookup from the file `scripts/build-dictionary.py` writes.
//!
//! The file is a run of compressed blocks, each holding a few hundred words
//! in sorted order, followed by an index of every block's first word. A lookup
//! binary-searches the index, inflates one block, and scans it.

use crate::content::{Block, Span};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

const MAGIC: &[u8; 8] = b"KDICT\x01\0\0";
const MAX_BLOCK: u32 = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 6;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sense {
    pub gloss: String,
    pub example: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub headword: String,
    /// "noun", "verb", and so on.
    pub part: String,
    pub ipa: String,
    pub senses: Vec<Sense>,
    /// Words this entry is a form or variant of, such as "run" for "ran".
    pub lemmas: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub word: String,
    pub entries: Vec<Entry>,
}

struct BlockRef {
    first: String,
    offset: u64,
    length: u32,
}

pub struct Dictionary<R = File> {
    source: R,
    blocks: Vec<BlockRef>,
    /// The last block read. Following "ran" to "run" often lands nearby.
    cached: Option<(usize, String)>,
}

impl Dictionary<File> {
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::new(File::open(path)?)
    }
}

impl<R: Read + Seek> Dictionary<R> {
    pub fn new(mut source: R) -> io::Result<Self> {
        let bad = || io::Error::other("This is not a kstack dictionary.");
        let mut header = [0; 20];
        source.read_exact(&mut header)?;
        if &header[..8] != MAGIC {
            return Err(bad());
        }
        let count = u32::from_le_bytes(header[8..12].try_into().unwrap()) as usize;
        let index_at = u64::from_le_bytes(header[12..20].try_into().unwrap());
        source.seek(SeekFrom::Start(index_at))?;
        let mut index = Vec::new();
        source
            .by_ref()
            .take(64 * 1024 * 1024)
            .read_to_end(&mut index)?;
        let mut blocks = Vec::with_capacity(count.min(1 << 20));
        let mut at = 0;
        for _ in 0..count {
            let fixed = index.get(at..at + 14).ok_or_else(bad)?;
            let offset = u64::from_le_bytes(fixed[..8].try_into().unwrap());
            let length = u32::from_le_bytes(fixed[8..12].try_into().unwrap());
            let key = u16::from_le_bytes(fixed[12..14].try_into().unwrap()) as usize;
            let first = index.get(at + 14..at + 14 + key).ok_or_else(bad)?;
            blocks.push(BlockRef {
                first: String::from_utf8(first.to_vec()).map_err(|_| bad())?,
                offset,
                length,
            });
            at += 14 + key;
        }
        Ok(Self {
            source,
            blocks,
            cached: None,
        })
    }

    fn block(&mut self, index: usize) -> Option<&str> {
        if self.cached.as_ref().is_none_or(|(held, _)| *held != index) {
            let block = self.blocks.get(index)?;
            if block.length > MAX_BLOCK {
                return None;
            }
            let mut packed = vec![0; block.length as usize];
            self.source.seek(SeekFrom::Start(block.offset)).ok()?;
            self.source.read_exact(&mut packed).ok()?;
            let bytes = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(
                &packed,
                MAX_BLOCK as usize,
            )
            .ok()?;
            self.cached = Some((index, String::from_utf8(bytes).ok()?));
        }
        self.cached.as_ref().map(|(_, text)| text.as_str())
    }

    /// Every entry stored under exactly this lowercase key.
    fn exact(&mut self, key: &str) -> Vec<Entry> {
        // The block to read is the last one that starts at or before the key.
        let after = self
            .blocks
            .partition_point(|block| block.first.as_bytes() <= key.as_bytes());
        let Some(text) = after.checked_sub(1).and_then(|index| self.block(index)) else {
            return Vec::new();
        };
        let mut entries: Vec<Entry> = Vec::new();
        let mut inside = false;
        for line in text.lines() {
            let Some((tag, rest)) = line.split_once('\t') else {
                continue;
            };
            if tag == "K" {
                if inside {
                    break;
                }
                inside = rest == key;
                continue;
            }
            if !inside {
                continue;
            }
            match (tag, entries.last_mut()) {
                ("H", _) => {
                    let mut fields = rest.split('\t');
                    entries.push(Entry {
                        headword: fields.next().unwrap_or_default().to_owned(),
                        part: fields.next().unwrap_or_default().to_owned(),
                        ipa: fields.next().unwrap_or_default().to_owned(),
                        ..Entry::default()
                    });
                }
                ("S", Some(entry)) => entry.senses.push(Sense {
                    gloss: rest.to_owned(),
                    example: String::new(),
                }),
                ("E", Some(entry)) => {
                    if let Some(sense) = entry.senses.last_mut() {
                        sense.example = rest.to_owned();
                    }
                }
                ("F", Some(entry)) => entry.lemmas.push(rest.to_owned()),
                _ => {}
            }
        }
        entries
    }

    /// Looks up a word as it appears on the page. `starts_sentence` says the
    /// capital letter may only be there because of where the word sits.
    pub fn lookup(&mut self, selected: &str, starts_sentence: bool) -> Option<Found> {
        let mut word = clean(selected);
        if word.is_empty() {
            return None;
        }
        let mut key = word.to_lowercase();
        let mut entries = Vec::new();
        // `clean` took the last period off "U.S." and "e.g.", which need it.
        if word.contains('.') {
            let dotted = format!("{key}.");
            entries = self.exact(&dotted);
            if !entries.is_empty() {
                word.push('.');
                key = dotted;
            }
        }
        if entries.is_empty() {
            entries = self.exact(&key);
        }
        // "it's" is an entry of its own; "plaintiff's" is not.
        if entries.is_empty()
            && let Some(base) = owner(&word)
        {
            word = base.to_owned();
            key = word.to_lowercase();
            entries = self.exact(&key);
        }
        if entries.is_empty() {
            entries = stems(&key)
                .into_iter()
                .map(|stem| self.exact(&stem))
                .find(|found| !found.is_empty())?;
        }
        // "Polish" in the middle of a sentence means the language; at the
        // start of one it is more likely the verb.
        let preferred = if starts_sentence { &key } else { &word };
        let rank = |entry: &Entry| {
            if minor(entry) {
                3
            } else if &entry.headword == preferred {
                0
            } else if entry.headword == word || entry.headword == key {
                1
            } else {
                2
            }
        };
        entries.sort_by_key(rank);
        let others = entries.split_off(entries.partition_point(|entry| rank(entry) < 2));
        // "ran" only says "simple past of run", so bring in "run" itself,
        // ahead of "RAN" and "Ran".
        let mut lemmas: Vec<String> = Vec::new();
        for lemma in entries.iter().flat_map(|entry| &entry.lemmas) {
            if lemma.to_lowercase() != key && !lemmas.contains(lemma) {
                lemmas.push(lemma.clone());
            }
        }
        if !lemmas.is_empty() {
            entries.truncate(MAX_ENTRIES - 2);
        }
        for lemma in lemmas.into_iter().take(2) {
            let mut base = self.exact(&lemma.to_lowercase());
            base.retain(|entry| entry.lemmas.is_empty());
            // "was" points at "be", not at "BE", the engineering degree.
            if base.iter().any(|entry| entry.headword == lemma) {
                base.retain(|entry| entry.headword == lemma);
            }
            entries.extend(base.into_iter().take(3));
        }
        entries.extend(others);
        entries.truncate(MAX_ENTRIES);
        Some(Found { word, entries })
    }
}

/// The word without the punctuation that touches it on the page.
pub fn clean(selected: &str) -> String {
    let word = selected
        .replace(['\u{2019}', '\u{2018}'], "'")
        .replace('\u{ad}', "");
    word.trim_matches(|c: char| !c.is_alphanumeric()).to_owned()
}

/// "plaintiff's" and "writers'" without the possessive ending.
fn owner(word: &str) -> Option<&str> {
    word.strip_suffix("'s")
        .or_else(|| word.strip_suffix("s'").map(|_| &word[..word.len() - 1]))
}

/// True, but rarely what the reader pressed the word to find out.
fn minor(entry: &Entry) -> bool {
    entry.senses.first().is_some_and(|sense| {
        sense.gloss.starts_with("A surname") || sense.gloss.contains(" given name")
    })
}

/// Guesses at the base word, for the few inflections the dictionary lacks.
fn stems(key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |stem: String| {
        if stem.chars().count() >= 2 && stem != key && !out.contains(&stem) {
            out.push(stem);
        }
    };
    if let Some((first, last)) = key.rsplit_once('-') {
        add(key.replace('-', ""));
        add(last.to_owned());
        add(first.to_owned());
    }
    for (suffix, replacements) in [
        ("ies", &["y"][..]),
        ("es", &["", "e"]),
        ("s", &[""]),
        ("ied", &["y"]),
        ("ed", &["", "e"]),
        ("ing", &["", "e"]),
        ("est", &["", "e"]),
        ("er", &["", "e"]),
        ("ly", &[""]),
    ] {
        let Some(stem) = key.strip_suffix(suffix) else {
            continue;
        };
        for replacement in replacements {
            add(format!("{stem}{replacement}"));
        }
        // "running" and "bigger" double the last letter of "run" and "big".
        let mut letters = stem.chars().rev();
        if let (Some(a), Some(b)) = (letters.next(), letters.next())
            && a == b
        {
            add(stem[..stem.len() - a.len_utf8()].to_owned());
        }
    }
    out
}

/// Lays a lookup out as article blocks, so the reader's own text code draws it.
pub fn blocks(found: Option<&Found>, word: &str) -> Vec<Block> {
    let plain = |text: &str| Span {
        text: text.to_owned(),
        ..Span::default()
    };
    let Some(found) = found else {
        return vec![
            Block::Paragraph(vec![Span {
                bold: true,
                ..plain(word)
            }]),
            Block::Paragraph(vec![plain("No definition found.")]),
        ];
    };
    let mut out = Vec::new();
    for entry in &found.entries {
        let mut heading = vec![Span {
            bold: true,
            ..plain(&entry.headword)
        }];
        if !entry.ipa.is_empty() {
            heading.push(plain(&format!("  {}", entry.ipa)));
        }
        heading.push(Span {
            italic: true,
            ..plain(&format!("  {}", entry.part))
        });
        out.push(Block::Paragraph(heading));
        for (index, sense) in entry.senses.iter().enumerate() {
            let mut spans = vec![plain(&sense.gloss)];
            if !sense.example.is_empty() {
                spans.push(Span {
                    italic: true,
                    ..plain(&format!("  \u{201c}{}\u{201d}", sense.example))
                });
            }
            out.push(if entry.senses.len() == 1 {
                Block::Paragraph(spans)
            } else {
                Block::ListItem {
                    depth: 0,
                    marker: format!("{}.", index + 1),
                    spans,
                }
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Writes the file format the build script writes, one block per group of words.
    fn build(groups: &[&[(&str, &str)]]) -> Dictionary<Cursor<Vec<u8>>> {
        let mut body = Vec::new();
        let mut index = Vec::new();
        for group in groups {
            let text: String = group
                .iter()
                .map(|(key, lines)| format!("K\t{key}\n{lines}\n"))
                .collect();
            let packed = miniz_oxide::deflate::compress_to_vec_zlib(text.as_bytes(), 6);
            index.extend((20 + body.len() as u64).to_le_bytes());
            index.extend((packed.len() as u32).to_le_bytes());
            index.extend((group[0].0.len() as u16).to_le_bytes());
            index.extend(group[0].0.as_bytes());
            body.extend(packed);
        }
        let mut file = MAGIC.to_vec();
        file.extend((groups.len() as u32).to_le_bytes());
        file.extend((20 + body.len() as u64).to_le_bytes());
        file.extend(body);
        file.extend(index);
        Dictionary::new(Cursor::new(file)).unwrap()
    }

    fn sample() -> Dictionary<Cursor<Vec<u8>>> {
        build(&[
            &[
                (
                    "anodyne",
                    "H\tanodyne\tadjective\t/ˈæn.ə.daɪn/\nS\tCapable of soothing pain.\nS\tNoncontentious, bland.\nE\tan anodyne remark\nH\tanodyne\tnoun\t\nS\tA medicine that relieves pain.",
                ),
                (
                    "cat",
                    "H\tcat\tnoun\t/kæt/\nS\tA small domesticated carnivore.",
                ),
                ("cats", "H\tcats\tnoun\t\nS\tplural of cat\nF\tcat"),
            ],
            &[
                (
                    "polish",
                    "H\tpolish\tverb\t\nS\tTo make smooth and shiny.\nH\tPolish\tadjective\t\nS\tOf or from Poland.",
                ),
                ("ran", "H\tran\tverb\t\nS\tsimple past of run\nF\trun"),
                (
                    "run",
                    "H\trun\tverb\t/ɹʌn/\nS\tTo move swiftly on foot.\nH\truns\tnoun\t\nS\tnot a real entry, has a lemma\nF\tx",
                ),
            ],
            &[
                (
                    "well-known",
                    "H\twell-known\tadjective\t\nS\tFamiliar to many.",
                ),
                ("zebra", "H\tzebra\tnoun\t\nS\tA striped horse."),
            ],
        ])
    }

    #[test]
    fn finds_a_word_with_its_senses_and_example() {
        let found = sample().lookup("anodyne,", false).unwrap();
        assert_eq!(found.word, "anodyne");
        assert_eq!(found.entries.len(), 2);
        assert_eq!(found.entries[0].part, "adjective");
        assert_eq!(found.entries[0].ipa, "/ˈæn.ə.daɪn/");
        assert_eq!(found.entries[0].senses[1].example, "an anodyne remark");
        assert_eq!(
            found.entries[1].senses[0].gloss,
            "A medicine that relieves pain."
        );
    }

    #[test]
    fn looks_in_the_right_block_at_every_boundary() {
        let mut dictionary = sample();
        for word in ["anodyne", "cats", "polish", "run", "well-known", "zebra"] {
            assert!(dictionary.lookup(word, false).is_some(), "{word}");
        }
        for word in ["aardvark", "dog", "quux", "zzz", "", "—", "123"] {
            assert!(dictionary.lookup(word, false).is_none(), "{word}");
        }
    }

    #[test]
    fn a_form_brings_its_base_word_along() {
        let mut dictionary = sample();
        let found = dictionary.lookup("ran", false).unwrap();
        assert_eq!(found.entries[0].senses[0].gloss, "simple past of run");
        assert_eq!(found.entries[1].headword, "run");
        // Only real entries of the base word are added, not its other forms.
        assert_eq!(found.entries.len(), 2);
        let found = dictionary.lookup("Cats", true).unwrap();
        assert_eq!(
            found.entries[1].senses[0].gloss,
            "A small domesticated carnivore."
        );
    }

    #[test]
    fn punctuation_possessives_and_missing_inflections_are_handled() {
        let mut dictionary = sample();
        assert_eq!(
            dictionary
                .lookup("\u{201c}zebra\u{2019}s", false)
                .unwrap()
                .entries[0]
                .headword,
            "zebra"
        );
        assert_eq!(
            dictionary.lookup("zebras'", false).unwrap().entries[0].headword,
            "zebra"
        );
        assert_eq!(
            dictionary.lookup("zebras", false).unwrap().entries[0].headword,
            "zebra"
        );
        assert_eq!(
            dictionary.lookup("running", false).unwrap().entries[0].headword,
            "run"
        );
        assert_eq!(
            dictionary.lookup("polished", false).unwrap().entries[0].headword,
            "polish"
        );
        // A word hyphenated only by a line break still resolves.
        assert_eq!(
            dictionary.lookup("ze-bra", false).unwrap().entries[0].headword,
            "zebra"
        );
        assert_eq!(
            dictionary.lookup("well-known", false).unwrap().entries[0].part,
            "adjective"
        );
    }

    #[test]
    fn capitals_choose_between_same_spelled_words() {
        let mut dictionary = sample();
        let headword = |dictionary: &mut Dictionary<_>, word: &str, starts: bool| {
            dictionary.lookup(word, starts).unwrap().entries[0]
                .headword
                .clone()
        };
        assert_eq!(headword(&mut dictionary, "polish", false), "polish");
        assert_eq!(headword(&mut dictionary, "Polish", false), "Polish");
        assert_eq!(headword(&mut dictionary, "Polish", true), "polish");
    }

    #[test]
    fn a_damaged_file_is_refused_not_trusted() {
        assert!(Dictionary::new(Cursor::new(b"not a dictionary at all".to_vec())).is_err());
        let mut file = MAGIC.to_vec();
        file.extend(5u32.to_le_bytes());
        file.extend(20u64.to_le_bytes());
        assert!(Dictionary::new(Cursor::new(file)).is_err());
    }

    #[test]
    fn a_lookup_becomes_readable_blocks() {
        let found = sample().lookup("anodyne", false);
        let blocks = blocks(found.as_ref(), "anodyne");
        assert!(matches!(&blocks[0], Block::Paragraph(spans) if spans[0].bold && spans[2].italic));
        assert!(matches!(&blocks[1], Block::ListItem { marker, .. } if marker == "1."));
        assert!(matches!(&blocks[3], Block::Paragraph(_)));
        assert!(matches!(&blocks[4], Block::Paragraph(spans) if spans.len() == 1));
        assert_eq!(super::blocks(None, "quux").len(), 2);
    }

    #[test]
    fn real_words_come_before_the_trivia_that_shares_their_spelling() {
        let mut dictionary = build(&[&[
            (
                "be",
                "H\tbe\tverb\t\nS\tTo exist.\nH\tBE\tnoun\t\nS\tInitialism of Bachelor of Engineering.",
            ),
            ("e.g.", "H\te.g.\tadverb\t\nS\tFor example."),
            ("it", "H\tit\tpronoun\t\nS\tThe thing spoken of."),
            ("it's", "H\tit's\tcontraction\t\nS\tContraction of it + is."),
            (
                "kindle",
                "H\tKindle\tproper noun\t\nS\tA surname.\nH\tkindle\tverb\t\nS\tTo start a fire.",
            ),
            (
                "plaintiff",
                "H\tplaintiff\tnoun\t\nS\tA party bringing a suit.",
            ),
            (
                "was",
                "H\twas\tverb\t\nS\tsimple past of be\nF\tbe\nH\tWas\tproper noun\t\nS\tA surname.",
            ),
        ]]);
        let mut heads = |word: &str| -> Vec<String> {
            let found = dictionary.lookup(word, false).unwrap();
            let mut heads = vec![found.word];
            heads.extend(found.entries.into_iter().map(|entry| entry.headword));
            heads
        };
        // A contraction keeps its ending; a possessive loses it.
        assert_eq!(heads("it\u{2019}s"), ["it's", "it's"]);
        assert_eq!(heads("plaintiff\u{2019}s,"), ["plaintiff", "plaintiff"]);
        assert_eq!(heads("plaintiffs\u{2019}"), ["plaintiffs", "plaintiff"]);
        // The sentence's full stop is cut off, but an abbreviation needs its last period.
        assert_eq!(heads("(e.g.,"), ["e.g.", "e.g."]);
        // The base word follows the form, ahead of other capitalizations of either.
        assert_eq!(heads("was"), ["was", "was", "be", "Was"]);
        // A capital letter does not put a surname above the ordinary word.
        assert_eq!(heads("Kindle"), ["Kindle", "kindle", "Kindle"]);
    }
}
