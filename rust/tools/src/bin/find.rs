// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Files and folders by their names, also in the folders below: !FIND NAME, or as on Linux !FIND [FOLDER]... [-name PATTERN] [-type f|d] [-size [+-]N[ckMG]] [-maxdepth N]
use tools::*;

#[cfg(target_os = "mega65")]
mega65::usage!("-name -type -size -maxdepth --help *");

const HELP: &str = "Usage: find NAME
       find [FOLDER]... [TEST]...
NAME is searched on the whole SD card.
FOLDER: with all below, else where you are.
Tests, all of them have to be true:
  -name PATTERN  its name, with * and ?
  -type f        files  (-type d: folders)
  -size +100k    larger than 100 KB (-100k:
                 smaller; c bytes, k, M, G)
  -maxdepth N    at most N folders deep
Examples:
  find cat.lua
  find *.d81
  find /labs -name s* -type f";

/// Units of so many bytes, rounded up: more than, less than or exactly N of them
struct Size {
    order: std::cmp::Ordering,
    n: u32,
    unit: u32,
}

struct Tool {
    name: Option<String>,
    folders: Option<bool>,
    size: Option<Size>,
    depth: u32,
    found: u32,
    failed: bool,
}

fn size(text: &str) -> Option<Size> {
    use std::cmp::Ordering::*;
    let (order, rest) = match text.as_bytes().first()? {
        b'+' => (Greater, &text[1..]),
        b'-' => (Less, &text[1..]),
        _ => (Equal, text),
    };
    let digits = rest.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    // Without a letter: blocks of 512 bytes, as on Linux
    let unit = match &rest[digits.len()..] {
        "" | "b" => 512,
        "c" => 1,
        "k" | "K" => 1 << 10,
        "m" | "M" => 1 << 20,
        "g" | "G" => 1 << 30,
        _ => return None,
    };
    Some(Size { order, n: digits.parse().ok()?, unit })
}

impl Tool {
    fn test(&mut self, path: &str, e: &Entry) {
        let good = self.name.as_ref().is_none_or(|n| matches(n.as_bytes(), e.name.as_bytes()))
            && self.folders.is_none_or(|f| f == e.is_folder)
            && self.size.as_ref().is_none_or(|s| !e.is_folder && e.size.div_ceil(s.unit).cmp(&s.n) == s.order);
        if good {
            self.found += 1;
            println!("{path}");
        }
    }
    /// All in a folder. Err: stopped
    fn search(&mut self, folder: &str, depth: u32) -> Result<(), ()> {
        if depth == self.depth {
            return Ok(());
        }
        let all = match list(folder) {
            Ok(all) => all,
            Err(e) => {
                println!("find: {folder}: {}", reason(&e));
                self.failed = true;
                return Ok(());
            }
        };
        for e in &all {
            if machine::stopped() {
                return Err(());
            }
            let path = join(folder, &e.name);
            self.test(&path, e);
            // (The folders of a disk can't be read from outside.)
            if e.is_folder && is_card(folder) {
                self.search(&path, depth + 1)?;
            }
        }
        Ok(())
    }
}

/// The folders where it begins, and what to look for
fn arguments(all: impl Iterator<Item = String>) -> Result<(Vec<String>, Tool), String> {
    let mut tool = Tool { name: None, folders: None, size: None, depth: u32::MAX, found: 0, failed: false };
    let mut folders = Vec::new();
    let mut all = all;
    while let Some(a) = all.next() {
        if !a.starts_with('-') {
            folders.push(a);
            continue;
        }
        if a == "--help" {
            return Err(HELP.into());
        }
        if !matches!(&*a, "-name" | "-iname" | "-type" | "-size" | "-maxdepth") {
            return Err(format!("find: unknown test '{a}'\nTry 'find --help'"));
        }
        let value = all.next().ok_or(format!("find: {a} needs a value\nTry 'find --help'"))?;
        let wrong = format!("find: {a}: '{value}' isn't possible\nTry 'find --help'");
        match &*a {
            "-type" => tool.folders = Some(match &*value { "f" => false, "d" => true, _ => return Err(wrong) }),
            "-size" => tool.size = Some(size(&value).ok_or(wrong)?),
            "-maxdepth" => tool.depth = value.parse().map_err(|_| wrong)?,
            _ => tool.name = Some(value),
        }
    }
    Ok((folders, tool))
}

fn main() {
    let (mut folders, mut tool) = match arguments(std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned())) {
        Ok(all) => all,
        Err(text) => {
            println!("{text}");
            std::process::exit(2 * (text != HELP) as i32);
        }
    };
    // Only a name, not a folder's: on the whole card
    let mut only_name = false;
    if let [name] = &folders[..]
        && tool.name.is_none()
        && !name.contains(['/', ':'])
        && name != "."
        && name != ".."
        && !info(name).is_ok_and(|e| e.is_folder)
    {
        tool.name = folders.pop();
        folders.push("/".into());
        only_name = true;
    }
    if folders.is_empty() {
        folders.push(".".into());
    }
    for folder in &folders {
        let done = match info(folder) {
            Ok(mut e) => {
                e.name = match file_name(folder) {
                    "" => "/".into(),
                    n => n.into(),
                };
                if !only_name {
                    tool.test(folder, &e);
                }
                if e.is_folder { tool.search(folder, 0) } else { Ok(()) }
            }
            Err(e) => {
                println!("find: {folder}: {}", reason(&e));
                tool.failed = true;
                Ok(())
            }
        };
        if done.is_err() {
            println!("find: stopped");
            std::process::exit(130);
        }
    }
    if only_name && tool.found == 0 {
        let name = tool.name.as_deref().unwrap_or_default();
        println!("find: nothing has the name '{name}'");
        if !name.contains(['*', '?']) {
            println!("Try 'find *{name}*'");
        }
        tool.failed = true;
    }
    std::process::exit(tool.failed as i32);
}
