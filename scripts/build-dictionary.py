#!/usr/bin/env python3
"""Build kstack's offline dictionary from a Wiktionary extract.

Input is the English JSONL file from https://kaikki.org/dictionary/English/
(one JSON object per word and part of speech, gzip or plain). Output is one
file kstack reads with binary search:

    header   "KDICT" 1 0 0, block count (u32), index offset (u64), little endian
    blocks   zlib-compressed text, entries sorted by key
    index    per block: offset (u64), length (u32), first key length (u16), first key

Inside a block each line starts with a tag and a tab:

    K  key                       lowercased word; starts a group of entries
    H  headword, part, ipa       starts one entry
    S  gloss                     one sense
    E  example                   example for the sense above
    F  lemma                     this entry is a form or variant of `lemma`

Wiktionary text is CC BY-SA 4.0, so the reader names it as the source.
"""

import argparse
import gzip
import json
import re
import struct
import sys
import zlib

BLOCK = 48 * 1024
MAX_ENTRIES = 8
MAX_SENSES = 5
PARTS = {
    "noun": "noun", "verb": "verb", "adj": "adjective", "adv": "adverb", "name": "proper noun",
    "pron": "pronoun", "prep": "preposition", "conj": "conjunction", "intj": "interjection",
    "det": "determiner", "num": "numeral", "abbrev": "abbreviation", "prefix": "prefix",
    "suffix": "suffix", "particle": "particle", "article": "article", "contraction": "contraction",
    "postp": "postposition", "adv_phrase": "adverb", "interfix": "interfix",
}
FADED = {"obsolete", "archaic", "rare", "dated", "nonstandard", "misspelling"}
SPACE = re.compile(r"\s+")
OLD = re.compile(r"^(\([^)]*\) )?(Early Modern|Obsolete|Archaic|Dated|Nonstandard|Misspelling|Eye dialect) ")
# Entries that are true but rarely what a reader wants: "A surname.", the
# letter of the alphabet, a different capitalization of the same word.
MINOR = re.compile(
    r"^(\([^)]*\) )?(An? ([\w-]+ )*(surname|given name)|The name of the Latin[- ]script letter"
    r"|The \w+ (numeral symbol|letter) of|Alternative letter-case form of)"
)


def tidy(text):
    return SPACE.sub(" ", text).strip()


def key_of(word):
    return word.replace("’", "'").lower()


def pronunciation(sounds):
    spoken = [sound for sound in sounds if sound.get("ipa", "").startswith("/")]
    for sound in spoken:
        if {"General-American", "US"} & set(sound.get("tags", [])):
            return sound["ipa"]
    return spoken[0]["ipa"] if spoken else ""


def entry_lines(item):
    """The stored lines for one word and part of speech, or None to leave it out."""
    word = item.get("word", "")
    part = PARTS.get(item.get("pos", ""))
    if not part or not word or len(word) > 40 or SPACE.search(word) or not any(c.isalpha() for c in word):
        return None
    senses = []
    for sense in item.get("senses", []):
        glosses = sense.get("raw_glosses") or sense.get("glosses") or []
        if not glosses or "no-gloss" in sense.get("tags", []):
            continue
        gloss = tidy(glosses[-1])
        if not gloss:
            continue
        example = ""
        for sample in sense.get("examples", []):
            text = tidy(sample.get("text", ""))
            if sample.get("type") == "example" and 0 < len(text) <= 140:
                example = text
                break
        faded = bool(FADED & set(sense.get("tags", []))) or bool(OLD.match(gloss))
        # "don't" is an archaic contraction of "done it"; nobody pressing it wants "done".
        targets = [] if faded else sense.get("form_of", []) + sense.get("alt_of", [])
        targets = [tidy(target.get("word", "")) for target in targets]
        senses.append((faded, gloss, example, [target for target in targets if target and not SPACE.search(target)]))
    if not senses:
        return None
    # Current meanings first; Wiktionary often lists an obsolete sense at the top.
    senses.sort(key=lambda sense: sense[0])
    senses = senses[:MAX_SENSES]
    lines = [f"H\t{word}\t{part}\t{tidy(pronunciation(item.get('sounds', [])))}"]
    lemmas = []
    for _, gloss, example, targets in senses:
        lines.append(f"S\t{gloss}")
        if example:
            lines.append(f"E\t{example}")
        for target in targets:
            if target not in lemmas and key_of(target) != key_of(word):
                lemmas.append(target)
    lines.extend(f"F\t{lemma}" for lemma in lemmas[:2])
    return word, bool(MINOR.match(senses[0][1])), "\n".join(lines)


def choose(entries):
    """Picks the entries to keep for one key, in the order to show them.

    A key covers every capitalization of a word: "ran", "RAN" and "Ran" share
    one. Each of those gets a turn before any gets a second, so a long list of
    surnames can't crowd out "simple past of run". Within one capitalization
    the order is Wiktionary's, with the minor entries last.
    """
    turns = {}
    ranked = []
    spellings = []
    for position, (word, minor, lines) in enumerate(entries):
        if word not in spellings:
            spellings.append(word)
        turn = turns.get((word, minor), 0)
        turns[(word, minor)] = turn + 1
        ranked.append((minor, turn, position, word, lines))
    # Lowercase first, then the rest as Wiktionary has them.
    spellings.sort(key=lambda word: word != word.lower())
    ranked.sort(key=lambda entry: (entry[0], entry[1], spellings.index(entry[3]), entry[2]))
    return [lines for *_, lines in ranked[:MAX_ENTRIES]]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("source", help="kaikki.org English JSONL, .gz or plain")
    parser.add_argument("output", help="where to write the dictionary, e.g. out/dictionary.kdict")
    args = parser.parse_args()

    opener = gzip.open if args.source.endswith(".gz") else open
    words = {}
    with opener(args.source, "rt", encoding="utf-8") as source:
        for count, line in enumerate(source, 1):
            item = json.loads(line)
            if item.get("lang_code") != "en":
                continue
            made = entry_lines(item)
            if made:
                words.setdefault(key_of(item["word"]), []).append(made)
            if count % 200000 == 0:
                print(f"{count:,} lines, {len(words):,} words", file=sys.stderr)

    blocks = []
    current = []
    size = 0
    first = None
    for key in sorted(words, key=lambda key: key.encode()):
        text = f"K\t{key}\n" + "\n".join(choose(words[key])) + "\n"
        if first is None:
            first = key
        current.append(text)
        size += len(text)
        if size >= BLOCK:
            blocks.append((first, zlib.compress("".join(current).encode(), 9)))
            current, size, first = [], 0, None
    if current:
        blocks.append((first, zlib.compress("".join(current).encode(), 9)))

    with open(args.output, "wb") as out:
        header = 20
        offset = header + sum(len(data) for _, data in blocks)
        out.write(b"KDICT\x01\x00\x00" + struct.pack("<IQ", len(blocks), offset))
        position = header
        index = bytearray()
        for key, data in blocks:
            out.write(data)
            raw = key.encode()
            index += struct.pack("<QIH", position, len(data), len(raw)) + raw
            position += len(data)
        out.write(index)
    print(f"{len(words):,} words in {len(blocks):,} blocks, {position + len(index):,} bytes", file=sys.stderr)


if __name__ == "__main__":
    main()
