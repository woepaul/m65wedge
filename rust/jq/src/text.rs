// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! A filter's results as text for the MEGA65's screen
use crate::filter::{self, Stop};
use crate::value::{Output, Part, Value};
use mega65::pager::Text;
use mega65::screen::color::*;
use std::fmt::Write;
use std::time::Instant;

/// More isn't shown: nobody scrolls through it, and it needs memory.
const MOST_LINES: usize = 5000;

impl Output for Text {
    fn part(&mut self, part: Part) {
        self.set_color(match part {
            Part::Sign => LIGHT_GRAY,
            Part::Key => CYAN,
            Part::Text => LIGHT_GREEN,
            Part::Number => YELLOW,
            Part::Word => ORANGE,
        })
    }
}

/// Writes to the text until it's long enough or the user wants to end: one result can be the whole file.
struct Limited<'a> {
    text: &'a mut Text,
    why: Option<Stop>,
}

impl Write for Limited<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.text.write_str(s)?;
        if s.starts_with('\n') {
            if self.text.len() > MOST_LINES {
                self.why = Some(Stop::Enough);
            } else if crate::stopped() {
                self.why = Some(Stop::User);
            }
        }
        if self.why.is_some() { Err(std::fmt::Error) } else { Ok(()) }
    }
}

impl Output for Limited<'_> {
    fn part(&mut self, part: Part) {
        self.text.part(part)
    }
}

/// Milliseconds, shown as seconds
pub struct Seconds(pub u32);

impl std::fmt::Display for Seconds {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let hundredths = (self.0 + 5) / 10;
        write!(f, "{}.{:02} s", hundredths / 100, hundredths % 100)
    }
}

/// The result as text, and what the title says about it. A mistake in the filter: its place.
pub fn result(filter: &str, values: &[Value], text: &mut Text, was_stopped: &mut bool) -> (String, Option<usize>) {
    let filter = match filter::parse(filter) {
        Ok(filter) => filter,
        Err(e) => {
            text.set_color(PINK);
            let _ = write!(text, "{e}");
            return (String::new(), Some(e.at));
        }
    };
    let start = Instant::now();
    let mut count = 0;
    for v in values {
        let done = filter::run(&filter, v, &mut |v| {
            count += 1;
            let mut out = Limited { text: &mut *text, why: None };
            let _ = v.write(Some(0), &mut out).and_then(|()| out.write_str("\n"));
            out.why.map_or(Ok(()), Err)
        });
        let why = match done {
            Ok(()) => continue,
            Err(Stop::Error(e)) => e,
            Err(Stop::User) => {
                *was_stopped = true;
                "stopped".into()
            }
            Err(Stop::Enough) => "...and more, which isn't shown".into(),
        };
        text.set_color(PINK);
        if text.column() != 0 {
            let _ = text.write_str("\n");
        }
        let _ = text.write_str(&why);
        break;
    }
    (format!("{count} result{} in {}", if count == 1 { "" } else { "s" }, Seconds(start.elapsed().as_millis() as u32)), None)
}
