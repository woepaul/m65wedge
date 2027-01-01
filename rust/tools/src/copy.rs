// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Copying files and folders, for cp and mv; also between the card and disks, whose names have a type and 16 characters
use crate::machine::{self, Output};
use crate::*;
use std::fs::{self, File};
use std::io::{self, Read};

#[derive(Clone, Copy, Default)]
pub struct Options {
    pub recursive: bool,
    /// Leave files that exist
    pub keep: bool,
    /// Also over write-protected ones
    pub force: bool,
    pub verbose: bool,
}

pub enum Failure {
    /// RUN/STOP: nothing more is done
    Stopped,
    Error(String),
}
impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Failure {
        if e.kind() == io::ErrorKind::Interrupted { Failure::Stopped } else { Failure::Error(reason(&e)) }
    }
}
fn error<T>(text: impl Into<String>) -> Result<T, Failure> {
    Err(Failure::Error(text.into()))
}

const TYPES: [(&str, u8); 3] = [(".prg", b'P'), (".seq", b'S'), (".usr", b'U')];

/// The name that a file gets in another folder: "game" (PRG) on a disk is game.prg on the card, and the other way round "game,p"
pub fn target_name(from: &str, entry: &Entry, to: &str) -> Result<String, String> {
    let name = if entry.name.is_empty() { file_name(from) } else { &entry.name };
    let lower = name.to_ascii_lowercase();
    if is_card(to) {
        if is_card(from) {
            return Ok(name.into());
        }
        let mut new: String = name.chars().map(|c| if "\"*/:<>?\\|".contains(c) || !(' '..='~').contains(&c) { '_' } else { c }).collect();
        if new.ends_with([' ', '.']) {
            new.pop();
            new.push('_');
        }
        if let Some((ending, _)) = TYPES.iter().find(|t| t.1 == entry.kind && !lower.ends_with(t.0)) {
            new += ending;
        }
        return Ok(new);
    }
    if entry.kind != 0 {
        return Ok(format!("{name},{}", entry.kind.to_ascii_lowercase() as char));
    }
    let (mut new, mut kind) = (name, 's');
    if let Some((_, k)) = TYPES.iter().find(|t| lower.ends_with(t.0) && lower.len() > 4) {
        (new, kind) = (&name[..name.len() - 4], k.to_ascii_lowercase() as char);
    }
    if new.chars().count() > 16 {
        return Err("longer than the 16 characters of a disk's names (cp NAME 8:SHORTER gives it another)".into());
    }
    // GAME.PRG becomes letters without SHIFT, which is how BASIC types GAME
    let new = if new.bytes().any(|c| c.is_ascii_lowercase()) { new.to_string() } else { new.to_ascii_lowercase() };
    Ok(format!("{},{kind}", new.replace(['*', '?', ':', ',', '=', '"', '@'], "-")))
}

/// Behind a name for a disk that the user gave: the type, if there is none
fn with_type(from: &str, entry: &Entry, to: &str) -> String {
    if is_card(to) || plain(to) != to {
        return to.into();
    }
    let lower = file_name(from).to_ascii_lowercase();
    let kind = if entry.kind != 0 { entry.kind } else { TYPES.iter().find(|t| lower.ends_with(t.0)).map_or(b'S', |t| t.1) };
    format!("{to},{}", kind.to_ascii_lowercase() as char)
}

/// The bytes. If it fails or is stopped, `to` is as it was before (not on a real drive: the old file is gone, and the part that was written is deleted).
pub fn copy_bytes(from: &str, to: &str) -> Result<u32, Failure> {
    let mut input = File::open(real(from))?;
    let mut output = Output::create(&real(to))?;
    let mut buffer = vec![0; 16384];
    let mut all = 0;
    let done = loop {
        if machine::stopped() {
            break Err(Failure::Stopped);
        }
        let n = match input.read(&mut buffer) {
            Ok(0) => break Ok(all),
            Ok(n) => n,
            Err(e) => break Err(e.into()),
        };
        if let Err(e) = output.write(&buffer[..n]) {
            break Err(e.into());
        }
        all += n as u32;
    };
    let (failed, is_partial) = match done {
        // A drive reports a full disk here, too; the file is closed then, and incomplete
        Ok(_) => match output.finish() {
            Ok(()) => return done,
            Err(e) => (e.into(), is_real_drive(to)),
        },
        Err(e) => (e, output.abandon()),
    };
    // The ROM's DOS doesn't delete a file that wasn't closed as it should be.
    if is_partial && fs::remove_file(real(plain(to))).is_err() {
        println!("{to} is incomplete; COLLECT U{} removes it", unit_of(to));
    }
    Err(failed)
}

