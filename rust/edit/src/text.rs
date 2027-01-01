// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! A text: lines of bytes, with undo and search
use crate::petscii::{Kind, same_letter};
use crate::session::{Reader, Writer};

/// Line and column
pub type Place = (usize, usize);

struct Change {
    at: Place,
    old: Vec<u8>,
    new: Vec<u8>,
    cursor: Place, // before it
    number: u32,
    group: u32,
}

pub struct Text {
    pub lines: Vec<Vec<u8>>, // at least one
    /// Between lines in what is cut, copied and pasted: the byte that can't be in a line
    pub end: u8,
    undo: Vec<Change>,
    redo: Vec<Change>,
    count: u32,
    group: u32,
    saved: u32,
    /// The first line that has changed since someone set it to usize::MAX
    pub changed: usize,
}

impl Text {
    pub fn new(lines: Vec<Vec<u8>>, end: u8) -> Text {
        Text { lines: if lines.is_empty() { vec![vec![]] } else { lines }, end, undo: vec![], redo: vec![], count: 0, group: 0, saved: 0, changed: 0 }
    }
    pub fn is_changed(&self) -> bool {
        self.undo.last().map_or(0, |c| c.number) != self.saved
    }
    pub fn set_saved(&mut self) {
        self.saved = self.undo.last().map_or(0, |c| c.number);
    }
    /// It isn't in a file yet
    pub fn set_unsaved(&mut self) {
        self.saved = u32::MAX;
    }
    /// With what can be undone
    pub fn write(&self, w: &mut Writer) {
        w.all(&self.lines);
        w.number(self.count as usize);
        w.number(self.saved as usize);
        for changes in [&self.undo, &self.redo] {
            w.number(changes.len());
            for c in changes {
                w.place(c.at);
                w.bytes(&c.old);
                w.bytes(&c.new);
                w.place(c.cursor);
                w.number(c.number as usize);
                w.number(c.group as usize);
            }
        }
    }
    pub fn read(r: &mut Reader, end: u8) -> Option<Text> {
        let mut t = Text::new(r.all()?, end);
        (t.count, t.saved) = (r.number()? as u32, r.number()? as u32);
        for changes in [&mut t.undo, &mut t.redo] {
            for _ in 0..r.number()? {
                changes.push(Change { at: r.place()?, old: r.bytes()?, new: r.bytes()?, cursor: r.place()?, number: r.number()? as u32, group: r.number()? as u32 });
            }
        }
        Some(t)
    }
    /// The last place
    pub fn last(&self) -> Place {
        (self.lines.len() - 1, self.lines[self.lines.len() - 1].len())
    }
    pub fn limit(&self, p: Place) -> Place {
        if p.0 >= self.lines.len() { self.last() } else { (p.0, p.1.min(self.lines[p.0].len())) }
    }
    /// One character on; none at the end
    pub fn after(&self, p: Place) -> Place {
        if p.1 < self.lines[p.0].len() {
            (p.0, p.1 + 1)
        } else if p.0 + 1 < self.lines.len() {
            (p.0 + 1, 0)
        } else {
            p
        }
    }
    pub fn before(&self, p: Place) -> Place {
        if p.1 > 0 {
            (p.0, p.1 - 1)
        } else if p.0 > 0 {
            (p.0 - 1, self.lines[p.0 - 1].len())
        } else {
            p
        }
    }
    pub fn copy(&self, from: Place, to: Place) -> Vec<u8> {
        if from.0 == to.0 {
            return self.lines[from.0][from.1..to.1].to_vec();
        }
        let mut all = self.lines[from.0][from.1..].to_vec();
        for line in &self.lines[from.0 + 1..to.0] {
            all.push(self.end);
            all.extend_from_slice(line);
        }
        all.push(self.end);
        all.extend_from_slice(&self.lines[to.0][..to.1]);
        all
    }

    /// Puts `new` in place of a part; returns where it ends
    fn put(&mut self, from: Place, to: Place, new: &[u8]) -> Place {
        let end = self.end;
        self.changed = self.changed.min(from.0);
        if from.0 == to.0 && !new.contains(&end) {
            self.lines[from.0].splice(from.1..to.1, new.iter().copied());
            return (from.0, from.1 + new.len());
        }
        let tail = self.lines[to.0].split_off(to.1);
        let mut parts = new.split(|&c| c == end);
        let first = &mut self.lines[from.0];
        first.truncate(from.1);
        first.extend_from_slice(parts.next().unwrap_or_default());
        self.lines.splice(from.0 + 1..to.0 + 1, parts.map(<[u8]>::to_vec));
        let last = from.0 + new.iter().filter(|&&c| c == end).count();
        let place = (last, self.lines[last].len());
        self.lines[last].extend_from_slice(&tail);
        place
    }

