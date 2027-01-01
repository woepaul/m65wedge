// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Shows files as text: ASCII, PETSCII, and BASIC programs as listings: !CAT [-np] FILE...
//! Which one it is, `edit` finds out in the same way.
#[path = "../../../edit/src/basic.rs"]
#[allow(dead_code)]
mod basic;
#[path = "../../../edit/src/file.rs"]
#[allow(dead_code)]
mod file;
#[path = "../../../edit/src/petscii.rs"]
#[allow(dead_code)]
mod petscii;
use petscii::Kind;
use tools::*;

#[cfg(target_os = "mega65")]
mega65::usage!("-n -p --help *");

const HELP: &str = "Usage: cat [-np] FILE...
  -n  with the numbers of the lines
  -p  wait after each page (Q ends it)
Shows text, PETSCII and BASIC programs.";

fn main() {
    let a = arguments("cat", "n=number p=pages", HELP);
    if a.names.is_empty() {
        println!("{HELP}");
        std::process::exit(2);
    }
    let (all, mut failed) = expand("cat", &a.names);
    let (mut number, mut shown) = (0, 0);
    for n in &all {
        let why = if n.entry.is_folder {
            Err("this is a folder".into())
        } else {
            let name = if n.entry.kind == b'P' { "x.prg" } else { &n.entry.name };
            std::fs::read(real(&n.path)).map_err(|e| reason(&e)).and_then(|f| file::load(&f, name).map_err(String::from))
        };
        let text = match why {
            Ok(text) => text,
            Err(e) => {
                println!("cat: {}: {e}", n.path);
                failed = true;
                continue;
            }
        };
        let last = text.lines.len() - 1;
        for (i, line) in text.lines.iter().enumerate() {
            // The usual end of a file, not an empty line
            if i == last && line.is_empty() {
                break;
            }
            if machine::stopped() {
                std::process::exit(130);
            }
            if a.has('p') && shown == machine::rows() {
                if !machine::more() {
                    std::process::exit(0);
                }
                shown = 0;
            }
            number += 1;
            shown += 1;
            let line = match text.kind {
                Kind::Ascii => String::from_utf8_lossy(line).into_owned(),
                kind => line.iter().map(|&b| petscii::convert(b, kind, Kind::Ascii) as char).collect(),
            };
            if a.has('n') { println!("{number:5} {line}") } else { println!("{line}") }
        }
    }
    std::process::exit(failed as i32);
}
