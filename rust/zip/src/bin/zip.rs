// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Packs files and folders into a zip archive: !ZIP [-joq] ARCHIVE FILE...
use archive::pack::{Packer, dos_time};
use archive::{Error, parts};
use std::fs::File;
use std::io::{self, ErrorKind, Read};
use tools::copy::target_name;
use tools::machine::{Output, stopped};
use tools::*;

#[cfg(target_os = "mega65")]
mega65::usage!("-j -o -q --help *");
// The data (64 KB) and the table `last` (32 KB) in `deflate`, which are used for each byte, and what comes before them
#[cfg(target_os = "mega65")]
mega65::fast_heap!(106 * 1024);

const HELP: &str = "Usage: zip [-joq] FILE.ZIP NAME...
  -o  replace the archive if it exists
  -j  only the files, without folders
  -q  don't show each name
zip backup.zip *.lua cfg
  these files, and the folder cfg with
  all in it
zip disk.zip 8:*
  all files of a disk
unzip unpacks it, here and on a PC.";

fn end(text: &str) -> ! {
    println!("zip: {text}");
    std::process::exit(1)
}

struct Job<W> {
    zip: Packer<W>,
    /// The archive, which isn't packed into itself: its place on the card, or drive and name
    own: String,
    names: Vec<String>,
    flat: bool,
    quiet: bool,
    files: u32,
    size: u32,
    failed: bool,
}

/// What a file is, whatever way its path was typed
fn identity(path: &str) -> String {
    place(path).unwrap_or_else(|| format!("{}:{}", unit_of(path), plain(file_name(path)).to_ascii_lowercase()))
}
fn time_of(path: &str) -> u32 {
    let modified = if is_card(path) { std::fs::metadata(real(path)).and_then(|m| m.modified()).ok() } else { None };
    dos_time(modified.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as u32))
}

impl<W: FnMut(&[u8]) -> io::Result<()>> Job<W> {
    fn fail(&mut self, path: &str, why: &str) {
        println!("zip: {path}: {why}");
        self.failed = true;
    }

    /// `name`: in the archive; empty for the content of . or a drive. An error here ends it all, as the archive can't be used then.
    fn add(&mut self, path: &str, entry: &Entry, name: &str) -> Result<(), Error> {
        if stopped() {
            return Err(Error::Output(ErrorKind::Interrupted.into()));
        }
        if entry.is_folder {
            if !name.is_empty() && !self.flat && !self.names.iter().any(|n| n == name) {
                self.zip.folder(name, time_of(path))?;
                self.names.push(name.into());
            }
            let mut all = match list(path) {
                Ok(all) => all,
                Err(e) => {
                    self.fail(path, &reason(&e));
                    return Ok(());
                }
            };
            all.sort_by_cached_key(|e| e.name.to_lowercase());
            for e in all {
                let path = join(path, &e.name);
                match target_name(&path, &e, "/") {
                    Ok(new) => self.add(&path, &e, &if name.is_empty() { new } else { format!("{name}/{new}") })?,
                    Err(e) => self.fail(&path, &e),
                }
            }
            return Ok(());
        }
        if identity(path) == self.own {
            return Ok(());
        }
        let name = if self.flat { file_name(name) } else { name };
        if self.names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            self.fail(path, "a file with this name is in the archive already");
            return Ok(());
        }
        if matches!(entry.kind, b'L' | b'D' | b'C') {
            self.fail(path, "files of this type can't be packed");
            return Ok(());
        }
        // The first piece before the archive has anything of it: most errors are seen here
        let mut first = vec![0; 1];
        let opened = File::open(real(path)).and_then(|mut f| f.read(&mut first).map(|n| (f, n)));
        let (mut file, n) = match opened {
            Ok(f) => f,
            Err(e) => {
                self.fail(path, &reason(&e));
                return Ok(());
            }
        };
        first.truncate(n);
        if !self.quiet {
            println!("{name}");
        }
        let (size, _) = self.zip.file(name, time_of(path), |buffer| {
            if stopped() {
                return Err(Error::Output(ErrorKind::Interrupted.into()));
            }
            if let Some(byte) = first.pop() {
                buffer[0] = byte;
                return Ok(1);
            }
            let n = buffer.len().min(16384);
            file.read(&mut buffer[..n]).map_err(|e| Error::Bad(format!("{path}: {}", reason(&e))))
        })?;
        self.names.push(name.into());
        self.files += 1;
        self.size = self.size.saturating_add(size);
        Ok(())
    }
}

