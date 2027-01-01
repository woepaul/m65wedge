// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Zip archives: the list at the end, and the files in front of it, each with a header of its own (PKWARE's APPNOTE.TXT).
//! Everything in an archive is untrusted: sizes, places and names.
mod deflate;
mod inflate;
pub mod pack;
use std::io::{self, Read, Seek, SeekFrom};

const LIST_END: u32 = 0x0605_4b50; // "PK", 5, 6
const LIST_ENTRY: u32 = 0x0201_4b50;
const FILE_HEADER: u32 = 0x0403_4b50;
/// More than this in the list of an archive isn't meant for this machine
const LONGEST_LIST: u32 = 2 << 20;

pub struct Entry {
    /// As in the archive, with / between folders; what isn't ASCII is a _
    pub name: String,
    pub size: u32,
    pub packed: u32,
    pub is_folder: bool,
    method: u16,
    flags: u16,
    crc: u32,
    header: u32,
}

pub struct Archive<R> {
    file: R,
    pub entries: Vec<Entry>,
}

pub enum Error {
    /// What the caller's function said (writing, or RUN/STOP)
    Output(io::Error),
    Bad(String),
}
fn bad<T>(text: &str) -> Result<T, Error> {
    Err(Error::Bad(text.into()))
}
/// An error of reading; the end of the file comes too early in a damaged one
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        Error::Bad(if e.kind() == io::ErrorKind::UnexpectedEof { "the archive is incomplete".into() } else { tools::reason(&e) })
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

impl<R: Read + Seek> Archive<R> {
    pub fn open(mut file: R) -> Result<Archive<R>, Error> {
        let length = file.seek(SeekFrom::End(0))?;
        if length > u32::MAX as u64 {
            return bad("archives over 4 GB can't be read");
        }
        let length = length as u32;
        // The end of the list is 22 bytes, and a comment of up to 64 KB may follow. Usually there is none.
        let mut found = None;
        for tail in [22, 1024, 22 + 65535] {
            let tail = tail.min(length);
            let mut end = vec![0; tail as usize];
            file.seek(SeekFrom::Start((length - tail) as u64))?;
            file.read_exact(&mut end)?;
            let last = end.len().saturating_sub(21);
            found = (0..last).rev().find(|&i| u32_at(&end, i) == LIST_END && i + 22 + u16_at(&end, i + 20) as usize <= end.len()).map(|i| (length - tail + i as u32, end[i..i + 22].to_vec()));
            if found.is_some() || tail == length {
                break;
            }
        }
        let Some((place, end)) = found else { return bad("this isn't a zip archive") };
        let (count, size, start) = (u16_at(&end, 10), u32_at(&end, 12), u32_at(&end, 16));
        if count == 0xffff || size == u32::MAX || start == u32::MAX {
            return bad("zip64 archives can't be read");
        }
        if u16_at(&end, 4) != 0 || u16_at(&end, 8) != count {
            return bad("archives of several parts can't be read");
        }
        // Something may be in front of the archive (a program that unpacks it); its places don't count that then.
        let Some(front) = place.checked_sub(size).and_then(|p| p.checked_sub(start)) else { return bad("the archive is damaged") };
        if size > LONGEST_LIST {
            return bad("too many files");
        }
        let mut list = vec![0; size as usize];
        let mut front = front;
        loop {
            file.seek(SeekFrom::Start((front + start) as u64))?;
            file.read_exact(&mut list)?;
            // Or something is behind the list: zip64's records, also in small archives that were made from a pipe
            if front == 0 || list.is_empty() || list.starts_with(&LIST_ENTRY.to_le_bytes()) {
                break;
            }
            front = 0;
        }
        let mut entries = Vec::new();
        let mut rest = &list[..];
        for _ in 0..count {
            if rest.len() < 46 || u32_at(rest, 0) != LIST_ENTRY {
                return bad("the archive's list is damaged");
            }
            let name_end = 46 + u16_at(rest, 28) as usize;
            let next = name_end + u16_at(rest, 30) as usize + u16_at(rest, 32) as usize;
            if rest.len() < next {
                return bad("the archive's list is damaged");
            }
            let flags = u16_at(rest, 8);
            let name = letters(&rest[46..name_end], flags & 0x800 != 0);
            // 16 in the DOS attributes: a folder, for archives that don't end its name with /
            let is_folder = name.ends_with('/') || (rest[5] == 0 && rest[38] & 16 != 0);
            let Some(header) = u32_at(rest, 42).checked_add(front) else { return bad("the archive's list is damaged") };
            entries.push(Entry { size: u32_at(rest, 24), packed: u32_at(rest, 20), is_folder, method: u16_at(rest, 10), flags, crc: u32_at(rest, 16), header, name });
            rest = &rest[next..];
        }
        Ok(Archive { file, entries })
    }

