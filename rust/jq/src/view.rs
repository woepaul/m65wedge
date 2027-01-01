// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! The MEGA65's screen: the result, and below it the filter, which can be changed all the time
use crate::filter;
use crate::text::{Seconds, result};
use crate::value::{self, Output, Part, Value};
use mega65::pager::{Pager, Text, bar};
use mega65::screen::color::*;
use mega65::tui::Tui;
use mega65::{Key, Screen, keys};
use std::fmt::Write;
use std::time::Instant;

fn choose(file: &mut String) -> bool {
    Tui::open(25).choose_file("Open", "~O~pen", file, &[".json"])
}

pub fn run(file: Option<String>, filter: String) {
    let asked = file.is_none();
    let mut file = file.unwrap_or_else(|| "13:".into());
    if asked && !choose(&mut file) {
        return;
    }
    let mut line = Line { at: filter.chars().count(), text: filter.chars().collect() };
    loop {
        let mut screen = Screen::open();
        bar(&mut screen, 0, &format!(" Reading {file}"), LIGHT_GRAY);
        let start = Instant::now();
        let json = match std::fs::read(&file) {
            Ok(json) => json,
            Err(e) => {
                drop(screen);
                return println!("jq: {file}: {e}");
            }
        };
        let (size, read) = (json.len(), start.elapsed().as_millis() as u32);
        let start = Instant::now();
        let values = value::read(&json);
        let parsed = start.elapsed().as_millis() as u32;
        drop(json);
        let title = format!(" jq  {file}  {} KiB in {}", (size as u32).div_ceil(1024), Seconds(read + parsed));
        match values {
            Ok(values) => {
                let end = show(&mut screen, &title, &values, &mut line);
                screen.clear();
                drop(screen);
                keys::flush();
                if end || !choose(&mut file) {
                    return;
                }
            }
            Err(e) => {
                drop(screen);
                return println!("jq: {file}: {e}");
            }
        }
    }
}

/// The text of the filter
struct Line {
    text: Vec<char>,
    at: usize,
}

impl Line {
    /// Changes it; false: KEY means nothing here
    fn key(&mut self, key: Key) -> bool {
        match key {
            Key::Char('\u{8}') if self.at > 0 => {
                self.at -= 1;
                self.text.remove(self.at);
            }
            Key::Char(c) if c >= ' ' => {
                self.text.insert(self.at, c);
                self.at += 1;
            }
            Key::Left => self.at = self.at.saturating_sub(1),
            Key::Right => self.at = (self.at + 1).min(self.text.len()),
            _ => return false,
        }
        true
    }
    fn draw(&self, screen: &mut Screen) {
        let (y, width) = (screen.height() - 2, screen.width() as usize - 9);
        let first = (self.at + 1).saturating_sub(width);
        bar(screen, y, " Filter", LIGHT_GRAY);
        for (i, c) in self.text.iter().skip(first).take(width).enumerate() {
            screen.put(8 + i as i32, y, *c, WHITE);
        }
        let under = self.text.get(self.at).copied().unwrap_or(' ');
        screen.put(8 + (self.at - first) as i32, y, under, WHITE | REVERSE);
    }
}

/// ESC, RUN/STOP or CTRL-C since the last call. Forgets all other keys.
pub fn end_was_pressed() -> bool {
    let mut end = false;
    while let Some(key) = keys::get() {
        end |= is_end(key);
    }
    end
}

fn is_end(key: Key) -> bool {
    key.is_stop() || key == Key::Char('\u{1b}')
}

/// True: end, false: another file
fn show(screen: &mut Screen, title: &str, values: &[Value], line: &mut Line) -> bool {
    let mut pager = Pager::new(screen, title, " RETURN Filter  HELP Words  F3 Open  F5/F6 Page  STOP Quit");
    pager.reserved = 1;
    let mut is_first = true;
    loop {
        let mut text = Text::new();
        line.draw(pager.screen);
        let mut was_stopped = false;
        let (about, wrong) = result(&line.text.iter().collect::<String>(), values, &mut text, &mut was_stopped);
        // Stopped before anything was there to see: the user wants out, not another filter
        if was_stopped && is_first {
            return true;
        }
        is_first = false;
        pager.title = if about.is_empty() { title.into() } else { format!("{title}  {about}") };
        (pager.top, pager.left) = (0, 0);
        if let Some(at) = wrong {
            line.at = at.min(line.text.len());
        }
        pager.draw(&text);
        loop {
            line.draw(pager.screen);
            match keys::wait() {
                k if is_end(k) => return true,
                Key::Char('\n') => break,
                Key::F(3) => return false,
                Key::Help => {
                    text = help();
                    pager.top = 0;
                    pager.draw(&text);
                }
                k => {
                    if !line.key(k) {
                        pager.scroll(&text, k);
                    }
                }
            }
        }
    }
}

fn help() -> Text {
    let mut text = Text::new();
    let examples = [
        (".games", "what the key holds"),
        (".games[0].name", "the first one's name; [-1] the last one, [2:5] a part"),
        (".games[].name", "of each one"),
        ("A | B", "A's results are B's input"),
        ("A, B", "both"),
        (".games[] | select(.year < 1985)", "some of them; also and, or, not"),
        (".games | sort_by(.year) | map(.name)", "[...] and {name, y: .year} make new ones"),
        ("[.games[].price] | add / length", "+ - * / %, and A // B for null"),
        ("if A then B elif C then D else E end", ""),
        ("\"\\(.name), \\(.year)\"", "text with results in it"),
        (".. | strings", "everything inside"),
    ];
    for (example, about) in examples {
        text.part(Part::Text);
        let _ = write!(text, " {example}");
        text.pad(40);
        text.part(Part::Sign);
        let _ = writeln!(text, "{about}");
    }
    let _ = text.write_str("\n");
    text.part(Part::Key);
    for name in filter::names() {
        if text.column() + name.len() > 78 {
            let _ = text.write_str("\n");
        }
        let _ = write!(text, " {name}");
    }
    text
}
