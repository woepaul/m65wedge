// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! The text screen, directly in its memory. `println!` writes there, too, while it is open.
use core::fmt;

unsafe extern "C" {
    fn screen_open();
    fn screen_close();
    fn screen_is_ntsc() -> bool;
    fn screen_set_size(width: i32, height: i32) -> bool;
    fn screen_width() -> i32;
    fn screen_height() -> i32;
    fn screen_clear();
    fn screen_set_color(color: u32);
    fn screen_set_background(color: u32);
    fn screen_set_border(color: u32);
    fn screen_goto(x: i32, y: i32);
    fn screen_x() -> i32;
    fn screen_y() -> i32;
    fn screen_putc(c: u8);
    fn screen_clear_line();
    fn screen_put_at(x: i32, y: i32, c: u8, color: u32);
    fn screen_get_at(x: i32, y: i32) -> i32;
    fn screen_show_cursor(show: bool);
}

/// The 16 colors, and attributes to add to them
pub mod color {
    pub const BLACK: u32 = 0;
    pub const WHITE: u32 = 1;
    pub const RED: u32 = 2;
    pub const CYAN: u32 = 3;
    pub const PURPLE: u32 = 4;
    pub const GREEN: u32 = 5;
    pub const BLUE: u32 = 6;
    pub const YELLOW: u32 = 7;
    pub const ORANGE: u32 = 8;
    pub const BROWN: u32 = 9;
    pub const PINK: u32 = 10;
    pub const DARK_GRAY: u32 = 11;
    pub const GRAY: u32 = 12;
    pub const LIGHT_GREEN: u32 = 13;
    pub const LIGHT_BLUE: u32 = 14;
    pub const LIGHT_GRAY: u32 = 15;
    pub const BLINK: u32 = 0x10;
    pub const REVERSE: u32 = 0x20;
    pub const BOLD: u32 = 0x40;
    pub const UNDERLINE: u32 = 0x80;
}

/// The number of a character in the screen's font: ASCII, and PETSCII's graphics for the Unicode characters that look like them. Everything else is '?'.
pub const fn code(c: char) -> u8 {
    match c {
        '\u{0}'..='\u{7f}' => c as u8,
        '█' => 0x80,
        '▀' => 0x82,
        '▌' => 0xa1,
        '▐' => 0x81,
        '▄' => 0xa2,
        '░' | '▒' | '▓' => 0xa6,
        '─' | '━' | '═' | '╌' => 0xc0,
        '│' | '┃' | '║' | '╎' => 0xdd,
        '┌' | '╔' => 0xb0,
        '┐' | '╗' => 0xae,
        '└' | '╚' => 0xad,
        '┘' | '╝' => 0xbd,
        '├' | '╠' => 0xab,
        '┤' | '╣' => 0xb3,
        '┬' | '╦' => 0xb2,
        '┴' | '╩' => 0xb1,
        '┼' | '╬' => 0xdb,
        '╭' => 0xd5,
        '╮' => 0xc9,
        '╰' => 0xca,
        '╯' => 0xcb,
        '╱' => 0xce,
        '╲' => 0xcd,
        '╳' => 0xd6,
        '●' | '•' => 0xd1,
        '○' => 0xd7,
        '♠' => 0xc1,
        '♥' => 0xd3,
        '♣' => 0xd8,
        '♦' => 0xda,
        'π' => 0xde,
        '\u{a0}' => b' ',
        '‘' | '’' | '´' => b'\'',
        '“' | '”' | '„' => b'"',
        '–' | '—' | '‐' | '−' => b'-',
        '…' => b'.',
        _ => b'?',
    }
}

/// The open screen; BASIC's comes back when it is dropped.
pub struct Screen(());

impl Screen {
    /// Takes the screen as it is (80 x 25 or 80 x 50) and clears it: black, with light gray text. Dropping it brings BASIC's colors back.
    pub fn open() -> Screen {
        unsafe { screen_open() };
        Screen(())
    }
    /// 40 or 80 characters in 25, 35 (not with NTSC) or 50 lines. Clears the screen. False: no such size.
    pub fn set_size(&mut self, width: u32, height: u32) -> bool {
        unsafe { screen_set_size(width as i32, height as i32) }
    }
    pub fn width(&self) -> i32 {
        unsafe { screen_width() }
    }
    pub fn height(&self) -> i32 {
        unsafe { screen_height() }
    }
    pub fn is_ntsc(&self) -> bool {
        unsafe { screen_is_ntsc() }
    }
    pub fn clear(&mut self) {
        unsafe { screen_clear() }
    }
    /// From the cursor to the end of the line
    pub fn clear_line(&mut self) {
        unsafe { screen_clear_line() }
    }
    pub fn set_color(&mut self, color: u32) {
        unsafe { screen_set_color(color) }
    }
    pub fn set_background(&mut self, color: u32) {
        unsafe { screen_set_background(color) }
    }
    pub fn set_border(&mut self, color: u32) {
        unsafe { screen_set_border(color) }
    }
    /// Where the next text goes; 0, 0 is the left upper corner.
    pub fn goto(&mut self, x: i32, y: i32) {
        unsafe { screen_goto(x, y) }
    }
    pub fn cursor(&self) -> (i32, i32) {
        unsafe { (screen_x(), screen_y()) }
    }
    pub fn show_cursor(&mut self, show: bool) {
        unsafe { screen_show_cursor(show) }
    }
    /// One place, without moving the cursor. Outside of the screen nothing happens.
    pub fn put(&mut self, x: i32, y: i32, c: char, color: u32) {
        unsafe { screen_put_at(x, y, code(c), color) }
    }
    /// The same with the character's number in the font, see [`code`]
    pub fn put_code(&mut self, x: i32, y: i32, code: u8, color: u32) {
        unsafe { screen_put_at(x, y, code, color) }
    }
    pub fn get(&self, x: i32, y: i32) -> Option<char> {
        u8::try_from(unsafe { screen_get_at(x, y) }).ok().map(char::from)
    }
}

/// `write!(screen, ...)`
impl fmt::Write for Screen {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.chars() {
            unsafe { screen_putc(code(c)) };
        }
        Ok(())
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        unsafe { screen_close() }
    }
}
