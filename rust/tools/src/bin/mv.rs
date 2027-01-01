// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Renames and moves files and folders: !MV [-nfv] SOURCE... DEST
use std::{fs, io};
use tools::copy::{self, Failure, Options};
use tools::*;

#[cfg(target_os = "mega65")]
mega65::usage!("-f -n -v --help *");

const HELP: &str = "Usage: mv [-nfv] SOURCE... DEST
  -n  leave files that exist already
  -f  replace write-protected ones, too
  -v  show each name
Renames, or moves into a folder. To another
drive it copies, then deletes.";

fn fail<T>(text: impl Into<String>) -> Result<T, Failure> {
    Err(Failure::Error(text.into()))
}

/// `to`: the new name. An old file there is only deleted when the new one has its name.
fn rename(from: &Named, to: &str, o: Options) -> Result<(), Failure> {
    if is_top(&from.path) || matches!(file_name(&from.path), "" | "." | "..") {
        return fail("this can't be moved");
    }
    let (a, b) = (place(&from.path), place(to));
    let same_file = if a.is_some() { a == b } else { unit_of(&from.path) == unit_of(to) && from.entry.name == plain(split_unit(to).1.trim_start_matches('/')) };
    // Only other capitals: a new name for the same file
    if same_file && file_name(&from.path) == file_name(to) {
        return fail("this is the same file");
    }
    if from.entry.is_folder && let (Some(a), Some(b)) = (&a, &b) && !same_file && is_in(b, a) {
        return fail("a folder can't be moved into itself");
    }
    let old = match info(to) {
        Ok(_) if same_file => None,
        Ok(e) if e.is_folder => return fail(format!("{to} is a folder")),
        Ok(_) if from.entry.is_folder => return fail(format!("{to} is a file")),
        Ok(_) if o.keep => return Ok(()),
        Ok(e) if e.is_read_only && !o.force => return fail(format!("{to} is write-protected (-f replaces it)")),
        Ok(e) => Some(e),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return fail(format!("{to}: {}", reason(&e))),
    };
    if unit_of(&from.path) != unit_of(to) {
        if from.entry.is_folder {
            return fail("a folder can't be moved to another drive (cp -r copies it)");
        }
        copy::copy_file(&from.path, &from.entry, to, o)?;
        return fs::remove_file(real(&from.path)).map_err(|e| Failure::Error(format!("it was copied, but can't be deleted: {}", reason(&e))));
    }
    if o.verbose {
        println!("{} -> {to}", from.path);
    }
    let (source, target) = (real(&from.path), real(plain_on_disk(to)));
    if old.is_none() {
        return Ok(fs::rename(source, target)?);
    }
    let name = file_name(to);
    let aside = real(&format!("{}~old.tmp", &to[..to.len() - name.len()]));
    fs::rename(&target, &aside).map_err(|e| Failure::Error(format!("{to} can't be replaced: {}", reason(&e))))?;
    if let Err(e) = fs::rename(source, &target) {
        let _ = fs::rename(&aside, &target);
        return Err(e.into());
    }
    Ok(fs::remove_file(aside)?)
}
/// A rename keeps the type of a disk's file.
fn plain_on_disk(path: &str) -> &str {
    if is_card(path) { path } else { plain(path) }
}

fn main() {
    let a = arguments("mv", "n=no-clobber f=force v=verbose", HELP);
    let o = Options { recursive: false, keep: a.has('n'), force: a.has('f'), verbose: a.has('v') };
    let Some((to, from)) = a.names.split_last().filter(|n| !n.1.is_empty()) else {
        println!("{HELP}");
        std::process::exit(2);
    };
    let (all, mut failed) = expand("mv", from);
    if all.is_empty() {
        std::process::exit(1);
    }
    let mut into = copy::check_target(to, all.len()).unwrap_or_else(|e| {
        println!("mv: {e}");
        std::process::exit(1)
    });
    // mv games Games
    if into && all.len() == 1 && all[0].entry.is_folder && !to.ends_with('/') && place(to).is_some() && place(to) == place(&all[0].path) {
        into = false;
    }
    for n in &all {
        if machine::stopped() {
            println!("mv: stopped");
            std::process::exit(130);
        }
        let done = match copy::target(n, to, into) {
            Ok(target) => rename(n, &target, o),
            Err(e) => Err(Failure::Error(e)),
        };
        match done {
            Ok(()) => {}
            Err(Failure::Error(e)) => {
                println!("mv: {}: {e}", n.path);
                failed = true;
            }
            Err(Failure::Stopped) => {
                println!("mv: stopped");
                std::process::exit(130);
            }
        }
    }
    std::process::exit(failed as i32);
}
