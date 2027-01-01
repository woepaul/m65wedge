// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! An editor for ASCII, PETSCII, BASIC and source texts: !EDIT [FILE]
mod asm;
mod basic;
mod code;
mod file;
mod petscii;
mod session;
#[cfg(test)]
mod tests;
mod text;
#[cfg(all(target_os = "mega65", not(test)))]
mod window;

#[cfg(target_os = "mega65")]
mega65::usage!("--help *");

pub const HELP: &str = "Usage: edit [FILE]
Edits texts and BASIC programs.
.PRG  a program: saved as one again
.BAS  a program as text: F9 runs it, too
.SEQ  PETSCII
.ASM .S .A .INC .C .H .CPP .RS
      source text, in color
else  ASCII, or what is in the file
Examples:
  edit readme.txt
  edit 8:game.prg
Inside: F1 shows the keys, F9 runs a BASIC program.";

#[cfg(all(target_os = "mega65", not(test)))]
fn main() {
    match std::env::args().nth(1) {
        Some(a) if a.eq_ignore_ascii_case("--help") => println!("{HELP}"),
        file => window::run(file),
    }
}
#[cfg(not(all(target_os = "mega65", not(test))))]
fn main() {
    println!("{HELP}");
}
