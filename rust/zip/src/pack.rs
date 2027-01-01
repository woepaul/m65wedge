// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Writes an archive from its beginning to its end, without going back: a real drive can't do that. So the length and the checksum of a file
//! are behind its data, which every unzip understands.
use crate::{CrcTable, Error, FILE_HEADER, LIST_END, LIST_ENTRY, checksum, crc_table, deflate::deflate};
use std::io;

const BEHIND_DATA: u32 = 0x0807_4b50;

pub struct Packer<W> {
    write: W,
    place: u32,
    list: Vec<u8>,
    count: u16,
    table: Box<CrcTable>,
}
impl<W: FnMut(&[u8]) -> io::Result<()>> Packer<W> {
    pub fn new(write: W) -> Packer<W> {
        Packer { write, place: 0, list: Vec::new(), count: 0, table: crc_table() }
    }

    fn put(&mut self, data: &[u8]) -> Result<(), Error> {
        self.place = match self.place.checked_add(data.len() as u32) {
            Some(p) if p < u32::MAX => p,
            _ => return Err(Error::Bad("the archive would be over 4 GB".into())),
        };
        (self.write)(data).map_err(Error::Output)
    }

    /// `version, flags, method, time` as both headers have them
    fn start(&mut self, name: &str, time: u32, how: u32) -> Result<[u8; 10], Error> {
        if self.count == u16::MAX - 1 || name.len() > 65535 {
            return Err(Error::Bad("too many files".into()));
        }
        self.count += 1;
        let mut same = [0; 10];
        same[0] = 20;
        same[2..6].copy_from_slice(&how.to_le_bytes());
        same[6..].copy_from_slice(&time.to_le_bytes());
        let header = [&FILE_HEADER.to_le_bytes()[..], &same, &[0; 12], &(name.len() as u16).to_le_bytes(), &[0; 2], name.as_bytes()].concat();
        self.put(&header)?;
        Ok(same)
    }
    fn end(&mut self, name: &str, same: [u8; 10], numbers: [u32; 3], attributes: u32, header: u32) {
        let numbers = numbers.map(u32::to_le_bytes).concat();
        // Zeros: more data, comment, part, kind
        for part in [&LIST_ENTRY.to_le_bytes()[..], &[20, 0], &same, &numbers, &(name.len() as u16).to_le_bytes(), &[0; 8], &attributes.to_le_bytes(), &header.to_le_bytes(), name.as_bytes()] {
            self.list.extend_from_slice(part);
        }
    }

    /// `name` without the / at the end
    pub fn folder(&mut self, name: &str, time: u32) -> Result<(), Error> {
        let (name, header) = (format!("{name}/"), self.place);
        let same = self.start(&name, time, 0)?;
        self.end(&name, same, [0; 3], 16, header);
        Ok(())
    }

    /// `fetch` fills a buffer and says how many bytes there are (0: no more). Returns the size and the packed size.
    pub fn file(&mut self, name: &str, time: u32, mut fetch: impl FnMut(&mut [u8]) -> Result<usize, Error>) -> Result<(u32, u32), Error> {
        let header = self.place;
        let same = self.start(name, time, 8 | 8 << 16)?; // sizes behind the data; Deflate
        let table = std::mem::replace(&mut self.table, Box::new([0; 256]));
        let (mut crc, mut size) = (!0, 0u32);
        let packed = deflate(
            |buffer| {
                let n = fetch(buffer)?;
                size = size.checked_add(n as u32).ok_or(Error::Bad("files over 4 GB can't be packed".into()))?;
                crc = checksum(&table, crc, &buffer[..n]);
                Ok(n)
            },
            |data| self.put(data),
        );
        self.table = table;
        let packed = packed?;
        let numbers = [!crc, packed, size];
        self.put(&[BEHIND_DATA, !crc, packed, size].map(u32::to_le_bytes).concat())?;
        self.end(name, same, numbers, 0, header);
        Ok((size, packed))
    }

    /// The list. Without it, it isn't an archive. Returns the archive's length.
    pub fn finish(mut self) -> Result<u32, Error> {
        let (start, list) = (self.place, std::mem::take(&mut self.list));
        self.put(&list)?;
        let count = (self.count as u32) << 16 | self.count as u32;
        let end = [LIST_END, 0, count, list.len() as u32, start].map(u32::to_le_bytes).concat();
        self.put(&end)?;
        self.put(&[0, 0])?;
        Ok(self.place)
    }
}

/// Date and time as archives have it, from the seconds since 1970; before 1980 it is 1980
pub fn dos_time(seconds: u32) -> u32 {
    let (days, s) = (seconds / 86400, seconds % 86400);
    // Counted from March 1st in year 0, so that the day that is there only sometimes comes last
    let days = days + 719_468;
    let era_day = days % 146_097;
    let year_of_era = (era_day - era_day / 1460 + era_day / 36524 - era_day / 146_096) / 365;
    let day_of_year = era_day - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let m = (5 * day_of_year + 2) / 153;
    let (day, month) = (day_of_year - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
    let year = days / 146_097 * 400 + year_of_era + (month <= 2) as u32;
    if year < 1980 {
        return 1 << 21 | 1 << 16;
    }
    (year - 1980) << 25 | month << 21 | day << 16 | (s / 3600) << 11 | (s / 60 % 60) << 5 | s % 60 / 2
}
