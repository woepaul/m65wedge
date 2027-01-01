// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! The keyboard, directly from the hardware's queue
unsafe extern "C" {
    fn key_get() -> i32;
    fn key_wait() -> i32;
    fn key_flush();
    fn key_modifiers_now() -> u32;
    fn key_is_down(number: u32) -> bool;
    fn key_stop_is_down() -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    /// Also '\n', '\t', '\u{8}' (INST/DEL), '\u{1b}' (ESC) and 1 to 26 for CTRL with a letter
    Char(char),
    Up,
    Down,
    Left,
    Right,
    Home,
    Clear,
    Insert,
    BackTab,
    Help,
    Stop,
    /// F1 to F14
    F(u8),
    Other(u32),
}

impl Key {
    /// RUN/STOP or CTRL-C
    pub fn is_stop(self) -> bool {
        matches!(self, Key::Stop | Key::Char('\u{3}'))
    }
    fn new(code: i32) -> Option<Key> {
        Some(match code as u32 {
            0 => return None,
            c @ 1..=0xff => Key::Char(c as u8 as char),
            0x103 => Key::Stop,
            0x10f => Key::BackTab,
            0x111 => Key::Down,
            0x113 => Key::Home,
            0x11d => Key::Right,
            0x11f => Key::Help,
            0x191 => Key::Up,
            0x193 => Key::Clear,
            0x194 => Key::Insert,
            0x19d => Key::Left,
            c @ 0x1f1..=0x1fe => Key::F((c - 0x1f0) as u8),
            c => Key::Other(c),
        })
    }
}

/// The next key that was pressed
pub fn get() -> Option<Key> {
    Key::new(unsafe { key_get() })
}
pub fn wait() -> Key {
    loop {
        if let Some(k) = Key::new(unsafe { key_wait() }) {
            return k;
        }
    }
}
/// Forgets all keys that were pressed until now
pub fn flush() {
    unsafe { key_flush() }
}
/// Held now: 1 and 2 the SHIFT keys, 4 CTRL, 8 MEGA, 16 ALT, 32 NO SCROLL, 64 CAPS LOCK
pub fn modifiers() -> u32 {
    unsafe { key_modifiers_now() }
}
/// For games: is this key held now? The number is column * 8 + row in the keyboard's matrix (MEGA65 Book).
pub fn is_down(number: u32) -> bool {
    unsafe { key_is_down(number) }
}
/// For work that takes long: was RUN/STOP or CTRL-C pressed since the last call? Forgets all other keys. No press is too short for it.
pub fn stop_was_pressed() -> bool {
    let mut stop = false;
    while let Some(key) = get() {
        stop |= key.is_stop();
    }
    stop
}
pub fn stop_is_down() -> bool {
    unsafe { key_stop_is_down() }
}
