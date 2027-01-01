// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Characters. A text's bytes stay as they are in the file; these functions say how they look, and what a key means.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Also UTF-8, whose bytes stay as they are
    Ascii,
    Petscii,
    /// The listing of a program: ASCII, with $A0-$DF as in PETSCII, '~' for pi, and names such as {clr} for control codes
    Basic,
}

/// The window library's triangle, for the arrow $5F
const ARROW_LEFT: u8 = 18;

/// How a byte looks: a character of the windows' font (ASCII; from $80 on the C64's graphics with their screen codes + $80), and
/// whether it is a control code, shown as a letter in another color. `graphics`: capitals and graphics, not small letters.
pub fn look(b: u8, kind: Kind, graphics: bool) -> (u8, bool) {
    match kind {
        Kind::Ascii => match b {
            0x20..=0x7e => (b, false),
            0..=0x1f => (b | 0x40, true),
            _ => (b'?', true),
        },
        Kind::Basic => match b {
            b'a'..=b'z' if graphics => (b - 0x20, false),
            b'A'..=b'Z' if graphics => (b | 0x80, false),
            b'_' => (ARROW_LEFT, false),
            b'~' => (0xde, false),
            0x20..=0x7e => (b, false),
            _ => look(b, Kind::Petscii, graphics),
        },
        Kind::Petscii => match b {
            0..=0x1f => (b | 0x40, true),
            0x80..=0x9f => (b & 0x1f | 0x40, true),
            b'A'..=b'Z' if !graphics => (b + 0x20, false),
            b'_' => (ARROW_LEFT, false),
            0x20..=0x5f => (b, false),
            0x60..=0x7f => look(b + 0x60, kind, graphics),
            0xc1..=0xda if !graphics => (b - 0x80, false),
            0xa0..=0xdf => (b, false),
            0xff => (0xde, false),
            _ => (b - 0x40, false),
        },
    }
}

/// The byte for a character that was typed: ASCII, or $A0-$DF for the graphics on the keys
pub fn typed(c: u8, kind: Kind) -> Option<u8> {
    Some(match (kind, c) {
        (Kind::Ascii, 0x20..=0x7e) => c,
        (Kind::Ascii, _) => return None,
        (_, b'|') => 0xdd,
        (_, 0xa0..=0xdf) => c,
        (Kind::Basic, 0x20..=0x7e) => c,
        (_, b'a'..=b'z') => c - 0x20,
        (_, b'A'..=b'Z') => c | 0x80,
        (_, b'~') => 0xff,
        (_, 0x20..=0x5f) => c,
        _ => return None,
    })
}

/// The same character in another kind of text, or '?'
pub fn convert(b: u8, from: Kind, to: Kind) -> u8 {
    if from == to {
        return b;
    }
    let plain = match (from, b) {
        (Kind::Petscii, b'A'..=b'Z') => b + 0x20,
        (Kind::Petscii, 0xc1..=0xda) => b - 0x80,
        (Kind::Petscii, 0x61..=0x7a) => b - 0x20,
        (Kind::Petscii, 0xa4) if to == Kind::Ascii => b'_',
        (Kind::Petscii, 0xff) => b'~',
        (Kind::Petscii | Kind::Basic, 0xdd) if to == Kind::Ascii => b'|',
        _ => b,
    };
    match typed(plain, to) {
        Some(b) => b,
        None if plain == b'\t' => b' ',
        None => b'?',
    }
}

/// Whether two bytes are the same letter, if capitals don't matter
pub fn same_letter(a: u8, b: u8, kind: Kind) -> bool {
    let fold = |c: u8| match kind {
        Kind::Petscii if matches!(c, 0xc1..=0xda) => c - 0x80,
        Kind::Petscii => c,
        _ => c.to_ascii_lowercase(),
    };
    fold(a) == fold(b)
}