    /// Puts `new` in place of a part, for undo. `cursor`: where it goes with that
    pub fn replace(&mut self, from: Place, to: Place, new: &[u8], cursor: Place) -> Place {
        if from == to && new.is_empty() {
            return from;
        }
        let old = self.copy(from, to);
        let place = self.put(from, to, new);
        self.redo.clear();
        // What is typed in one go is one step
        if let Some(last) = self.undo.last_mut()
            && old.is_empty()
            && last.old.is_empty()
            && new.len() == 1
            && new[0] != self.end
            && !(new[0] == b' ' && last.new.last() != Some(&b' '))
            && last.number != self.saved
            && !last.new.contains(&self.end)
            && (last.at.0, last.at.1 + last.new.len()) == from
        {
            last.new.push(new[0]);
            return place;
        }
        self.count += 1;
        let group = if self.group > 0 { self.group } else { self.count };
        self.undo.push(Change { at: from, old, new: new.to_vec(), cursor, number: self.count, group });
        place
    }
    /// Over what is there, as in overwrite mode: each line from the column of `at` on. Returns where the last one ends
    pub fn put_over(&mut self, at: Place, lines: &[Vec<u8>], cursor: Place) -> Place {
        // Whole lines were copied: there is nothing behind the end of the last one
        let lines = if lines.len() > 1 && lines[lines.len() - 1].is_empty() { &lines[..lines.len() - 1] } else { lines };
        let mut end = at;
        self.begin();
        for (i, new) in (at.0..).zip(lines) {
            if i == self.lines.len() {
                self.replace(self.last(), self.last(), &[self.end], cursor);
            }
            let length = self.lines[i].len();
            end = if length < at.1 && !new.is_empty() {
                let mut all = vec![b' '; at.1 - length];
                all.extend_from_slice(new);
                self.replace((i, length), (i, length), &all, cursor)
            } else {
                self.replace((i, at.1.min(length)), (i, (at.1 + new.len()).min(length)), new, cursor)
            };
        }
        self.finish();
        end
    }
    /// All changes until `finish` are one step
    pub fn begin(&mut self) {
        self.group = self.count + 1;
    }
    pub fn finish(&mut self) {
        self.group = 0;
    }

    fn end_of(&self, at: Place, what: &[u8]) -> Place {
        match what.iter().rposition(|&c| c == self.end) {
            None => (at.0, at.1 + what.len()),
            Some(i) => (at.0 + what.iter().filter(|&&c| c == self.end).count(), what.len() - i - 1),
        }
    }
    /// Where the cursor goes, if there was something
    pub fn undo(&mut self) -> Option<Place> {
        let group = self.undo.last()?.group;
        let mut cursor = (0, 0);
        while let Some(c) = self.undo.pop_if(|c| c.group == group) {
            self.put(c.at, self.end_of(c.at, &c.new), &c.old);
            cursor = c.cursor;
            self.redo.push(c);
        }
        Some(cursor)
    }
    pub fn redo(&mut self) -> Option<Place> {
        let group = self.redo.last()?.group;
        let mut cursor = (0, 0);
        while let Some(c) = self.redo.pop_if(|c| c.group == group) {
            cursor = self.put(c.at, self.end_of(c.at, &c.old), &c.new);
            self.undo.push(c);
        }
        Some(cursor)
    }

    /// The next place with `what`, from `from` on and then from the start
    pub fn find(&self, what: &[u8], from: Place, any_case: bool, kind: Kind) -> Option<Place> {
        let same = |a: &[u8]| if any_case { a.iter().zip(what).all(|(&a, &b)| same_letter(a, b, kind)) } else { a == what };
        let look = |i: usize, from: usize| Some((i, from + self.lines[i].get(from..)?.windows(what.len().max(1)).position(same)?));
        if what.is_empty() {
            return None;
        }
        look(from.0, from.1).or_else(|| (from.0 + 1..self.lines.len()).chain(0..=from.0).find_map(|i| look(i, 0)))
    }
}
