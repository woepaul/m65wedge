// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Copies files and folders, as cp on Linux and m65.cp: !CP [-rnfv] SOURCE... DEST
use tools::copy::{self, Failure, Options};
use tools::*;

#[cfg(target_os = "mega65")]
mega65::usage!("-f -n -r -v --help *");

const HELP: &str = "Usage: cp [-rnfv] SOURCE... DEST
  -r  folders, too, with all in them
  -n  leave files that exist already
  -f  replace write-protected ones, too
  -v  show each name
Drives: cp 8:* /games, cp game.prg 8:
On a disk, game.prg is the program GAME.
A replaced file stays as it was until the
new one is complete, also after RUN/STOP
(on a real drive it is deleted first).";

fn main() {
    let a = arguments("cp", "r=recursive R=recursive n=no-clobber f=force v=verbose", HELP);
    let o = Options { recursive: a.has('r') || a.has('R'), keep: a.has('n'), force: a.has('f'), verbose: a.has('v') };
    let Some((to, from)) = a.names.split_last().filter(|n| !n.1.is_empty()) else {
        println!("{HELP}");
        std::process::exit(2);
    };
    let (all, mut failed) = expand("cp", from);
    if all.is_empty() {
        std::process::exit(1);
    }
    let into = copy::check_target(to, all.len()).unwrap_or_else(|e| {
        println!("cp: {e}");
        std::process::exit(1)
    });
    for n in &all {
        let done = match copy::target(n, to, into) {
            Ok(target) => copy::copy("cp", n, &target, o),
            Err(e) => Err(Failure::Error(e)),
        };
        match done {
            Ok(good) => failed |= !good,
            Err(Failure::Error(e)) => {
                println!("cp: {}: {e}", n.path);
                failed = true;
            }
            Err(Failure::Stopped) => {
                println!("cp: stopped");
                std::process::exit(130);
            }
        }
    }
    std::process::exit(failed as i32);
}
