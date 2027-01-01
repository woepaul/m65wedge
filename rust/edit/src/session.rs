// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! All about the text, for the way back after F9 has run a program: numbers and byte strings, one after the other
use crate::text::Place;

pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn number(&mut self, n: usize) {
        self.0.extend_from_slice(&(n as u32).to_le_bytes());
    }
    pub fn place(&mut self, p: Place) {
        self.number(p.0);
        self.number(p.1);
    }
    pub fn bytes(&mut self, b: &[u8]) {
        self.number(b.len());
        self.0.extend_from_slice(b);
    }
    pub fn all(&mut self, lines: &[Vec<u8>]) {
        self.number(lines.len());
        lines.iter().for_each(|l| self.bytes(l));
    }
}

/// None: the file isn't whole
pub struct Reader<'a>(pub &'a [u8]);

impl Reader<'_> {
    pub fn number(&mut self) -> Option<usize> {
        let (n, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(u32::from_le_bytes(*n) as usize)
    }
    pub fn place(&mut self) -> Option<Place> {
        Some((self.number()?, self.number()?))
    }
    pub fn bytes(&mut self) -> Option<Vec<u8>> {
        let n = self.number()?;
        let (b, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(b.to_vec())
    }
    pub fn string(&mut self) -> Option<String> {
        String::from_utf8(self.bytes()?).ok()
    }
    pub fn all(&mut self) -> Option<Vec<Vec<u8>>> {
        (0..self.number()?).map(|_| self.bytes()).collect()
    }
}
