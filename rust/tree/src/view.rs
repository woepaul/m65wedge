// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! The MEGA65's screen: scrolling, folders only, fewer levels
use crate::{Options, Output, Part, read, write_tree};
use mega65::pager::{Pager, Text, bar};
use mega65::screen::color::*;
use mega65::{Key, Screen, keys};
use std::io::ErrorKind;
use std::path::Path;
use std::time::{Duration, Instant};

impl Output for Text {
    fn part(&mut self, part: Part) {
        self.set_color(match part {
            Part::Line => GRAY,
            Part::Folder => YELLOW,
            Part::Program => LIGHT_GREEN,
            Part::Disk => CYAN,
            Part::File => WHITE,
            Part::Info => LIGHT_GRAY,
            Part::Error => PINK,
        })
    }
    fn pad(&mut self, column: usize) {
        Text::pad(self, column)
    }
}

pub fn run(mut o: Options, folder: &str) {
    let mut screen = Screen::open();
    let mut last = Instant::now() - Duration::from_secs(1);
    let top = read(Path::new(folder), &mut |path| {
        // Not more often: most folders are small, and are read faster than a line is written
        if last.elapsed() > Duration::from_millis(100) {
            last = Instant::now();
            bar(&mut screen, 0, &format!(" Reading {}   (STOP or CTRL-C ends it)", path.display()), LIGHT_GRAY);
        }
    });
    let top = match top {
        Ok(top) => top,
        Err(e) if e.kind() == ErrorKind::Interrupted => {
            screen.clear();
            drop(screen);
            keys::flush();
            return println!("stopped");
        }
        Err(e) => {
            drop(screen);
            return println!("tree: {folder}: {e}");
        }
    };
    let mut pager = Pager::new(&mut screen, &format!(" tree  {folder}"), " STOP Quit  D Folders  1-9 Levels, 0 All  F7 Size  SPACE");
    loop {
        let mut text = Text::new();
        let _ = write_tree(&top, 80, o, &mut text);
        match pager.key(&text) {
            k if k.is_stop() || matches!(k, Key::Char('q' | 'Q' | '\u{1b}')) => break,
            Key::Char('d' | 'D') => o.folders_only = !o.folders_only,
            Key::Char('0') => o.levels = u32::MAX,
            Key::Char(c @ '1'..='9') => o.levels = c as u32 - '0' as u32,
            _ => continue,
        }
        (pager.top, pager.left) = (0, 0);
    }
    screen.clear();
    drop(screen);
    keys::flush();
}
