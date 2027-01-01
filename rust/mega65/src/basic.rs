// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! BASIC 65, which a program came from and goes back to: what it does next, its function keys, its last error. Texts are bytes in
//! PETSCII, `A` to `Z` for the letters without SHIFT.
use alloc::vec::Vec;

unsafe extern "C" {
    fn basic_type(text: *const u8, length: u32) -> bool;
    fn basic_get_key(key: u8, text: *mut u8, size: u32) -> u32;
    fn basic_set_key(key: u8, text: *const u8, length: u32) -> bool;
    fn basic_has_wedge() -> bool;
    fn basic_error(statement: *mut u16) -> u8;
    fn dos_default_unit() -> u8;
}

/// BASIC types this after the end of the program: `b"RUN\"HELLO\",U13\r"`. Call it last. False: too long (240 characters, with the texts
/// of all function keys, which have about 80 at first)
pub fn type_after(text: &[u8]) -> bool {
    unsafe { basic_type(text.as_ptr(), text.len() as u32) }
}
/// The text of a function key: 1 to 14, 15 HELP, 16 SHIFT+RUN
pub fn key(key: u8) -> Vec<u8> {
    assert!((1..=16).contains(&key));
    let mut text = Vec::with_capacity(240);
    unsafe {
        let n = basic_get_key(key, text.as_mut_ptr(), 240);
        text.set_len(n as usize);
    }
    text
}
/// It stays after the end of the program. False: no room
pub fn set_key(key: u8, text: &[u8]) -> bool {
    assert!((1..=16).contains(&key));
    unsafe { basic_set_key(key, text.as_ptr(), text.len() as u32) }
}
/// m65wedge is loaded: BASIC has unit 13 and `!NAME`
pub fn has_wedge() -> bool {
    unsafe { basic_has_wedge() }
}

/// Where names without a drive are: 13, the card, or another one after `SET DEF`. (`current_dir` is the card's folder in any case)
pub fn default_unit() -> u8 {
    unsafe { dos_default_unit() }
}

/// Why the last BASIC program stopped
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Error {
    /// 30 is BREAK, the stop key
    pub number: u8,
    /// The address in front of the statement: a `:`, or the 0 before a line. The program began at $2001
    pub statement: u16,
}
/// Only if this program was started with `!NAME`, and nothing else has run since then
pub fn last_error() -> Option<Error> {
    let mut statement = 0;
    let number = unsafe { basic_error(&mut statement) };
    (number != 0).then_some(Error { number, statement })
}
