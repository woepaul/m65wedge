// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Unpacks zip archives: !UNZIP [-loqt] ARCHIVE [PATTERN...] [FOLDER]
use archive::{Archive, Entry, Error, parts};
use std::fs::File;
use std::io::{Cursor, ErrorKind, Read, Seek};
use tools::copy::target_name;
use tools::machine::{Output, stopped};
use tools::*;

#[cfg(target_os = "mega65")]
mega65::usage!("-l -o -q -t --help *");

const HELP: &str = "Usage: unzip [-loqt] FILE.ZIP [FOLDER]
  -l  only list what is in it
  -t  only test it
  -o  replace files that exist
  -q  don't show each name
unzip games.zip *.prg /games
  only these files, into /games
unzip games.zip 8:
  onto a disk, without folders
A folder that isn't there is made.";

trait Input: Read + Seek {}
impl<T: Read + Seek> Input for T {}

fn files(count: usize) -> String {
    format!("{count} file{}", if count == 1 { "" } else { "s" })
}

fn end(text: &str) -> ! {
    println!("unzip: {text}");
    std::process::exit(1)
}

fn open(path: &str) -> std::io::Result<Box<dyn Input>> {
    // On a disk, a file can only be read from its beginning
    if is_card(path) { Ok(Box::new(File::open(real(path))?)) } else { Ok(Box::new(Cursor::new(std::fs::read(real(path))?))) }
}

/// The folder and those above it
fn make_folder(path: &str) -> Result<(), String> {
    match info(path) {
        Ok(e) if e.is_folder => return Ok(()),
        Ok(_) => return Err(format!("{path} is a file")),
        Err(_) => {}
    }
    let above = path[..path.len() - file_name(path).len()].trim_end_matches('/');
    if !above.is_empty() && !above.ends_with(':') {
        make_folder(above)?;
    }
    std::fs::create_dir(real(path)).map_err(|e| format!("{path}: {}", reason(&e)))
}

/// The new file's path; its folder is made if needed. `last`: the folder of the file before, which is there
fn place_for(e: &Entry, folder: &str, last: &mut String) -> Result<String, String> {
    let mut parts = parts(&e.name).ok_or("its name leads out of the folder, it is left out")?;
    if !is_card(folder) {
        let name = parts.pop().unwrap_or_default();
        let file = tools::Entry { name, size: e.size, is_folder: false, is_read_only: false, kind: 0 };
        return Ok(join(folder, &target_name("", &file, folder)?));
    }
    let name = if e.is_folder { String::new() } else { parts.pop().unwrap_or_default() };
    let to = parts.iter().fold(folder.to_string(), |all, p| join(&all, p));
    if *last != to {
        if !to.is_empty() {
            make_folder(&to)?;
        }
        *last = to;
    }
    Ok(join(last, &name))
}

fn main() {
    let a = arguments("unzip", "l=list t=test o=overwrite q=quiet", HELP);
    let Some((path, rest)) = a.names.split_first() else {
        println!("{HELP}");
        std::process::exit(2);
    };
    let (patterns, folders): (Vec<&String>, Vec<&String>) = rest.iter().partition(|n| n.contains(['*', '?']));
    if folders.len() > 1 {
        end(&format!("one folder only, not {} and {} (names of files need a *)", folders[0], folders[1]));
    }
    let folder = folders.first().map_or("", |f| f.as_str());
    // As on Linux, .zip can be left out
    let mut path = path.clone();
    if !file_name(&path).contains('.') && info(&path).is_err() {
        path += ".zip";
    }
    let mut zip = open(&path).map_err(Error::from).and_then(Archive::open).unwrap_or_else(|e| match e {
        Error::Bad(e) => end(&format!("{path}: {e}")),
        Error::Output(e) => end(&reason(&e)),
    });
    // A pattern is for the name, or for the whole path if it has a /
    let is_wanted = |e: &Entry| patterns.is_empty() || patterns.iter().any(|p| matches(p.as_bytes(), if p.contains('/') { &e.name } else { file_name(&e.name) }.as_bytes()));
    let wanted: Vec<usize> = (0..zip.entries.len()).filter(|&i| is_wanted(&zip.entries[i]) && (patterns.is_empty() || !zip.entries[i].is_folder)).collect();
    if wanted.is_empty() && !patterns.is_empty() {
        end("nothing in the archive has such a name");
    }

    if a.has('l') {
        println!("    SIZE   PACKED  NAME");
        let (mut size, mut packed) = (0u32, 0u32);
        for &i in &wanted {
            if stopped() {
                std::process::exit(130);
            }
            let e = &zip.entries[i];
            println!("{:8} {:8}  {}", e.size, e.packed, e.name);
            size = size.saturating_add(e.size);
            packed = packed.saturating_add(e.packed);
        }
        println!("{size:8} {packed:8}  {}", files(wanted.iter().filter(|&&i| !zip.entries[i].is_folder).count()));
        return;
    }

    if !a.has('t') && !folder.is_empty() && is_card(folder) && let Err(e) = make_folder(folder.strip_suffix('/').filter(|f| !f.is_empty() && !f.ends_with(':')).unwrap_or(folder)) {
        end(&e);
    }
    let (mut failed, mut done, mut last) = (0, 0usize, folder.to_string());
    for &i in &wanted {
        let e = &zip.entries[i];
        let name = e.name.clone();
        if e.is_folder && (a.has('t') || !is_card(folder)) {
            continue;
        }
        let result = if a.has('t') {
            if !a.has('q') {
                println!("{name}");
            }
            zip.unpack(i, |_| if stopped() { Err(ErrorKind::Interrupted.into()) } else { Ok(()) })
        } else {
            match place_for(e, folder, &mut last) {
                Err(e) => Err(Error::Bad(e)),
                Ok(_) if e.is_folder => continue,
                Ok(to) => extract(&mut zip, i, &to, a.has('o'), a.has('q')),
            }
        };
        match result {
            Ok(()) => done += 1,
            Err(Error::Output(e)) if e.kind() == ErrorKind::Interrupted => {
                println!("unzip: stopped");
                std::process::exit(130);
            }
            Err(e) => {
                println!("unzip: {name}: {}", match e { Error::Bad(e) => e, Error::Output(e) => reason(&e) });
                failed += 1;
            }
        }
    }
    if failed > 0 || !a.has('q') {
        println!("{} {}{}", files(done), if a.has('t') { "ok" } else { "unpacked" }, if failed > 0 { format!(", {failed} not") } else { String::new() });
    }
    std::process::exit((failed > 0) as i32);
}

/// One file. If it is damaged or stopped, `to` is as it was before, or isn't there.
fn extract(zip: &mut Archive<Box<dyn Input>>, i: usize, to: &str, replace: bool, quiet: bool) -> Result<(), Error> {
    match info(plain(to)) {
        Ok(e) if e.is_folder => return Err(Error::Bad("a folder has this name".into())),
        Ok(e) if e.is_read_only => return Err(Error::Bad("it is there and write-protected".into())),
        Ok(_) if !replace => return Err(Error::Bad("it exists already (-o replaces it)".into())),
        _ => {}
    }
    if !quiet {
        println!("{to}");
    }
    let mut output = Output::create(&real(to)).map_err(Error::Output)?;
    let result = zip.unpack(i, |data| if stopped() { Err(ErrorKind::Interrupted.into()) } else { output.write(data) });
    match result {
        Ok(()) => output.finish().map_err(Error::Output),
        Err(e) => {
            // (On a real drive a part of it is there now)
            if output.abandon() {
                let _ = std::fs::remove_file(real(plain(to)));
            }
            Err(e)
        }
    }
}