    /// Unpacks a file: `write` gets it piece by piece. Its length and its checksum are right if this is Ok.
    pub fn unpack(&mut self, index: usize, mut write: impl FnMut(&[u8]) -> io::Result<()>) -> Result<(), Error> {
        let e = &self.entries[index];
        if e.flags & 1 != 0 {
            return bad("it needs a password");
        }
        if e.method != 0 && e.method != 8 {
            return bad("it is packed in a way that isn't known here");
        }
        let mut header = [0; 30];
        self.file.seek(SeekFrom::Start(e.header as u64))?;
        self.file.read_exact(&mut header)?;
        if u32_at(&header, 0) != FILE_HEADER {
            return bad("the archive is damaged");
        }
        self.file.seek(SeekFrom::Current((u16_at(&header, 26) as u32 + u16_at(&header, 28) as u32) as i64))?;

        let table = crc_table();
        let (mut crc, mut size) = (!0, 0u32);
        let mut out = |data: &[u8]| {
            // (Never more than it says, whatever is packed there)
            size = match size.checked_add(data.len() as u32) {
                Some(n) if n <= e.size => n,
                _ => return bad("it is longer than the archive says"),
            };
            crc = checksum(&table, crc, data);
            write(data).map_err(Error::Output)
        };
        let mut left = e.packed;
        let mut buffer = vec![0; 16384];
        if e.method == 0 {
            while left > 0 {
                let n = (left as usize).min(buffer.len());
                self.file.read_exact(&mut buffer[..n])?;
                left -= n as u32;
                out(&buffer[..n])?;
            }
        } else {
            let file = &mut self.file;
            inflate::inflate(
                &mut buffer,
                |buffer| {
                    let n = (left as usize).min(buffer.len());
                    file.read_exact(&mut buffer[..n])?;
                    left -= n as u32;
                    Ok(n)
                },
                out,
            )?;
        }
        if size != e.size || !crc != e.crc {
            return bad("its data is damaged (wrong checksum)");
        }
        Ok(())
    }
}

/// The name as this machine can show and type it. Without UTF-8 the other characters are of an old PC's code page.
fn letters(name: &[u8], is_utf8: bool) -> String {
    let ascii = |c: char| if (' '..='~').contains(&c) { c } else { '_' };
    let name: String = if is_utf8 { String::from_utf8_lossy(name).chars().map(ascii).collect() } else { name.iter().map(|&b| ascii(b as char)).collect() };
    // Some Windows programs write \ instead of /
    if name.contains('/') { name } else { name.replace('\\', "/") }
}

/// Where a file goes below the target folder: its folders and its name. None: the name leads out of the folder, or there is none.
pub fn parts(name: &str) -> Option<Vec<String>> {
    let mut all = Vec::new();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            p => {
                let mut p: String = p.chars().map(|c| if "\"*:<>?\\|".contains(c) { '_' } else { c }).collect();
                if p.ends_with([' ', '.']) {
                    p.pop();
                    p.push('_');
                }
                all.push(p);
            }
        }
    }
    (!all.is_empty()).then_some(all)
}

pub type CrcTable = [u32; 256];
pub fn crc_table() -> Box<CrcTable> {
    let mut table = Box::new([0; 256]);
    for (i, t) in table.iter_mut().enumerate() {
        *t = (0..8).fold(i as u32, |c, _| if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 });
    }
    table
}
pub fn checksum(table: &CrcTable, crc: u32, data: &[u8]) -> u32 {
    data.iter().fold(crc, |c, &b| table[(c as u8 ^ b) as usize] ^ (c >> 8))
}

#[cfg(test)]
mod tests;
