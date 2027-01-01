// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Deletes files, and with -r folders with all in them: !RM [-rfv] NAME...
use std::{fs, io};
use tools::*;

#[cfg(target_os = "mega65")]
mega65::usage!("-f -r -v --help *");

const HELP: &str = "Usage: rm [-rfv] NAME...
  -r  folders, too, with all in them
  -f  don't ask, also write-protected files,
      and no error if there is no such file
  -v  show each name
It asks before it deletes a folder or
several files. Nothing brings them back.";

struct Tool {
    force: bool,
    verbose: bool,
    failed: bool,
}

impl Tool {
    fn fail(&mut self, path: &str, e: &str) {
        println!("rm: {path}: {e}");
        self.failed = true;
    }
    /// Err: stopped
    fn delete(&mut self, path: &str, e: &Entry) -> Result<(), ()> {
        if machine::stopped() {
            return Err(());
        }
        if e.is_read_only && !self.force {
            self.fail(path, "write-protected (-f deletes it)");
            return Ok(());
        }
        let done = if e.is_folder {
            match list(path) {
                Ok(all) => {
                    for e in &all {
                        self.delete(&join(path, &e.name), e)?;
                    }
                    fs::remove_dir(real(path))
                }
                Err(e) => Err(e),
            }
        } else {
            fs::remove_file(real(path))
        };
        match done {
            Ok(()) if self.verbose => println!("{path}"),
            Ok(()) => {}
            Err(e) => self.fail(path, &reason(&e)),
        }
        Ok(())
    }
}

fn main() {
    let a = arguments("rm", "r=recursive R=recursive f=force v=verbose", HELP);
    if a.names.is_empty() {
        println!("{HELP}");
        std::process::exit(2);
    }
    let recursive = a.has('r') || a.has('R');
    let mut tool = Tool { force: a.has('f'), verbose: a.has('v'), failed: false };
    // With -f, what isn't there is fine
    let names: Vec<String> = a.names.into_iter().filter(|n| !(tool.force && !n.contains(['*', '?']) && info(n).is_err_and(|e| e.kind() == io::ErrorKind::NotFound))).collect();
    let (mut all, failed) = expand("rm", &names);
    tool.failed = failed;
    all.retain(|n| match undeletable(n, recursive) {
        None => true,
        Some(why) => {
            tool.fail(&n.path, why);
            false
        }
    });
    let folders = all.iter().filter(|n| n.entry.is_folder).count();
    let files = all.len() - folders;
    if !tool.force && (folders > 0 || files > 1) {
        for n in all.iter().take(8) {
            println!("{}{}", n.path, if n.entry.is_folder { "/" } else { "" });
        }
        if all.len() > 8 {
            println!("... and {} more", all.len() - 8);
        }
        let s = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        let what = match (files, folders) {
            (f, 0) => s(f, "file"),
            (0, d) => format!("{} with all in {}", s(d, "folder"), if d == 1 { "it" } else { "them" }),
            (f, d) => format!("{} and {} with all in {}", s(f, "file"), s(d, "folder"), if d == 1 { "it" } else { "them" }),
        };
        if !machine::ask(&format!("Delete {what}?")) {
            std::process::exit(1);
        }
    }
    for n in &all {
        if tool.delete(&n.path, &n.entry).is_err() {
            println!("rm: stopped");
            std::process::exit(130);
        }
    }
    std::process::exit(tool.failed as i32);
}
