// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! A folder of the SD card with everything in it, as m65.tree on the PC: RUN "TREE":REM [-d] [-l LEVELS] [FOLDER]
//! Without a folder: the current one. On the PC and on the simulator it only prints.
use std::fmt;
use std::path::Path;
use std::time::UNIX_EPOCH;
use std::{fs, io};

#[cfg(all(target_os = "mega65", not(mos32_sim)))]
mod view;

struct Node {
    name: Box<str>,
    /// Of a folder: all of it, which can be more than 4 GB
    size: u64,
    /// Seconds since 1970, 0: unknown
    modified: u32,
    /// None: a file
    folder: Option<Folder>,
}

struct Folder {
    children: Vec<Node>,
    files: u32,
    folders: u32,
    /// It couldn't be read
    error: Option<Box<str>>,
}

/// What to show
#[derive(Clone, Copy)]
struct Options {
    folders_only: bool,
    levels: u32,
}

/// What a part of the output is, for its color
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Line,
    Folder,
    Program,
    Disk,
    File,
    Info,
    Error,
}

trait Output: fmt::Write {
    fn part(&mut self, part: Part);
    /// Spaces up to this column of the line
    fn pad(&mut self, column: usize);
}

#[cfg(all(target_os = "mega65", not(mos32_sim)))]
use mega65::keys::stop_was_pressed as stopped;
/// CTRL-C ends the program there.
#[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
fn stopped() -> bool {
    false
}

/// Reads a folder with all below it. PROGRESS gets each folder before it is read.
fn read(path: &Path, progress: &mut dyn FnMut(&Path)) -> io::Result<Folder> {
    let mut folder = Folder { children: Vec::new(), files: 0, folders: 0, error: None };
    progress(path);
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if stopped() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let info = entry.metadata()?;
        let modified = info.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |t| t.as_secs() as u32);
        let mut node = Node { name: entry.file_name().to_string_lossy().into(), size: info.len(), modified, folder: None };
        if info.is_dir() {
            let below = match read(&entry.path(), progress) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => return Err(e),
                Err(e) => Folder { children: Vec::new(), files: 0, folders: 0, error: Some(e.to_string().into()) },
                Ok(below) => below,
            };
            node.size = below.size();
            folder.files += below.files;
            folder.folders += below.folders + 1;
            node.folder = Some(below);
        } else {
            folder.files += 1;
        }
        folder.children.push(node);
    }
    folder.children.sort_by_cached_key(|n| (n.folder.is_none(), n.name.to_lowercase()));
    Ok(folder)
}

impl Folder {
    fn size(&self) -> u64 {
        self.children.iter().map(|n| n.size).sum()
    }
    fn shown(&self, o: Options) -> impl Iterator<Item = &Node> {
        self.children.iter().filter(move |n| n.folder.is_some() || !o.folders_only)
    }
    /// The longest name with the lines before it
    fn width(&self, level: u32, o: Options) -> usize {
        let one = |n: &Node| {
            let own = 4 * level as usize + n.name.chars().count() + n.folder.is_some() as usize;
            n.folder.as_ref().filter(|_| level < o.levels).map_or(own, |f| own.max(f.width(level + 1, o)))
        };
        self.shown(o).map(one).max().unwrap_or(0)
    }
}

/// 1234567 -> "1.2 MiB"
struct Size(u64);

impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        // 32 bits as soon as they are enough
        let (mut n, mut unit) = if self.0 < 1 << 20 { (self.0 as u32, 0) } else { ((self.0 >> 10) as u32, 1) };
        if self.0 < 1024 {
            return write!(f, "{n} B");
        }
        while n >= 1 << 20 {
            n >>= 10;
            unit += 1;
        }
        let tenths = (n * 10 + 512) >> 10;
        write!(f, "{}.{} {}iB", tenths / 10, tenths % 10, ["K", "M", "G", "T"][unit])
    }
}

/// "2026-12-29 11:33"
struct Date(u32);

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (days, seconds) = (self.0 / 86400, self.0 % 86400);
        // In years that begin in March
        let d = days + 719468;
        let era = d / 146097;
        let day = d % 146097;
        let year = (day - day / 1460 + day / 36524 - day / 146096) / 365;
        let day = day - (365 * year + year / 4 - year / 100);
        let m = (5 * day + 2) / 153;
        let month = if m < 10 { m + 3 } else { m - 9 };
        let year = year + era * 400 + (month <= 2) as u32;
        write!(f, "{year}-{month:02}-{:02} {:02}:{:02}", day - (153 * m + 2) / 5 + 1, seconds / 3600, seconds / 60 % 60)
    }
}

fn plural(n: u32, one: &'static str, more: &'static str) -> &'static str {
    if n == 1 { one } else { more }
}

fn kind(node: &Node) -> Part {
    let ending = node.name.rsplit_once('.').map_or("", |(_, e)| e);
    let is = |all: &[&str]| all.iter().any(|e| ending.eq_ignore_ascii_case(e));
    match node.folder {
        Some(_) => Part::Folder,
        None if is(&["prg"]) => Part::Program,
        None if is(&["d81", "d64", "d71"]) => Part::Disk,
        None => Part::File,
    }
}

