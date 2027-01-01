// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Files: which kind of text they are, and their lines
use crate::basic::{self, Words};
use crate::petscii::{Kind, convert};

/// Whether a BASIC program is a text in its file
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Listing {
    /// Tokens, as BASIC saves it
    #[default]
    No,
    /// print "Hello"
    Small,
    /// PRINT "Hello"; the editor has small letters, as BASIC means them
    Capitals,
}
pub const LISTINGS: [Listing; 3] = [Listing::No, Listing::Small, Listing::Capitals];

pub struct Loaded {
    pub kind: Kind,
    pub listing: Listing,
    pub lines: Vec<Vec<u8>>,
    /// Lines end with CR LF, as on Windows
    pub crlf: bool,
    pub words: Option<Words>,
    /// Bytes behind a BASIC program, which aren't in `lines`
    pub rest: usize,
}

pub fn ends_with(name: &str, ending: &str) -> bool {
    name.len() >= ending.len() && name.as_bytes()[name.len() - ending.len()..].eq_ignore_ascii_case(ending.as_bytes())
}
/// A program, or its listing as a text
fn is_bas(name: &str) -> bool {
    ends_with(name.split(',').next().unwrap_or(name), ".bas")
}
/// The part of a listing's line in front of REM; the strings in it are left out
fn swap_case(line: &mut [u8]) {
    let mut in_text = false;
    for i in 0..line.len() {
        if !in_text && line[i..].len() >= 3 && line[i..i + 3].eq_ignore_ascii_case(b"rem") && (i == 0 || !line[i - 1].is_ascii_alphabetic()) {
            line[i..i + 3].iter_mut().for_each(|c| *c ^= 0x20);
            return;
        }
        match line[i] {
            b'"' => in_text = !in_text,
            c if !in_text && c.is_ascii_alphabetic() => line[i] ^= 0x20,
            _ => {}
        }
    }
}
/// Whether most letters outside of strings are capitals
fn has_capitals(lines: &[Vec<u8>]) -> bool {
    let outside = lines.iter().flat_map(|l| l.split(|c| *c == b'"').step_by(2)).flatten();
    outside.fold(0, |n, c| n + c.is_ascii_uppercase() as i32 - c.is_ascii_lowercase() as i32) > 0
}

/// For a new file
pub fn kind_of_name(name: &str) -> Kind {
    match () {
        _ if ends_with(name, ".prg") || is_bas(name) => Kind::Basic,
        _ if ends_with(name, ".seq") => Kind::Petscii,
        _ => Kind::Ascii,
    }
}

pub fn load(file: &[u8], name: &str) -> Result<Loaded, &'static str> {
    // (On disks, programs seldom have an ending)
    if ends_with(name, ".prg") || [basic::BASIC_65, basic::BASIC_2].iter().any(|a| file.starts_with(&a.to_le_bytes())) {
        return basic::list(file).map(|(lines, words, rest)| Loaded { kind: Kind::Basic, listing: Listing::No, lines, crlf: false, words: Some(words), rest });
    }
    // PETSCII's lines end with CR alone
    let (cr, lf) = (file.contains(&13), file.contains(&10));
    let kind = if cr && !lf || !lf && ends_with(name, ".seq") { Kind::Petscii } else { Kind::Ascii };
    let end = end_of_line(kind);
    let mut lines: Vec<Vec<u8>> = file.split(|&c| c == end).map(<[u8]>::to_vec).collect();
    let crlf = kind == Kind::Ascii && lines.len() > 1 && lines[..lines.len() - 1].iter().all(|l| l.last() == Some(&13));
    if crlf {
        let count = lines.len() - 1;
        lines[..count].iter_mut().for_each(|l| l.truncate(l.len() - 1));
    }
    if kind == Kind::Ascii && is_bas(name) {
        let listing = if has_capitals(&lines) { Listing::Capitals } else { Listing::Small };
        if listing == Listing::Capitals {
            lines.iter_mut().for_each(|l| swap_case(l));
        }
        // An empty file is a new program
        let listing = if file.is_empty() { Listing::No } else { listing };
        return Ok(Loaded { kind: Kind::Basic, listing, lines, crlf, words: None, rest: 0 });
    }
    Ok(Loaded { kind, listing: Listing::No, lines, crlf, words: None, rest: 0 })
}

pub fn end_of_line(kind: Kind) -> u8 {
    if kind == Kind::Petscii { 13 } else { 10 }
}

/// The file for a text; the last line has no end, so an empty one there makes the usual end
pub fn save(lines: &[Vec<u8>], kind: Kind, crlf: bool, words: &Words, listing: Listing) -> Result<Vec<u8>, (usize, String)> {
    if kind == Kind::Basic && listing == Listing::No {
        return words.tokenize(lines);
    }
    let end: &[u8] = if crlf { b"\r\n" } else if kind == Kind::Petscii { b"\r" } else { b"\n" };
    if listing == Listing::Capitals {
        let mut lines = lines.to_vec();
        lines.iter_mut().for_each(|l| swap_case(l));
        return Ok(lines.join(end));
    }
    Ok(lines.join(end))
}

pub fn change_kind(lines: &[Vec<u8>], from: Kind, to: Kind) -> Vec<Vec<u8>> {
    lines.iter().map(|l| l.iter().map(|&b| convert(b, from, to)).collect()).collect()
}

/// What BASIC types to run a program; `path` begins with the unit. Or why it can't
pub fn run_line(path: &str) -> Result<Vec<u8>, &'static str> {
    let (unit, name) = path.split_once(':').ok_or("The name has no drive.")?;
    let name = name.split(',').next().unwrap_or(name);
    let on_card = unit == "12" || unit == "13";
    let name = if on_card { name } else { name.trim_start_matches('/') };
    if !on_card && name.contains('/') {
        return Err("BASIC runs programs of this drive only from its current folder.");
    }
    if name.contains('"') || !name.is_ascii() {
        return Err("BASIC can't type this name.");
    }
    let mut line = b"RUN\"".to_vec();
    // On the card, capitals are the same as small letters; on disks they aren't
    line.extend(name.bytes().map(|c| match c {
        b'a'..=b'z' => c - 0x20,
        b'A'..=b'Z' if !on_card => c + 0x80,
        b'_' => 0xa4,
        _ => c,
    }));
    line.extend(format!("\",U{}\r", if on_card { "13" } else { unit }).bytes());
    Ok(line)
}