/// The name in the archive for what the user typed: without the drive, / in front and ..
fn name_for(n: &Named) -> Result<String, String> {
    let (_, rest) = split_unit(&n.path);
    let folders = &rest[..rest.len() - file_name(rest).len().min(rest.len())];
    let folders = folders.trim_end_matches('/');
    if n.entry.is_folder && matches!(file_name(&n.path), "" | "." | "..") {
        return Ok(String::new());
    }
    let name = target_name(&n.path, &n.entry, "/")?;
    let folders: Vec<&str> = if is_card(&n.path) { folders.split('/').filter(|p| !matches!(*p, "" | "." | "..")).collect() } else { Vec::new() };
    parts(&[&folders[..], &[&name]].concat().join("/")).map(|p| p.join("/")).ok_or("it has no name".into())
}

fn main() {
    let a = arguments("zip", "j=junk-paths o=overwrite q=quiet r=recursive", HELP);
    let Some((path, from)) = a.names.split_first().filter(|n| !n.1.is_empty()) else {
        println!("{HELP}");
        std::process::exit(2);
    };
    let mut to = path.clone();
    if to.contains(['*', '?']) {
        end("the archive's name comes first");
    }
    if !file_name(plain(&to)).contains('.') {
        to += ".zip";
    }
    match info(plain(&to)) {
        Ok(e) if e.is_folder => end(&format!("{to} is a folder")),
        Ok(e) if e.is_read_only => end(&format!("{to} is write-protected")),
        Ok(_) if !a.has('o') => end(&format!("{to} exists already (-o replaces it)")),
        Err(e) if e.kind() != ErrorKind::NotFound => end(&format!("{to}: {}", reason(&e))),
        _ => {}
    }
    if !is_card(&to) && plain(&to) == to {
        to += ",s";
    }
    let (all, failed) = expand("zip", from);
    if all.is_empty() {
        std::process::exit(1);
    }

    let mut output = Output::create(&real(&to)).unwrap_or_else(|e| end(&format!("{to}: {}", reason(&e))));
    let zip = Packer::new(|data: &[u8]| output.write(data));
    let mut job = Job { zip, own: identity(&to), names: Vec::new(), flat: a.has('j'), quiet: a.has('q'), files: 0, size: 0, failed };
    let mut pack = || {
        for n in &all {
            match name_for(n) {
                Ok(name) => job.add(&n.path, &n.entry, &name)?,
                Err(e) => job.fail(&n.path, &e),
            }
        }
        Ok(())
    };
    let result: Result<(), Error> = pack();
    let (files, size, failed, is_empty) = (job.files, job.size, job.failed, job.names.is_empty());
    let result = result.and_then(|()| if is_empty { Err(Error::Bad("there is nothing to pack".into())) } else { job.zip.finish() });
    let error = match result {
        Ok(length) => match output.finish() {
            Ok(()) => {
                if !a.has('q') {
                    println!("{files} file{} packed, {size} -> {length} bytes", if files == 1 { "" } else { "s" });
                }
                std::process::exit(failed as i32);
            }
            Err(e) => Error::Output(e),
        },
        Err(e) => {
            // (On a real drive a part of it is there now)
            if output.abandon() {
                let _ = std::fs::remove_file(real(plain(&to)));
            }
            e
        }
    };
    match error {
        Error::Output(e) if e.kind() == ErrorKind::Interrupted => {
            println!("zip: stopped, no archive was made");
            std::process::exit(130);
        }
        Error::Output(e) => end(&format!("{to}: {}", reason(&e))),
        Error::Bad(e) => end(&e),
    }
}