/// The lines before the names are in LINES and grow with each level.
fn write_folder(folder: &Folder, lines: &mut String, level: u32, width: usize, o: Options, out: &mut dyn Output) -> fmt::Result {
    let mut nodes = folder.shown(o).peekable();
    while let Some(node) = nodes.next() {
        let last = nodes.peek().is_none();
        out.part(Part::Line);
        out.write_str(lines)?;
        out.write_str(if last { "└── " } else { "├── " })?;
        out.part(kind(node));
        // A name that is too long loses its end.
        let room = width.saturating_sub(4 * level as usize + node.folder.is_some() as usize).max(8);
        match node.name.char_indices().nth(room) {
            Some((end, _)) => write!(out, "{}~", &node.name[..end - 1])?,
            None => out.write_str(&node.name)?,
        }
        if node.folder.is_some() {
            out.write_str("/")?;
        }
        out.part(Part::Info);
        out.pad(width + 1);
        match &node.folder {
            Some(Folder { error: Some(e), .. }) => {
                out.part(Part::Error);
                writeln!(out, " {e}")?;
            }
            Some(f) => {
                writeln!(out, "{:>10} in {} {}", Size(node.size).to_string(), f.files, plural(f.files, "file", "files"))?;
                if level < o.levels {
                    let length = lines.len();
                    lines.push_str(if last { "    " } else { "│   " });
                    write_folder(f, lines, level + 1, width, o, out)?;
                    lines.truncate(length);
                }
            }
            None if node.modified == 0 => writeln!(out, "{:>10}", Size(node.size).to_string())?,
            None => writeln!(out, "{:>10}  {}", Size(node.size).to_string(), Date(node.modified))?,
        }
    }
    Ok(())
}

/// The whole tree in lines of COLUMNS characters
fn write_tree(top: &Folder, columns: usize, o: Options, out: &mut dyn Output) -> fmt::Result {
    let width = top.width(1, o).min(columns - 30);
    write_folder(top, &mut String::new(), 1, width, o, out)?;
    out.part(Part::Info);
    writeln!(out, "\n{} {}, {} {}, {}", top.folders, plural(top.folders, "folder", "folders"), top.files, plural(top.files, "file", "files"), Size(top.size()))
}

#[cfg(target_os = "mega65")]
mega65::usage!("-d -l --help *");

const HELP: &str = "Usage: tree [OPTION]... [FOLDER]
Shows a folder with all that is in it.
  -d    only the folders
  -l N  at most N levels deep, also -L N
Without FOLDER: the folder you are in.
Examples:
  tree -l 1 /
  tree -d /mega65";

fn arguments() -> Result<(Options, String), String> {
    let mut o = Options { folders_only: false, levels: u32::MAX };
    let mut folder = None;
    let mut all = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned());
    while let Some(a) = all.next() {
        match &*a {
            "-d" => o.folders_only = true,
            "-l" | "-L" => o.levels = all.next().and_then(|n| n.parse().ok()).filter(|&n| n > 0).ok_or("tree: -l needs a number\nTry 'tree --help'")?,
            "--help" => return Err(HELP.into()),
            _ if a.starts_with('-') && a.len() > 1 => return Err(format!("tree: unknown option '{a}'\nTry 'tree --help'")),
            _ if folder.is_some() => return Err("tree: only one folder\nTry 'tree --help'".into()),
            _ => folder = Some(a),
        }
    }
    let here = if cfg!(target_os = "mega65") { "13:" } else { "." };
    let folder = folder.unwrap_or(here.into());
    Ok((o, if cfg!(target_os = "mega65") && !folder.contains(':') { format!("13:{folder}") } else { folder }))
}

#[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
fn main() {
    struct Terminal(String);
    impl fmt::Write for Terminal {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            for part in s.split_inclusive('\n') {
                self.0.push_str(part);
                if part.ends_with('\n') {
                    print!("{}", self.0);
                    self.0.clear();
                }
            }
            Ok(())
        }
    }
    impl Output for Terminal {
        fn part(&mut self, _: Part) {}
        fn pad(&mut self, column: usize) {
            self.0.extend(std::iter::repeat_n(' ', column.saturating_sub(self.0.chars().count())));
        }
    }
    match arguments() {
        Ok((o, folder)) => match read(Path::new(&folder), &mut |_| {}) {
            Ok(top) => {
                println!("{folder}");
                let _ = write_tree(&top, 80, o, &mut Terminal(String::new()));
            }
            Err(e) => println!("tree: {folder}: {e}"),
        },
        Err(e) => println!("{e}"),
    }
}

#[cfg(all(target_os = "mega65", not(mos32_sim)))]
fn main() {
    match arguments() {
        Ok((o, folder)) => view::run(o, &folder),
        Err(e) => println!("{e}"),
    }
}
