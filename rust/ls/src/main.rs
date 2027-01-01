// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! ls, as on Linux: !LS [-1aAhlrRStUX] [FILE OR FOLDER]...
//! The names in columns, folders with a / at the end. Without a unit in front: BASIC's default unit (SET DEF); /FOLDER is always the SD card.
//! 8: is a drive, or the disk image that is mounted there. Patterns with * and ? work, too: there is no shell that would replace them.
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fmt, fs, io};

#[derive(Clone, Copy, PartialEq)]
enum Order {
    Name,
    Time,
    Size,
    Ending,
    Folder,
}

#[derive(Clone, Copy)]
struct Options {
    /// Names with a dot in front, and with 2 also . and ..
    hidden: u8,
    long: bool,
    one: bool,
    human: bool,
    reverse: bool,
    recursive: bool,
    order: Order,
}

struct Entry {
    name: String,
    size: u64,
    /// Seconds since 1970, 0: unknown
    modified: u32,
    is_folder: bool,
    is_read_only: bool,
}

/// RUN/STOP or CTRL-C: the program ends.
struct Stopped;
type Done = Result<(), Stopped>;

#[cfg(all(target_os = "mega65", not(mos32_sim)))]
mod machine {
    use mega65::screen::color::*;
    use std::io::Write;

    unsafe extern "C" {
        safe fn dos_default_unit() -> u8;
    }
    pub fn default_unit() -> u8 {
        dos_default_unit()
    }
    pub use mega65::keys::stop_was_pressed as stopped;
    /// Of a line on BASIC's screen, which has 40 or 80
    pub fn columns() -> usize {
        if unsafe { (0xffd3031 as *const u8).read_volatile() } & 0x80 != 0 { 80 } else { 40 }
    }
    /// Prints the name in the color of its kind (`tree` has the same ones).
    pub fn print(e: &super::Entry, text: &str) {
        let ending = e.name.rsplit_once('.').map_or("", |(_, e)| e);
        let is = |all: &[&str]| all.iter().any(|e| ending.eq_ignore_ascii_case(e));
        let color = if e.is_folder {
            YELLOW
        } else if is(&["prg"]) {
            LIGHT_GREEN
        } else if is(&["d81", "d64", "d71"]) {
            CYAN
        } else {
            return print!("{text}");
        };
        let now = 0xf1 as *mut u8; // the KERNAL's color for what is printed next
        let _ = std::io::stdout().flush();
        let old = unsafe { now.read_volatile() };
        unsafe { now.write_volatile(color as u8) };
        print!("{text}");
        let _ = std::io::stdout().flush();
        unsafe { now.write_volatile(old) };
    }
}
#[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
mod machine {
    pub fn default_unit() -> u8 {
        12
    }
    pub fn stopped() -> bool {
        false
    }
    pub fn columns() -> usize {
        80
    }
    pub fn print(_: &super::Entry, text: &str) {
        print!("{text}")
    }
}

/// The path for the file system. The one that is shown is as the user typed it.
fn real(path: &str) -> String {
    let path = if path == "." { "" } else { path };
    if cfg!(not(target_os = "mega65")) {
        return if path.is_empty() { ".".into() } else { path.into() };
    }
    let has_unit = path.split_once(':').is_some_and(|(unit, _)| !unit.is_empty() && unit.bytes().all(|c| c.is_ascii_digit()));
    match machine::default_unit() {
        _ if has_unit => path.into(),
        unit if unit != 13 && !path.starts_with('/') => format!("{unit}:{path}"),
        _ => format!("13:{path}"),
    }
}

fn entry(name: String, info: &fs::Metadata) -> Entry {
    let modified = info.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |t| t.as_secs() as u32);
    let is_folder = info.is_dir();
    Entry { name, size: if is_folder { 0 } else { info.len() }, modified, is_folder, is_read_only: info.permissions().readonly() }
}

fn read(path: &str, o: &Options) -> io::Result<Vec<Entry>> {
    let mut all = Vec::new();
    if o.hidden == 2 {
        for name in [".", ".."] {
            all.push(Entry { name: name.into(), size: 0, modified: 0, is_folder: true, is_read_only: false });
        }
    }
    for e in fs::read_dir(Path::new(&real(path)))? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        if o.hidden > 0 || !name.starts_with('.') {
            all.push(entry(name, &e.metadata()?));
        }
    }
    Ok(all)
}

fn sort(all: &mut [Entry], o: &Options) {
    let lower = |e: &Entry| e.name.to_lowercase();
    if o.order != Order::Folder {
        all.sort_by_cached_key(lower);
    }
    match o.order {
        Order::Name | Order::Folder => (),
        Order::Time => all.sort_by_key(|e| !e.modified),
        Order::Size => all.sort_by_key(|e| !e.size),
        Order::Ending => all.sort_by_cached_key(|e| lower(e).rsplit_once('.').map(|(_, ending)| String::from(ending))),
    }
    if o.reverse {
        all.reverse();
    }
}

