// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Unpacks what Deflate has packed (RFC 1951). The input is fetched when it is needed, so nothing has to stop in the middle of a code;
//! that makes it much faster here than the general unpackers. The data is untrusted: each code and distance is checked.
use crate::Error;

/// How far back a copy may reach
pub const WINDOW: usize = 32768;
/// The longest copy
pub const LONGEST: usize = 258;
/// What the input always has behind `at`: as much as a length and a distance with their extra bits can take (four times 2 bytes)
const AHEAD: usize = 8;
/// Zeros behind the end of all data. A round of `packed` may begin up to 5 bytes behind it, with the last bits still unused.
const ZEROS: usize = 16;
/// The buffer for `inflate` needs this at least
pub const LEAST_BUFFER: usize = 64;
/// Codes up to this length are found with one look into a table, the few longer ones bit by bit
const FAST: u32 = 10;

fn damaged<T>() -> Result<T, Error> {
    Err(Error::Bad("its data is damaged".into()))
}

/// The packed bytes, from the lowest bit of the first one on
struct Input<'a, F> {
    bits: u32,
    /// How many of them are there; the others are 0
    count: u8,
    buffer: &'a mut [u8],
    at: usize,
    /// Up to here it is data, then come zeros
    end: usize,
    is_last: bool,
    fetch: F,
}
impl<F: FnMut(&mut [u8]) -> Result<usize, Error>> Input<'_, F> {
    /// Fetches more if less than AHEAD bytes are left. At the end of the data zeros follow; an error if they were used already.
    fn refill(&mut self) -> Result<(), Error> {
        while !self.is_last && self.end < self.at + AHEAD {
            self.buffer.copy_within(self.at..self.end, 0);
            self.end -= self.at;
            self.at = 0;
            let room = self.buffer.len() - ZEROS;
            let n = (self.fetch)(&mut self.buffer[self.end..room])?;
            self.end += n;
            if n == 0 {
                self.is_last = true;
                self.buffer[self.end..self.end + ZEROS].fill(0);
            }
        }
        if self.at > self.end + 4 || (self.at > self.end && (self.at - self.end) * 8 > self.count as usize) { damaged() } else { Ok(()) }
    }
    /// Up to 16 bits
    fn take(&mut self, n: u8) -> Result<u32, Error> {
        if self.count < 16 {
            if self.at + AHEAD > self.end {
                self.refill()?;
            }
            self.bits |= (u16::from_le_bytes([self.buffer[self.at], self.buffer[self.at + 1]]) as u32) << self.count;
            self.at += 2;
            self.count += 16;
        }
        let value = self.bits & ((1 << n) - 1);
        self.bits >>= n;
        self.count -= n;
        Ok(value)
    }
    fn symbol(&mut self, codes: &Codes) -> Result<u16, Error> {
        self.take(0)?;
        let entry = codes.find(self.bits);
        if entry == 0 {
            return damaged();
        }
        self.take((entry >> 9) as u8)?;
        Ok(entry & 511)
    }
}

