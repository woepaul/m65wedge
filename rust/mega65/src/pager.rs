// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! Colored text that is longer than the screen, and scrolling through it.
//!
//! ```no_run
//! use mega65::{Screen, Key, pager::{Pager, Text}, screen::color};
//! use std::fmt::Write;
//! let mut text = Text::new();
//! for i in 0..200 {
//!     text.set_color(color::YELLOW);
//!     write!(text, "{i:4}").unwrap();
//!     text.set_color(color::LIGHT_GRAY);
//!     writeln!(text, "  {}", i * i).unwrap();
//! }
//! let mut screen = Screen::open();
//! let mut pager = Pager::new(&mut screen, " Squares", " Q Quit  Cursor keys, SPACE");
//! while !pager.key(&text).is_stop() {}
//! ```
use crate::alloc::{string::String, vec::Vec};
use crate::keys::{self, Key};
use crate::screen::{Screen, code, color};
use core::fmt::{self, Write};

const BAR: u32 = color::LIGHT_BLUE | color::REVERSE;

/// Lines of characters with colors. Write to it with `write!`.
pub struct Text {
    /// Characters of the font and their colors, all lines behind each other: one allocation instead of one for each line
    cells: Vec<(u8, u8)>,
    /// Where each line ends
    ends: Vec<u32>,
    color: u8,
}

impl Default for Text {
    fn default() -> Text {
        Text::new()
    }
}

impl Text {
    pub const fn new() -> Text {
        Text { cells: Vec::new(), ends: Vec::new(), color: color::LIGHT_GRAY as u8 }
    }
    /// For what is written from now on
    pub fn set_color(&mut self, color: u32) {
        self.color = color as u8;
    }
    /// The number of characters in the line that isn't ended yet
    pub fn column(&self) -> usize {
        self.cells.len() - self.ends.last().map_or(0, |&end| end as usize)
    }
    /// Spaces up to this column
    pub fn pad(&mut self, column: usize) {
        while self.column() < column {
            self.cells.push((b' ', self.color));
        }
    }
    /// Lines, with one that isn't ended yet
    pub fn len(&self) -> usize {
        self.ends.len() + (self.column() != 0) as usize
    }
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty() && self.ends.is_empty()
    }
    fn line(&self, n: usize) -> &[(u8, u8)] {
        let end = |n: usize| self.ends.get(n).map_or(self.cells.len(), |&end| end as usize);
        if n >= self.len() { &[] } else { &self.cells[if n == 0 { 0 } else { end(n - 1) }..end(n)] }
    }
}

impl fmt::Write for Text {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for c in text.chars() {
            if c == '\n' { self.ends.push(self.cells.len() as u32) } else { self.cells.push((code(c), self.color)) }
        }
        Ok(())
    }
}

/// Writes a line of the screen, to its end.
pub fn bar(screen: &mut Screen, y: i32, text: &str, color: u32) {
    let mut chars = text.chars();
    for x in 0..screen.width() {
        screen.put(x, y, chars.next().unwrap_or(' '), color);
    }
}

/// A title, the text, and a line at the bottom
pub struct Pager<'a> {
    pub screen: &'a mut Screen,
    pub title: String,
    pub help: String,
    /// The first line shown
    pub top: usize,
    /// The first column shown
    pub left: usize,
    /// More lines at the bottom that are the program's own
    pub reserved: usize,
}

impl<'a> Pager<'a> {
    pub fn new(screen: &'a mut Screen, title: &str, help: &str) -> Pager<'a> {
        Pager { screen, title: title.into(), help: help.into(), top: 0, left: 0, reserved: 0 }
    }
    /// Lines of text on the screen
    pub fn rows(&self) -> usize {
        self.screen.height() as usize - 2 - self.reserved
    }
    pub fn draw(&mut self, text: &Text) {
        bar(self.screen, 0, &self.title, BAR);
        for row in 0..self.rows() {
            let line = text.line(self.top + row).get(self.left..).unwrap_or(&[]);
            for x in 0..self.screen.width() {
                let (code, color) = line.get(x as usize).copied().unwrap_or((b' ', color::LIGHT_GRAY as u8));
                self.screen.put_code(x, row as i32 + 1, code, color as u32);
            }
        }
        self.draw_status(text);
    }
    fn draw_status(&mut self, text: &Text) {
        let last = (self.top + self.rows()).min(text.len());
        let mut s = String::new();
        let _ = write!(s, "Lines {}-{last} of {} ", (self.top + 1).min(last), text.len());
        let y = self.screen.height() - 1;
        bar(self.screen, y, &self.help, BAR);
        let x = self.screen.width() - s.len() as i32;
        for (x, c) in (x..).zip(s.chars()) {
            self.screen.put(x, y, c, BAR);
        }
    }
    /// Does what KEY means for the text; false: nothing
    pub fn scroll(&mut self, text: &Text, key: Key) -> bool {
        let page = self.rows() - 1;
        let end = text.len().saturating_sub(self.rows());
        let (top, left) = (self.top, self.left);
        match key {
            Key::Up => self.top = top.saturating_sub(1),
            Key::Down => self.top = (top + 1).min(end),
            Key::F(5) => self.top = (top + page).min(end),
            Key::F(6) => self.top = top.saturating_sub(page),
            Key::Home => (self.top, self.left) = (0, 0),
            Key::Clear => self.top = end,
            Key::F(7) => {
                let lines = match self.screen.height() {
                    25 => 35,
                    35 => 50,
                    _ => 25,
                };
                if !self.screen.set_size(80, lines) {
                    self.screen.set_size(80, 50);
                }
                self.top = top.min(text.len().saturating_sub(self.rows()));
                self.draw(text);
                return true;
            }
            _ => return false,
        }
        if (top, left) != (self.top, self.left) {
            self.draw(text);
        }
        true
    }
    /// Shows the text and waits for a key that isn't for scrolling. These are: the cursor keys, SPACE and B (a page), HOME, SHIFT-HOME (the end), F5 and F6 (a page), F7 (the screen's size).
    pub fn key(&mut self, text: &Text) -> Key {
        self.draw(text);
        loop {
            let key = keys::wait();
            let key = match key {
                Key::Char(' ') => Key::F(5),
                Key::Char('b') => Key::F(6),
                Key::Char('\n') => Key::Down,
                Key::Left | Key::Right => {
                    self.left = if key == Key::Left { self.left.saturating_sub(16) } else { self.left + 16 };
                    self.draw(text);
                    continue;
                }
                key => key,
            };
            if !self.scroll(text, key) {
                return key;
            }
        }
    }
}