/// As it has to be typed: with quotes if there are spaces in it
fn shown(e: &Entry) -> String {
    let quote = if e.name.contains('\'') {
        "\""
    } else if e.name.contains([' ', '"']) {
        "'"
    } else {
        ""
    };
    format!("{quote}{}{quote}{}", e.name, if e.is_folder { "/" } else { "" })
}

/// 2107646: "2.1M" as Linux has it, rounded up
struct Size(u64, bool);

impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mut text = String::new();
        if !self.1 || self.0 < 1024 {
            text = self.0.to_string();
        } else {
            // In tenths of the unit; 32 bits are enough for the last steps
            let (mut unit, mut shift) = (0, 10);
            while self.0 >> shift >= 1024 {
                unit += 1;
                shift += 10;
            }
            let up = |n: u64| ((n + (1 << shift) - 1) >> shift) as u32;
            let tenths = up(self.0 * 10);
            let letter = ["K", "M", "G", "T"][unit];
            text += &if tenths <= 99 { format!("{}.{}{letter}", tenths / 10, tenths % 10) } else { format!("{}{letter}", up(self.0)) };
        }
        f.pad(&text)
    }
}

/// "Dec 29 14:08", or "Dec 29  2025" if it's more than half a year ago
fn date(t: u32, now: u32) -> String {
    if t == 0 {
        return " ".repeat(12);
    }
    let (days, seconds) = (t / 86400, t % 86400);
    // In years that begin in March
    let d = days + 719468;
    let (era, day) = (d / 146097, d % 146097);
    let year = (day - day / 1460 + day / 36524 - day / 146096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let m = (5 * day + 2) / 153;
    let (day, year) = (day - (153 * m + 2) / 5 + 1, year + era * 400 + (m >= 10) as u32);
    let month = ["Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec", "Jan", "Feb"][m as usize];
    if t <= now && now - t < 31556952 / 2 {
        format!("{month} {day:2} {:02}:{:02}", seconds / 3600, seconds / 60 % 60)
    } else {
        format!("{month} {day:2} {year:5}")
    }
}

fn print_long(all: &[Entry], o: &Options) -> Done {
    let width = all.iter().map(|e| Size(e.size, o.human).to_string().len()).max().unwrap_or(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as u32);
    for e in all {
        if machine::stopped() {
            return Err(Stopped);
        }
        print!("{}r{}- {:>width$} {} ", if e.is_folder { "d" } else { "-" }, if e.is_read_only { "-" } else { "w" }, Size(e.size, o.human), date(e.modified, now));
        machine::print(e, &shown(e));
        println!();
    }
    Ok(())
}

/// The names from top to bottom, then the next column
fn print_columns(all: &[Entry], o: &Options) -> Done {
    const GAP: usize = 2;
    let names: Vec<String> = all.iter().map(shown).collect();
    let lengths: Vec<usize> = names.iter().map(|n| n.chars().count()).collect();
    let room = machine::columns();
    let mut widths = Vec::new();
    let mut rows = names.len();
    if !o.one {
        // As many columns as fit, as Linux tries them: a column has at least one character and the gap
        for columns in (1..=names.len().min(room / (GAP + 1))).rev() {
            let r = names.len().div_ceil(columns);
            widths.clear();
            widths.extend(lengths.chunks(r).map(|c| c.iter().max().map_or(0, |w| w + GAP)));
            if columns == 1 || widths.iter().sum::<usize>() - GAP < room {
                rows = r;
                break;
            }
        }
    }
    for row in 0..rows {
        if machine::stopped() {
            return Err(Stopped);
        }
        let mut spaces = 0;
        for (column, i) in (row..names.len()).step_by(rows).enumerate() {
            print!("{:spaces$}", "");
            machine::print(&all[i], &names[i]);
            spaces = widths.get(column).map_or(0, |w| w - lengths[i]);
        }
        println!();
    }
    Ok(())
}

fn print(all: &[Entry], o: &Options) -> Done {
    if o.long { print_long(all, o) } else { print_columns(all, o) }
}

fn join(folder: &str, name: &str) -> String {
    format!("{folder}{}{name}", if folder.ends_with(['/', ':']) { "" } else { "/" })
}

/// False: something couldn't be read.
fn print_folder(path: &str, with_title: bool, o: &Options) -> Result<bool, Stopped> {
    if machine::stopped() {
        return Err(Stopped);
    }
    let mut all = match read(path, o) {
        Ok(all) => all,
        Err(e) => {
            println!("ls: cannot open '{path}': {}", reason(&e));
            return Ok(false);
        }
    };
    sort(&mut all, o);
    if with_title {
        println!("{path}{}", if path.ends_with(':') { "" } else { ":" });
    }
    if o.long {
        let kilobytes = all.iter().map(|e| e.size.div_ceil(1024)).sum::<u64>();
        println!("total {}", if o.human { Size(kilobytes * 1024, true) } else { Size(kilobytes, false) });
    }
    print(&all, o)?;
    let mut good = true;
    if o.recursive {
        all.retain(|e| e.is_folder && e.name != "." && e.name != "..");
        for e in &all {
            println!();
            good &= print_folder(&join(path, &e.name), true, o)?;
        }
    }
    Ok(good)
}

fn reason(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => "No such file or directory".into(),
        _ => e.to_string().split(" (os error").next().unwrap_or_default().into(),
    }
}

