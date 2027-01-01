// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! What the commands share: names with drives, folders, patterns, options, and files that are given up when something fails.
//!
//! Without a drive in front, a name is on BASIC's default unit (SET DEF); /NAME is always the SD card. 8:NAME is on a disk.
pub mod copy;
#[cfg(all(target_os = "mega65", not(mos32_sim)))]
pub mod drives;
pub mod flash;
pub mod machine;

use std::io::{self, ErrorKind};

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub size: u32,
    pub is_folder: bool,
    pub is_read_only: bool,
    /// Of a file on a disk: b'P' (PRG), b'S', b'U', b'L' (REL), b'D' (DEL), b'C'; 0 on the card
    pub kind: u8,
}

/// The drive that is typed in front of a name, and the rest
pub fn split_unit(path: &str) -> (Option<u8>, &str) {
    match path.split_once(':') {
        Some((unit, rest)) if !unit.is_empty() && unit.bytes().all(|c| c.is_ascii_digit()) => (Some(unit.parse().unwrap_or(255)), rest),
        _ => (None, path),
    }
}

/// The unit of a name: 13 is the card
pub fn unit_of(path: &str) -> u8 {
    match split_unit(path) {
        (Some(12), _) => CARD,
        (Some(unit), _) => unit,
        (None, p) if p.starts_with('/') => CARD,
        _ => machine::default_unit(),
    }
}
pub const CARD: u8 = 13;
pub fn is_card(path: &str) -> bool {
    unit_of(path) == CARD
}

/// The name for the file system; the one that is shown is as the user typed it.
pub fn real(path: &str) -> String {
    let (_, rest) = split_unit(path);
    let rest = if rest == "." { "" } else { rest };
    if cfg!(not(target_os = "mega65")) {
        return if rest.is_empty() { ".".into() } else { rest.into() };
    }
    let unit = unit_of(path);
    // A disk has no folders in its names; 8:/NAME is a file in its first folder, where it must be then (`check_disk`)
    format!("{unit}:{}", if unit == CARD { rest } else { rest.trim_start_matches('/') })
}

fn check_disk(path: &str) -> io::Result<()> {
    let (_, rest) = split_unit(path);
    if is_card(path) || !rest.contains('/') {
        return Ok(());
    }
    if rest.trim_start_matches('/').contains('/') {
        return Err(io::Error::other("no folders in the names of a disk (!cd 8:FOLDER goes into one)"));
    }
    if machine::in_folder(unit_of(path)) {
        return Err(io::Error::other("the drive is in a folder (!cd 8:/ goes up)"));
    }
    Ok(())
}

/// The part behind the last / or :
pub fn file_name(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    &path[path.rfind(['/', ':']).map_or(0, |i| i + 1)..]
}
pub fn join(folder: &str, name: &str) -> String {
    format!("{folder}{}{name}", if folder.is_empty() || folder.ends_with(['/', ':']) { "" } else { "/" })
}
/// Only a drive, or its first folder: "8:", "13:/", "/"
pub fn is_top(path: &str) -> bool {
    let (unit, rest) = split_unit(path);
    (unit.is_some() && rest.is_empty() && unit_of(path) != CARD) || (!rest.is_empty() && rest.trim_matches('/').is_empty())
}

pub fn list(folder: &str) -> io::Result<Vec<Entry>> {
    check_disk(folder)?;
    machine::list(&real(folder))
}

/// A file or folder. On a disk its directory is searched, as only that knows the type.
pub fn info(path: &str) -> io::Result<Entry> {
    check_disk(path)?;
    let folder = |name: &str| Entry { name: name.into(), size: 0, is_folder: true, is_read_only: false, kind: 0 };
    let (_, rest) = split_unit(path);
    if is_top(path) || rest.is_empty() || rest == "." {
        return Ok(folder(""));
    }
    if is_card(path) {
        let name = real(path);
        let m = std::fs::metadata(name.strip_suffix('/').unwrap_or(&name))?;
        if path.ends_with('/') && !m.is_dir() {
            return Err(io::Error::other("not a folder"));
        }
        return Ok(Entry { name: file_name(path).into(), size: if m.is_dir() { 0 } else { m.len() as u32 }, is_folder: m.is_dir(), is_read_only: m.permissions().readonly(), kind: 0 });
    }
    let name = plain(rest.trim_start_matches('/'));
    let mut all = list(&format!("{}:", unit_of(path)))?;
    // A character that has no letter here is a ? in the name, and to the disk that is any character
    all.retain(|e| if name.contains('?') { matches(name.as_bytes(), e.name.as_bytes()) } else { e.name == name });
    if all.len() > 1 && name.contains('?') {
        return Err(io::Error::other("its name has characters that can't be typed, and others are like it"));
    }
    all.into_iter().next().ok_or(ErrorKind::NotFound.into())
}

/// Without a disk's file type at the end: "GAME,P"
pub fn plain(name: &str) -> &str {
    match name.as_bytes() {
        [_, .., b',', t] if b"psulPSUL".contains(t) => &name[..name.len() - 2],
        _ => name,
    }
}

pub fn reason(e: &io::Error) -> String {
    match e.kind() {
        ErrorKind::NotFound => "no such file or folder".into(),
        ErrorKind::AlreadyExists => "it exists already".into(),
        _ => e.to_string().split(" (os error").next().unwrap_or_default().into(),
    }
}

/// * is any text, ? any character; upper and lower case are the same, as on the card
pub fn matches(pattern: &[u8], name: &[u8]) -> bool {
    match (pattern.split_first(), name.split_first()) {
        (None, None) => true,
        (Some((b'*', rest)), _) => (0..=name.len()).any(|i| matches(rest, &name[i..])),
        (Some((p, pattern)), Some((n, name))) => (*p == b'?' || p.eq_ignore_ascii_case(n)) && matches(pattern, name),
        _ => false,
    }
}