/// Not the card and not an image, where our own code writes
fn is_real_drive(path: &str) -> bool {
    #[cfg(all(target_os = "mega65", not(mos32_sim)))]
    return !is_card(path) && !drives::kind(unit_of(path)).0.ends_with("image");
    #[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
    {
        let _ = path;
        false
    }
}

/// One file; `to` is its new name
pub fn copy_file(from: &str, entry: &Entry, to: &str, o: Options) -> Result<(), Failure> {
    match entry.kind {
        b'L' => return error("relative files (REL) can't be copied"),
        b'D' | b'C' => return error("this isn't a file with a content (DEL or CBM)"),
        _ => {}
    }
    let to = with_type(from, entry, to);
    match info(&to) {
        Ok(old) => {
            if old.is_folder {
                return error(format!("{to} is a folder"));
            }
            if place(from).is_some_and(|p| Some(p) == place(&to)) || (!is_card(&to) && unit_of(from) == unit_of(&to) && entry.name == old.name) {
                return error("this is the same file");
            }
            if o.keep {
                return Ok(());
            }
            if old.is_read_only && !o.force {
                return error(format!("{to} is write-protected (-f replaces it)"));
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return error(format!("{to}: {}", reason(&e))),
    }
    // (Before it starts: on the MEGA65 it can take a while)
    if o.verbose {
        println!("{from} -> {to}");
    }
    copy_bytes(from, &to).map(drop)
}

/// A folder with all in it, as `to`. Files that can't be copied are named and left out; false then.
fn copy_folder(tool: &str, from: &str, to: &str, o: Options) -> Result<bool, Failure> {
    let made = match info(to) {
        Ok(e) if e.is_folder => Ok(()),
        Ok(_) => return error(format!("{to} is a file")),
        Err(_) => fs::create_dir(real(to)),
    };
    if let Err(e) = made {
        return error(format!("{to}: {}", reason(&e)));
    }
    let mut good = true;
    for entry in list(from)? {
        if machine::stopped() {
            return Err(Failure::Stopped);
        }
        let path = join(from, &entry.name);
        let done = match target_name(from, &entry, to) {
            Err(e) => Err(Failure::Error(e)),
            Ok(name) if entry.is_folder => copy_folder(tool, &path, &join(to, &name), o).map(|g| good &= g),
            Ok(name) => copy_file(&path, &entry, &join(to, &name), o),
        };
        match done {
            Ok(()) => {}
            Err(Failure::Stopped) => return Err(Failure::Stopped),
            Err(Failure::Error(e)) => {
                println!("{tool}: {path}: {e}");
                good = false;
            }
        }
    }
    Ok(good)
}

/// Where a file or folder goes: into the folder `to`, or to that name
pub fn target(from: &Named, to: &str, to_is_folder: bool) -> Result<String, String> {
    if !to_is_folder {
        return Ok(to.into());
    }
    // The content of . and of a whole drive, not a folder with its name
    if from.entry.is_folder && matches!(file_name(&from.path), "" | "." | "..") {
        return Ok(to.into());
    }
    Ok(join(to, &target_name(&from.path, &from.entry, to)?))
}

/// Anything, to its new name. False: something in a folder couldn't be copied (it was shown).
pub fn copy(tool: &str, from: &Named, to: &str, o: Options) -> Result<bool, Failure> {
    if !from.entry.is_folder {
        return copy_file(&from.path, &from.entry, to, o).map(|()| true);
    }
    if !o.recursive {
        return error("this is a folder (-r copies folders)");
    }
    if !is_card(to) && !is_top(to) {
        return error("a disk can't get folders");
    }
    if let (Some(a), Some(b)) = (place(&from.path), place(to)) && is_in(&b, &a) {
        return error("a folder can't be copied into itself");
    }
    copy_folder(tool, &from.path, to, o)
}

/// Whether the last argument is a folder where all others go. Err: what is wrong.
pub fn check_target(to: &str, sources: usize) -> Result<bool, String> {
    match info(to) {
        Ok(e) if e.is_folder => Ok(true),
        Ok(_) if sources > 1 => Err(format!("{to} is not a folder")),
        Ok(_) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound && sources == 1 && !to.ends_with('/') => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(format!("{to}: no such folder")),
        Err(e) => Err(format!("{to}: {}", reason(&e))),
    }
}
