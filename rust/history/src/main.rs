// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! The lines typed last in BASIC, which m65wedge brings back with ALT and cursor up: !HISTORY shows them, !HISTORY --SAVE keeps them
//! in a file (HISTORY.TXT in CFG beside this program's folder, or in that), which m65wedge loads the next time it is started.
#![no_std]
#![no_main]
use core::ffi::{CStr, c_char, c_int, c_void};
use mega65::{print, println};

mega65::usage!("--save --help");

unsafe extern "C" {
    fn __command_line(arguments: *mut *const *const c_char) -> c_int;
    fn prg_path(path: *mut c_char, size: u32) -> c_int;
    fn basic_has_wedge() -> bool;
    fn fopen(name: *const c_char, mode: *const c_char) -> *mut c_void;
    fn fwrite(from: *const u8, size: usize, n: usize, file: *mut c_void) -> usize;
    fn fclose(file: *mut c_void) -> c_int;
    static __bank5_copy: u8;
}
// As in apps/m65wedge/u13.h: the driver keeps the lines in the last pages of bank 5, the newest first, each with a 0 behind it
const ST_HISTORY: usize = 0x39ff;
const PAGE: u8 = 0xfc;
const SIZE: usize = 1024;
const NAME: &[u8] = b"HISTORY.TXT\0";

/// While a program runs, bank 5 is in the attic RAM (unmap-basic.S)
fn bank5(offset: usize) -> *const u8 {
    (0x870_0000 + ((&raw const __bank5_copy as usize & 0xff) << 16) + offset) as *const u8
}

/// A line as the screen shows it with small letters
fn show(line: &[u8]) {
    for &c in line {
        print!("{}", match c {
            0x41..=0x5a => (c + 0x20) as char,
            0xc1..=0xda => (c - 0x80) as char,
            0x20..=0x40 | b'[' | b']' => c as char,
            _ => '.', // colors, graphics
        });
    }
    println!();
}

/// Writes the lines to FOLDER/NAME; `path` has the folder in its first `n` characters
fn save(path: &mut [u8; 600], n: usize, folder: &[u8], lines: &[u8]) -> bool {
    path[n..n + folder.len()].copy_from_slice(folder);
    path[n + folder.len()..][..NAME.len()].copy_from_slice(NAME);
    // SAFETY: both names end with 0
    unsafe {
        let file = fopen(path.as_ptr().cast(), c"wb".as_ptr());
        if file.is_null() {
            return false;
        }
        let all = fwrite(lines.as_ptr(), 1, lines.len(), file) == lines.len();
        fclose(file) == 0 && all
    }
}

mega65::main!(main);
fn main() {
    let mut arguments = core::ptr::null();
    let n = unsafe { __command_line(&mut arguments) };
    let argument = if n > 1 { unsafe { CStr::from_ptr(*arguments.add(1)) }.to_bytes() } else { b"" };
    let saves = n == 2 && argument.eq_ignore_ascii_case(b"--save");
    if n > 1 && !saves {
        println!("Usage: history [--save]\nShows the lines typed last in BASIC.\n--save  keeps them: m65wedge has them\n        again when it's started next time");
        return;
    }
    // SAFETY: the copy is there while the program runs
    if !unsafe { basic_has_wedge() && bank5(ST_HISTORY).read_volatile() == PAGE } {
        println!("This needs m65wedge 0.3 or later.");
        return;
    }
    let mut lines = [0u8; SIZE];
    for (i, c) in lines.iter_mut().enumerate() {
        *c = unsafe { bank5((PAGE as usize) << 8 | i).read_volatile() };
    }
    let all = lines.iter().rposition(|&c| c != 0).map_or(0, |last| (last + 2).min(SIZE)); // with the last one's 0
    let lines = &mut lines[..all];
    if !saves {
        // The oldest first, as on Linux
        for line in lines.rsplit(|&c| c == 0) {
            if !line.is_empty() {
                show(line);
            }
        }
        return;
    }
    // Without this command itself
    let command = b"!HISTORY";
    let first = lines.iter().position(|&c| c == 0).unwrap_or(all);
    let own = lines.len() >= command.len() && lines[..command.len()].iter().zip(command).all(|(a, b)| a & 0x7f == *b);
    let lines = &mut lines[if own { (first + 1).min(all) } else { 0 }..];
    let mut count = 0;
    for c in lines.iter_mut() {
        if *c == 0 {
            *c = b'\n';
            count += 1;
        }
    }

    let mut path = [0u8; 600];
    let known = unsafe { prg_path(path.as_mut_ptr().cast(), 512) } >= 0;
    let end = if known { path.iter().position(|&c| c == 0).unwrap_or(0) } else { 0 };
    let folder = path[..end].iter().rposition(|&c| c == b'/' || c == b':').map_or(0, |p| p + 1);
    // CFG beside the folder of the programs, if there is one
    let up = if folder > 1 { path[..folder - 1].iter().rposition(|&c| c == b'/').map_or(0, |p| p + 1) } else { 0 };
    let mut own_folder = [0u8; 600];
    own_folder[..folder].copy_from_slice(&path[..folder]);
    if (up > 0 && save(&mut path, up, b"CFG/", lines)) || save(&mut own_folder, folder, b"", lines) {
        println!("{count} lines saved.");
    } else {
        println!("The lines can't be saved.");
    }
}