/// A file or folder that the user named
pub struct Named {
    pub path: String,
    pub entry: Entry,
    /// With * or ?
    pub by_pattern: bool,
}

/// All files that the arguments stand for; there is no shell that would replace patterns. The second value: an error was shown.
pub fn expand(tool: &str, paths: &[String]) -> (Vec<Named>, bool) {
    let (mut all, mut failed) = (Vec::new(), false);
    let mut fail = |path: &str, e: &io::Error| {
        println!("{tool}: {path}: {}", reason(e));
        failed = true;
    };
    for path in paths {
        let name = file_name(path);
        let folder = &path[..path.len() - name.len()];
        if !name.contains(['*', '?']) || path.ends_with('/') {
            match info(path) {
                Ok(entry) => all.push(Named { path: path.clone(), entry, by_pattern: false }),
                Err(e) => fail(path, &e),
            }
            continue;
        }
        match list(folder) {
            Err(e) => fail(path, &e),
            Ok(mut found) => {
                found.retain(|e| matches(plain(name).as_bytes(), e.name.as_bytes()) && (name.starts_with('.') || !e.name.starts_with('.')));
                found.sort_by_cached_key(|e| e.name.to_lowercase());
                if found.is_empty() {
                    fail(path, &ErrorKind::NotFound.into());
                }
                let names: Vec<String> = found.iter().map(|e| e.name.clone()).collect();
                for entry in found {
                    let path = format!("{folder}{}", entry.name);
                    // On a disk, a ? in a name stands for a character without a letter here, and the drive takes it as a pattern
                    if entry.name.contains(['*', '?']) && names.iter().filter(|n| matches(entry.name.as_bytes(), n.as_bytes())).count() > 1 {
                        fail(&path, &io::Error::other("its name has characters that can't be typed, and others are like it"));
                    } else {
                        all.push(Named { path, entry, by_pattern: true });
                    }
                }
            }
        }
    }
    (all, failed)
}

/// The place on the card for comparing: from the root, without . and .., small letters. None: on a disk.
pub fn place(path: &str) -> Option<String> {
    if !is_card(path) {
        return None;
    }
    let (_, rest) = split_unit(path);
    let whole = if rest.starts_with('/') { rest.into() } else { format!("{}/{rest}", machine::current_folder()) };
    let mut parts: Vec<&str> = Vec::new();
    for p in whole.split('/') {
        match p {
            "" | "." => {}
            ".." => drop(parts.pop()),
            p => parts.push(p),
        }
    }
    Some(parts.iter().map(|p| format!("/{}", p.to_ascii_lowercase())).collect())
}
/// Whether `path` is `folder` or somewhere in it (both from `place`)
pub fn is_in(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// For rm: why it must not delete this, whatever the options are
pub fn undeletable(n: &Named, recursive: bool) -> Option<&'static str> {
    let here = place(&format!("{CARD}:")).unwrap_or_default();
    let place = place(&n.path);
    Some(if is_top(&n.path) || matches!(file_name(&n.path), "" | "." | "..") || place.as_ref().is_some_and(|p| p.is_empty()) {
        "this can't be deleted"
    } else if !n.entry.is_folder {
        return None;
    } else if !recursive {
        "this is a folder (-r deletes folders)"
    } else if !is_card(&n.path) {
        "folders of a disk can't be deleted"
    } else if place.is_some_and(|p| is_in(&here, &p)) {
        "the current folder is in it"
    } else {
        return None;
    })
}

/// The options that were given, as letters, and the other arguments
pub struct Arguments {
    pub options: String,
    pub names: Vec<String>,
}
impl Arguments {
    pub fn has(&self, option: char) -> bool {
        self.options.contains(option)
    }
}

/// `known`: "r=recursive v=verbose". --help and mistakes end the program.
pub fn arguments(tool: &str, known: &str, help: &str) -> Arguments {
    match parse(std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()), known) {
        Ok(Some(a)) => a,
        Ok(None) => {
            println!("{help}");
            std::process::exit(0)
        }
        Err(e) => {
            println!("{tool}: {e}\nTry '{tool} --help'");
            std::process::exit(2)
        }
    }
}
fn parse(all: impl Iterator<Item = String>, known: &str) -> Result<Option<Arguments>, String> {
    let mut a = Arguments { options: String::new(), names: Vec::new() };
    let known = || known.split(' ').filter_map(|k| k.split_once('='));
    let mut ended = false;
    for word in all {
        match word.strip_prefix('-').filter(|w| !w.is_empty() && !ended) {
            None => a.names.push(word),
            Some("-") => ended = true,
            Some("-help") => return Ok(None),
            Some(w) => {
                if let Some(w) = w.strip_prefix('-') {
                    let (letter, _) = known().find(|k| k.1 == w).ok_or(format!("unknown option '{word}'"))?;
                    a.options += letter;
                } else {
                    for c in w.chars() {
                        if !known().any(|k| k.0.starts_with(c)) {
                            return Err(format!("unknown option '-{c}'"));
                        }
                        a.options.push(c);
                    }
                }
            }
        }
    }
    Ok(Some(a))
}

/// 131072 KB: "128M", as `ls -h` has it
pub fn kilobytes(k: u32) -> String {
    let (n, unit) = if k < 1024 { return format!("{k}K") } else if k < 1 << 20 { (k, "M") } else { (k >> 10, "G") };
    let tenths = (n * 10).div_ceil(1024);
    if tenths < 100 { format!("{}.{}{unit}", tenths / 10, tenths % 10) } else { format!("{}{unit}", n.div_ceil(1024)) }
}

#[cfg(test)]
mod tests;