/// A Huffman code
struct Codes {
    /// For the next FAST bits: the symbol (9 bits), and above it the length of its code. 0: it is longer, or there is none.
    fast: [u16; 1 << FAST],
    counts: [u16; 16],
    symbols: [u16; 288],
}
impl Codes {
    fn new() -> Box<Codes> {
        Box::new(Codes { fast: [0; 1 << FAST], counts: [0; 16], symbols: [0; 288] })
    }
    #[inline(always)]
    fn find(&self, bits: u32) -> u16 {
        match self.fast[(bits & ((1 << FAST) - 1)) as usize] {
            0 => self.find_long(bits),
            entry => entry,
        }
    }
    /// 0: there is no such code
    #[cold]
    #[inline(never)]
    fn find_long(&self, mut bits: u32) -> u16 {
        // The codes of one length are numbers in a row, and their symbols are, too
        let (mut code, mut first, mut index) = (0, 0, 0);
        for length in 1..16u16 {
            code |= bits as u16 & 1;
            bits >>= 1;
            let count = self.counts[length as usize];
            if code < first + count {
                return self.symbols[(index + code - first) as usize] | length << 9;
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        0
    }
    fn set(&mut self, lengths: &[u8]) -> Result<(), Error> {
        self.fast.fill(0);
        self.counts.fill(0);
        for &l in lengths {
            self.counts[l as usize & 15] += 1;
        }
        self.counts[0] = 0;
        // More codes than there can be?  (Fewer are allowed: a file with one distance)
        let (mut left, mut code) = (1i32, 0u16);
        let (mut index, mut next) = ([0u16; 16], [0u16; 16]);
        for l in 1..16 {
            left = left * 2 - self.counts[l] as i32;
            if left < 0 {
                return damaged();
            }
            next[l] = code;
            code = code.wrapping_add(self.counts[l]) << 1;
            index[l] = index[l - 1] + self.counts[l - 1];
        }
        for (symbol, &l) in lengths.iter().enumerate() {
            let l = l as usize & 15;
            if l == 0 {
                continue;
            }
            self.symbols[index[l] as usize] = symbol as u16;
            index[l] += 1;
            if l as u32 <= FAST {
                // Its first bit is the lowest one in the input
                let from = next[l].reverse_bits() >> (16 - l);
                let entry = symbol as u16 | (l as u16) << 9;
                for place in (from as usize..1 << FAST).step_by(1 << l) {
                    self.fast[place] = entry;
                }
            }
            next[l] += 1;
        }
        Ok(())
    }
}

pub static LENGTHS: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
pub static LENGTH_BITS: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
pub static DISTANCES: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
pub static DISTANCE_BITS: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

/// In which order the lengths of the code for code lengths are stored
pub static ORDER: [u8; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// What is unpacked: the last WINDOW bytes stay for copies, and behind `FULL` one copy has room, so nothing has to wrap around.
struct Output<W> {
    all: Vec<u8>,
    at: usize,
    /// From here on it isn't written yet
    new: usize,
    write: W,
}
const FULL: usize = 2 * WINDOW;
impl<W: FnMut(&[u8]) -> Result<(), Error>> Output<W> {
    fn flush(&mut self) -> Result<(), Error> {
        (self.write)(&self.all[self.new..self.at])?;
        if self.at > WINDOW {
            self.all.copy_within(self.at - WINDOW..self.at, 0);
            self.at = WINDOW;
        }
        self.new = self.at;
        Ok(())
    }
}

/// `fetch` fills the buffer from its beginning and says how many bytes there are (0: no more); `write` gets what is unpacked, piece by piece.
pub fn inflate(buffer: &mut [u8], fetch: impl FnMut(&mut [u8]) -> Result<usize, Error>, write: impl FnMut(&[u8]) -> Result<(), Error>) -> Result<(), Error> {
    assert!(buffer.len() >= LEAST_BUFFER);
    let mut input = Input { bits: 0, count: 0, buffer, at: 0, end: 0, is_last: false, fetch };
    let mut output = Output { all: vec![0; FULL + LONGEST + 4], at: 0, new: 0, write };
    let (mut codes, mut distances) = (Codes::new(), Codes::new());
    loop {
        let head = input.take(3)?;
        match head >> 1 {
            0 => stored(&mut input, &mut output)?,
            1 => {
                let mut lengths = [8; 288];
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                codes.set(&lengths)?;
                distances.set(&[5; 30])?;
                packed(&mut input, &mut output, &codes, &distances)?;
            }
            2 => {
                read_codes(&mut input, &mut codes, &mut distances)?;
                packed(&mut input, &mut output, &codes, &distances)?;
            }
            _ => return damaged(),
        }
        if head & 1 != 0 {
            input.refill()?; // (were there enough bits?)
            return output.flush();
        }
    }
}

fn stored<F: FnMut(&mut [u8]) -> Result<usize, Error>, W: FnMut(&[u8]) -> Result<(), Error>>(input: &mut Input<F>, output: &mut Output<W>) -> Result<(), Error> {
    input.take(input.count & 7)?;
    let length = input.take(16)?;
    if length ^ input.take(16)? != 0xffff {
        return damaged();
    }
    // What is in `bits` goes back
    input.at -= input.count as usize / 8;
    (input.bits, input.count) = (0, 0);
    let mut left = length as usize;
    while left > 0 {
        input.refill()?;
        let n = left.min(input.end.saturating_sub(input.at)).min(FULL - output.at);
        if n == 0 && output.at < FULL {
            return damaged();
        }
        output.all[output.at..output.at + n].copy_from_slice(&input.buffer[input.at..input.at + n]);
        input.at += n;
        output.at += n;
        left -= n;
        if output.at == FULL {
            output.flush()?;
        }
    }
    Ok(())
}

/// The codes of a block, up to its end. This is where the time goes: all that is needed for each byte is in variables.
#[inline(never)]
fn packed<F: FnMut(&mut [u8]) -> Result<usize, Error>, W: FnMut(&[u8]) -> Result<(), Error>>(input: &mut Input<F>, output: &mut Output<W>, codes: &Codes, distances: &Codes) -> Result<(), Error> {
    loop {
        // `take` may have left less than that
        input.refill()?;
        if output.at >= FULL {
            output.flush()?;
        }
        let (mut bits, mut count) = (input.bits, input.count);
        let (base, start) = (input.buffer.as_ptr(), output.all.as_mut_ptr());
        #[cfg(debug_assertions)]
        let (input_end, output_end) = (input.buffer.as_ptr_range().end, output.all.as_ptr_range().end);
        // SAFETY: a round begins with AHEAD bytes of input (data, or zeros at its end) and reads 8 at most; and it begins below FULL and
        // writes LONGEST + 3 bytes at most. A copy reads from the beginning of the output on, which is checked.
        let (is_end, at, to) = unsafe {
            let last = base.add(input.end.max(input.at + 1) - if input.is_last { 0 } else { AHEAD });
            let full = start.add(FULL);
            let (mut at, mut to) = (base.add(input.at), start.add(output.at));
            macro_rules! fill {
                () => {
                    if count < 16 {
                        bits |= (at.cast::<u16>().read_unaligned() as u32) << count;
                        at = at.add(2);
                        count += 16;
                    }
                };
            }
            macro_rules! drop {
                ($n:expr) => {
                    let n: u8 = $n;
                    bits >>= n;
                    count -= n;
                };
            }
            macro_rules! extra {
                ($n:expr) => {{
                    let n: u8 = $n;
                    let value = bits as u16 & ((1u16 << n) - 1);
                    drop!(n);
                    value
                }};
            }
            loop {
                if at > last || to >= full {
                    break (false, at, to);
                }
                #[cfg(debug_assertions)]
                assert!(input_end.offset_from(at) >= 8 && output_end.offset_from(to) >= LONGEST as isize + 3);
                fill!();
                let entry = codes.find(bits);
                drop!((entry >> 9) as u8);
                if entry & 256 == 0 {
                    if entry == 0 {
                        return damaged();
                    }
                    to.write(entry as u8);
                    to = to.add(1);
                    continue;
                }
                let i = entry as u8;
                if i == 0 {
                    break (true, at, to);
                }
                let i = (i - 1) as usize;
                if i >= LENGTHS.len() {
                    return damaged();
                }
                let mut length = LENGTHS[i];
                if LENGTH_BITS[i] != 0 {
                    fill!(); // (a code of 15 bits and 5 more)
                    length += extra!(LENGTH_BITS[i]);
                }
                fill!();
                let entry = distances.find(bits);
                drop!((entry >> 9) as u8);
                let i = entry as u8 as usize;
                if entry == 0 || i >= DISTANCES.len() {
                    return damaged();
                }
                let mut distance = DISTANCES[i];
                if DISTANCE_BITS[i] != 0 {
                    fill!();
                    distance += extra!(DISTANCE_BITS[i]);
                }
                if distance as usize > to.offset_from_unsigned(start) {
                    return damaged();
                }
                let mut from = to.sub(distance as usize);
                let end = to.add(length as usize);
                if distance >= 4 {
                    // (Up to 3 bytes too many, which are written over later)
                    loop {
                        to.cast::<u32>().write_unaligned(from.cast::<u32>().read_unaligned());
                        to = to.add(4);
                        from = from.add(4);
                        if to >= end {
                            break;
                        }
                    }
                    to = end;
                } else {
                    // It repeats what it writes
                    while to < end {
                        to.write(from.read());
                        to = to.add(1);
                        from = from.add(1);
                    }
                }
            }
        };
        (input.bits, input.count) = (bits, count);
        // SAFETY: both are in their buffers
        unsafe {
            input.at = at.offset_from_unsigned(base);
            output.at = to.offset_from_unsigned(start);
        }
        if is_end {
            return Ok(());
        }
    }
}

/// The codes of a block, which are packed themselves
fn read_codes<F: FnMut(&mut [u8]) -> Result<usize, Error>>(input: &mut Input<F>, codes: &mut Codes, distances: &mut Codes) -> Result<(), Error> {
    let count = input.take(5)? as usize + 257;
    let all = count + input.take(5)? as usize + 1;
    let known = input.take(4)? as usize + 4;
    if count > 286 || all - count > 30 {
        return damaged();
    }
    let mut lengths = [0u8; 320];
    for &i in &ORDER[..known] {
        lengths[i as usize] = input.take(3)? as u8;
    }
    codes.set(&lengths[..19])?;
    lengths.fill(0);
    let mut i = 0;
    while i < all {
        let symbol = input.symbol(codes)?;
        let (value, n) = match symbol {
            0..16 => (symbol as u8, 1),
            16 if i == 0 => return damaged(),
            16 => (lengths[i - 1], 3 + input.take(2)? as usize),
            17 => (0, 3 + input.take(3)? as usize),
            _ => (0, 11 + input.take(7)? as usize),
        };
        if i + n > all {
            return damaged();
        }
        lengths[i..i + n].fill(value);
        i += n;
    }
    // Without a code for its end a block has none
    if lengths[256] == 0 {
        return damaged();
    }
    codes.set(&lengths[..count])?;
    distances.set(&lengths[count..all])
}
