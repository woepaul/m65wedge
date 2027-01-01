// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Shows the current folder: !PWD. That of the default drive (SET DEF, !CD 8:); a disk's folders can't be asked for, so of a drive only the number.
#![no_std]
#![no_main]
use core::ffi::{CStr, c_char};
use mega65::println;

mega65::usage!("--help");

unsafe extern "C" {
    fn getcwd(to: *mut c_char, size: usize) -> *mut c_char;
    fn dos_default_unit() -> u8;
    fn __command_line(arguments: *mut *const *const c_char) -> i32;
}
const CARD: u8 = 13;

mega65::main!(main);
fn main() {
    let mut arguments = core::ptr::null();
    if unsafe { __command_line(&mut arguments) } > 1 {
        println!("Usage: pwd\nShows the current folder, where names\nwithout a drive are looked for.\n!cd changes it: !cd /games, !cd 8:");
        return;
    }
    let unit = unsafe { dos_default_unit() };
    if unit != CARD {
        println!("{unit}:");
        return;
    }
    let mut path = [0 as c_char; 512];
    // SAFETY: with a 0 at its end if it isn't null
    match unsafe { getcwd(path.as_mut_ptr(), path.len()).as_ref() } {
        Some(p) => println!("{}", unsafe { CStr::from_ptr(p) }.to_str().unwrap_or("?")),
        None => println!("The SD card can't be read."),
    }
}