/// * is any text, ? any character; upper and lower case are the same, as on the card
fn matches(pattern: &[u8], name: &[u8]) -> bool {
    match (pattern.split_first(), name.split_first()) {
        (None, None) => true,
        (Some((b'*', rest)), _) => (0..=name.len()).any(|i| matches(rest, &name[i..])),
        (Some((p, pattern)), Some((n, name))) => (*p == b'?' || p.eq_ignore_ascii_case(n)) && matches(pattern, name),
        _ => false,
    }
}

#[cfg(target_os = "mega65")]
mega65::usage!("-a -A -h -l -r -R -S -t -X -U -1 --help *");

const HELP: &str = "Usage: ls [OPTION]... [FILE]...
  -a  also names with a dot in front, and . and ..
  -A  the same without . and ..
  -h  with -l: sizes such as 171K and 2.1M
  -l  one line each, with size and date
  -r  the other way round
  -R  also all folders below
  -S  the largest first       -t  the newest first
  -X  by their endings        -U  not sorted
  -1  one name in each line";

fn options(arguments: impl Iterator<Item = String>) -> Result<(Options, Vec<String>), String> {
    let mut o = Options { hidden: 0, long: false, one: false, human: false, reverse: false, recursive: false, order: Order::Name };
    let (mut files, mut ended) = (Vec::new(), false);
    for a in arguments {
        let letters = match a.strip_prefix('-').filter(|l| !l.is_empty() && !ended) {
            Some(letters) => letters,
            None => {
                files.push(a);
                continue;
            }
        };
        match letters {
            "-" => ended = true,
            "-all" => o.hidden = 2,
            "-almost-all" => o.hidden = 1,
            "-human-readable" => o.human = true,
            "-reverse" => o.reverse = true,
            "-recursive" => o.recursive = true,
            "-help" => return Err(HELP.into()),
            _ if letters.starts_with('-') => return Err(format!("ls: unrecognized option '{a}'\nTry 'ls --help'")),
            _ => {
                for c in letters.chars() {
                    match c {
                        'a' => o.hidden = 2,
                        'A' => o.hidden = 1,
                        'C' => (o.long, o.one) = (false, false),
                        'h' => o.human = true,
                        'l' => o.long = true,
                        'r' => o.reverse = true,
                        'R' => o.recursive = true,
                        'S' => o.order = Order::Size,
                        't' => o.order = Order::Time,
                        'U' => o.order = Order::Folder,
                        'X' => o.order = Order::Ending,
                        '1' => o.one = true,
                        _ => return Err(format!("ls: invalid option -- '{c}'\nTry 'ls --help'")),
                    }
                }
            }
        }
    }
    Ok((o, files))
}

fn run(o: &Options, paths: Vec<String>) -> Result<bool, Stopped> {
    if paths.is_empty() {
        return print_folder(".", o.recursive, o);
    }
    let (mut good, mut files, mut folders) = (true, Vec::new(), Vec::new());
    let several = paths.len() > 1 || o.recursive;
    let mut has_pattern = false;
    for path in paths {
        let name_at = path.rfind(['/', ':']).map_or(0, |i| i + 1);
        let (folder, pattern) = path.split_at(name_at);
        let mut add = |mut e: Entry, name: String| {
            e.name = name;
            if e.is_folder { &mut folders } else { &mut files }.push(e);
        };
        let done = if pattern.contains(['*', '?']) {
            has_pattern = true;
            read(folder, &Options { hidden: pattern.starts_with('.') as u8, ..*o }).and_then(|all| {
                let mut found = false;
                for e in all.into_iter().filter(|e| matches(pattern.as_bytes(), e.name.as_bytes())) {
                    found = true;
                    let name = format!("{folder}{}", e.name);
                    add(e, name);
                }
                if found { Ok(()) } else { Err(io::ErrorKind::NotFound.into()) }
            })
        } else if path.ends_with(':') || path.ends_with(":/") {
            Ok(add(Entry { name: String::new(), size: 0, modified: 0, is_folder: true, is_read_only: false }, path.clone()))
        } else {
            fs::metadata(real(&path)).map(|info| add(entry(String::new(), &info), path.clone()))
        };
        if let Err(e) = done {
            println!("ls: cannot access '{path}': {}", reason(&e));
            good = false;
        }
    }
    sort(&mut files, o);
    sort(&mut folders, o);
    if !files.is_empty() {
        print(&files, o)?;
    }
    let with_titles = several || !files.is_empty() || (has_pattern && folders.len() > 1);
    for (i, f) in folders.iter().enumerate() {
        if i > 0 || !files.is_empty() {
            println!();
        }
        good &= print_folder(&f.name, with_titles, o)?;
    }
    Ok(good)
}

fn main() {
    let code = match options(std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned())) {
        Ok((o, paths)) => match run(&o, paths) {
            Ok(true) => 0,
            Ok(false) => 2,
            Err(Stopped) => 130,
        },
        Err(text) => {
            println!("{text}");
            2 * (text != HELP) as i32
        }
    };
    std::process::exit(code);
}
