// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Packs with Deflate (RFC 1951): blocks of 32 KB, each with codes of its own, or stored if that is shorter.
use crate::Error;
use crate::inflate::{DISTANCE_BITS, DISTANCES, LENGTH_BITS, LENGTHS, LONGEST, ORDER, WINDOW};

const BLOCK: usize = 32768;
/// Shorter repetitions aren't worth it
const SHORTEST: usize = 3;
const HASH_BITS: u32 = 14;
/// How many places with the same hash are tried
const TRIES: u32 = 16;
/// Good enough to not try the next place, too
const GOOD: usize = 24;

struct Writer<W> {
    bits: u32,
    count: u8,
    out: Vec<u8>,
    packed: u32,
    write: W,
}
impl<W: FnMut(&[u8]) -> Result<(), Error>> Writer<W> {
    /// Up to 16 bits
    #[inline(always)]
    fn put(&mut self, value: u16, n: u8) {
        self.bits |= (value as u32) << self.count;
        self.count += n;
        if self.count >= 16 {
            let n = self.out.len();
            debug_assert!(n + 2 <= self.out.capacity());
            // SAFETY: `out` has room for BLOCK + 1024 bytes and is empty at the beginning of a block. `block` takes the shortest way, so what is
            // written here is never more than a stored block: BLOCK + LONGEST bytes of data and 5 more.
            unsafe {
                self.out.as_mut_ptr().add(n).cast::<u16>().write_unaligned((self.bits as u16).to_le());
                self.out.set_len(n + 2);
            }
            self.bits >>= 16;
            self.count -= 16;
        }
    }
    /// Zeros up to the next byte
    fn align(&mut self) {
        while self.count > 0 {
            self.out.push(self.bits as u8);
            self.bits >>= 8;
            self.count = self.count.saturating_sub(8);
        }
    }
    fn flush(&mut self) -> Result<(), Error> {
        self.packed += self.out.len() as u32;
        (self.write)(&self.out)?;
        self.out.clear();
        Ok(())
    }
}

/// A Huffman code for symbols with these frequencies
struct Code {
    lengths: Vec<u8>,
    codes: Vec<u16>,
}
impl Code {
    fn new(frequencies: &[u32], longest: usize) -> Code {
        let mut lengths = vec![0u8; frequencies.len()];
        let mut used: Vec<(u32, u16)> = frequencies.iter().enumerate().filter(|f| *f.1 > 0).map(|(i, &f)| (f, i as u16)).collect();
        if used.len() == 1 {
            lengths[used[0].1 as usize] = 1;
        } else if used.len() > 1 {
            used.sort_unstable();
            let mut counts = [0i32; 64];
            for depth in depths(&used) {
                counts[depth.min(63) as usize] += 1;
            }
            // Longer ones than allowed become as long as allowed; then others get longer until there is room for all
            for l in longest + 1..64 {
                counts[longest] += counts[l];
            }
            let mut total: i32 = (1..=longest).map(|l| counts[l] << (longest - l)).sum();
            while total > 1 << longest {
                counts[longest] -= 1;
                let l = (1..longest).rev().find(|&l| counts[l] > 0).unwrap_or(1);
                counts[l] -= 1;
                counts[l + 1] += 2;
                total -= 1;
            }
            // The rarest get the longest codes
            let mut symbols = used.iter().map(|u| u.1);
            for l in (1..=longest).rev() {
                for s in symbols.by_ref().take(counts[l] as usize) {
                    lengths[s as usize] = l as u8;
                }
            }
        }
        let codes = codes(&lengths);
        Code { lengths, codes }
    }
    #[inline(always)]
    fn put<W: FnMut(&[u8]) -> Result<(), Error>>(&self, to: &mut Writer<W>, symbol: usize) {
        to.put(self.codes[symbol], self.lengths[symbol]);
    }
    fn size(&self, frequencies: &[u32]) -> u32 {
        frequencies.iter().zip(&self.lengths).map(|(&f, &l)| f * l as u32).sum()
    }
}
/// The codes for these lengths, with the first bit as the lowest one
fn codes(lengths: &[u8]) -> Vec<u16> {
    let mut next = [0u16; 17];
    for &l in lengths {
        next[l as usize + 1] += (l > 0) as u16;
    }
    for l in 1..15 {
        next[l + 1] = (next[l + 1] + next[l]) << 1;
    }
    lengths
        .iter()
        .map(|&l| {
            if l == 0 {
                return 0;
            }
            let code = next[l as usize];
            next[l as usize] += 1;
            code.reverse_bits() >> (16 - l)
        })
        .collect()
}
/// How deep each of the symbols, sorted by frequency, is in the Huffman tree
fn depths(used: &[(u32, u16)]) -> Vec<u8> {
    // The two rarest are joined again and again; the new nodes come out sorted, too
    let n = used.len();
    let mut weights: Vec<u32> = used.iter().map(|u| u.0).collect();
    let mut parents = vec![0u16; 2 * n - 1];
    let (mut leaf, mut node) = (0, n);
    for new in n..2 * n - 1 {
        let mut weight = 0;
        for _ in 0..2 {
            let i = if node >= new || (leaf < n && weights[leaf] <= weights[node]) { &mut leaf } else { &mut node };
            weight += weights[*i];
            parents[*i] = new as u16;
            *i += 1;
        }
        weights.push(weight);
    }
    let mut depths = vec![0u8; 2 * n - 1];
    for i in (0..2 * n - 2).rev() {
        depths[i] = depths[parents[i] as usize].saturating_add(1);
    }
    depths.truncate(n);
    depths
}

/// The last entry that isn't larger than the value
fn index(table: &[u16], value: usize) -> u8 {
    table.partition_point(|&t| t as usize <= value) as u8 - 1
}

/// Where the last places with the same three bytes were. The numbers are the lower 16 bits of the place: an old one that says nothing any
/// more is found out by comparing the bytes.
struct Places {
    last: Box<[u16; 1 << HASH_BITS]>,
    before: Box<[u16; WINDOW]>,
}
impl Places {
    /// Keeps this place, whose number is `number`, and returns the one before with the same hash. Three bytes are read.
    #[inline(always)]
    unsafe fn add(&mut self, here: *const u8, number: u16) -> u16 {
        unsafe {
            let three = *here as u32 | (*here.add(1) as u32) << 8 | (*here.add(2) as u32) << 16;
            let hash = (three.wrapping_mul(0x9e37_79b1) >> 16) as u16 & ((1 << HASH_BITS) - 1);
            let last = self.last.as_mut_ptr().add(hash as usize);
            let old = *last;
            *last = number;
            *self.before.as_mut_ptr().add((number & (WINDOW - 1) as u16) as usize) = old;
            old
        }
    }

    /// The longest repetition of what is at `here`, if it is longer than `better_than`: its token, or 0. There must be `limit` bytes before
    /// `here` and `longest` from it on; `better_than` is less than `longest`.
    #[inline(never)]
    unsafe fn find(&self, here: *const u8, number: u16, mut place: u16, limit: u16, longest: usize, better_than: usize) -> u32 {
        let (mut best, mut best_distance, mut before) = (better_than, 0, 0u16);
        unsafe {
            let end = here.add(longest);
            let first = *here;
            // The byte that would make it longer decides most often
            let mut decides = *here.add(best);
            for _ in 0..TRIES {
                let distance = number.wrapping_sub(place);
                if distance <= before || distance > limit {
                    break;
                }
                let there = here.sub(distance as usize);
                if *there.add(best) == decides && *there == first {
                    let (mut p, mut q) = (here.add(1), there.add(1));
                    while p != end && *p == *q {
                        p = p.add(1);
                        q = q.add(1);
                    }
                    let n = p.offset_from(here) as usize;
                    if n > best {
                        (best, best_distance) = (n, distance);
                        if n == longest {
                            break;
                        }
                        decides = *here.add(best);
                    }
                }
                before = distance;
                place = *self.before.as_ptr().add((place & (WINDOW - 1) as u16) as usize);
            }
        }
        if best_distance == 0 { 0 } else { best as u32 | (best_distance as u32) << 9 }
    }

    /// The tokens for `start` to `block_end`; the last repetition may go beyond that. A token is a byte (0 to 255), or a length and, above it,
    /// the distance. Returns how many there are, and where it ended. `total`: what was packed before `start`.
    #[inline(never)]
    fn scan(&mut self, data: &[u8], start: usize, block_end: usize, total: u32, tokens: &mut [u32; BLOCK]) -> (usize, usize) {
        assert!(start <= block_end && block_end <= data.len() && block_end - start <= BLOCK);
        let base = (total as u16).wrapping_sub(start as u16);
        // From here on there are no three bytes any more
        let last = data.len().saturating_sub(SHORTEST - 1);
        let (mut at, mut n) = (start, 0);
        let mut waiting = 0; // what was found at the place before
        // SAFETY: `at` is at most `data.len()`, as no repetition goes beyond that; `add` reads three bytes only before `last`. The limit for
        // `find` is at most `at`. Each token stands for at least one byte of the block, so `n` is less than BLOCK.
        unsafe {
            let bytes = data.as_ptr();
            let to = tokens.as_mut_ptr();
            while waiting != 0 || at < block_end {
                let known = (waiting & 511) as usize;
                let mut found = 0;
                if at < last {
                    let here = bytes.add(at);
                    let number = (at as u16).wrapping_add(base);
                    let place = self.add(here, number);
                    if known < GOOD && at < block_end {
                        let limit = at.min(WINDOW) as u16;
                        let distance = number.wrapping_sub(place);
                        let longest = (data.len() - at).min(LONGEST);
                        let better_than = known.max(SHORTEST - 1);
                        if distance != 0 && distance <= limit && longest > better_than {
                            found = self.find(here, number, place, limit, longest, better_than);
                        }
                    }
                }
                if waiting != 0 {
                    if found == 0 {
                        // It began one byte before. This place is entered already
                        *to.add(n) = waiting;
                        n += 1;
                        let next = at + known - 1;
                        for i in at + 1..next.min(last) {
                            self.add(bytes.add(i), (i as u16).wrapping_add(base));
                        }
                        at = next;
                        waiting = 0;
                        continue;
                    }
                    // The next place is better: the byte before it stays alone
                    *to.add(n) = *bytes.add(at - 1) as u32;
                    n += 1;
                }
                waiting = found;
                if found == 0 {
                    *to.add(n) = *bytes.add(at) as u32;
                    n += 1;
                }
                at += 1;
            }
        }
        (n, at)
    }
}

/// Which code a length or distance has, without a search
struct Indexes {
    lengths: [u8; LONGEST + 1],
    /// For distances up to 256, then for (distance - 1) / 128
    distances: [u8; 512],
}
impl Indexes {
    fn new() -> Box<Indexes> {
        let mut all = Box::new(Indexes { lengths: [0; LONGEST + 1], distances: [0; 512] });
        for (i, l) in all.lengths.iter_mut().enumerate().skip(SHORTEST) {
            *l = index(&LENGTHS, i);
        }
        for (i, d) in all.distances.iter_mut().enumerate() {
            *d = index(&DISTANCES, if i < 256 { i + 1 } else { (i - 256) * 128 + 1 });
        }
        all
    }
    #[inline(always)]
    fn length(&self, length: usize) -> usize {
        self.lengths[length] as usize
    }
    #[inline(always)]
    fn distance(&self, distance: usize) -> usize {
        let d = distance as u16 - 1;
        self.distances[if d < 256 { d } else { 256 + (d >> 7) } as usize] as usize
    }
}

/// Not on the stack first
fn zeros<T: Default + Clone, const N: usize>() -> Box<[T; N]> {
    match vec![T::default(); N].into_boxed_slice().try_into() {
        Ok(all) => all,
        Err(_) => unreachable!(),
    }
}

/// `fetch` fills the buffer from its beginning and says how many bytes there are (0: no more); `write` gets the packed bytes.
/// Returns how many there were.
pub fn deflate(mut fetch: impl FnMut(&mut [u8]) -> Result<usize, Error>, write: impl FnMut(&[u8]) -> Result<(), Error>) -> Result<u32, Error> {
    // What was packed (up to WINDOW), the block, and the longest repetition that begins at its end
    let mut data = vec![0u8; WINDOW + BLOCK + LONGEST];
    let (mut start, mut end, mut total, mut is_last) = (0, 0, 0u32, false);
    // After the data and `last`, which are used much more often: the MEGA65's fast memory goes to who comes first
    let mut places = Places { last: zeros(), before: zeros() };
    let mut to = Writer { bits: 0, count: 0, out: Vec::with_capacity(BLOCK + 1024), packed: 0, write };
    let indexes = Indexes::new();
    let mut tokens: Box<[u32; BLOCK]> = zeros();
    loop {
        if start > WINDOW {
            data.copy_within(start - WINDOW..end, 0);
            end -= start - WINDOW;
            start = WINDOW;
        }
        while !is_last && end < start + BLOCK + LONGEST {
            let n = fetch(&mut data[end..start + BLOCK + LONGEST])?;
            end += n;
            is_last = n == 0;
        }
        let all = &data[..end];
        let block_end = end.min(start + BLOCK);
        let is_final = is_last && block_end == end;
        let (n, at) = places.scan(all, start, block_end, total, &mut tokens);
        total = total.wrapping_add((at - start) as u32);
        block(&mut to, &all[start..at], &tokens[..n], is_final, &indexes)?;
        start = at;
        if is_final || (is_last && start == end) {
            if !is_final {
                // The last repetition went over the block's end: an empty block says that this is the end
                to.put(0b011, 3);
                to.put(0, 7);
            }
            to.align();
            to.flush()?;
            return Ok(to.packed);
        }
        to.flush()?;
    }
}

/// Writes a block in the shorter way
fn block<W: FnMut(&[u8]) -> Result<(), Error>>(to: &mut Writer<W>, data: &[u8], tokens: &[u32], is_final: bool, indexes: &Indexes) -> Result<(), Error> {
    let (literals, distances) = &count(tokens, indexes);
    let sum = |n: &[u32], bits: &[u8]| n.iter().zip(bits).map(|(&n, &b)| n * b as u32).sum::<u32>();
    let extra = sum(&literals[257..], &LENGTH_BITS) + sum(distances, &DISTANCE_BITS);
    let (l, d) = (Code::new(literals, 15), Code::new(distances, 15));
    // The lengths of both codes, themselves packed: 16 is "3 to 6 times the one before", 17 and 18 are 3 to 10 and 11 to 138 zeros
    let count = |lengths: &[u8], least: usize| lengths.iter().rposition(|&l| l > 0).map_or(least, |i| least.max(i + 1));
    let (l_count, d_count) = (count(&l.lengths, 257), count(&d.lengths, 1));
    let all: Vec<u8> = l.lengths[..l_count].iter().chain(&d.lengths[..d_count]).copied().collect();
    let mut packed: Vec<(u8, u8, u8)> = Vec::new(); // symbol, value, bits
    let mut i = 0;
    while i < all.len() {
        let mut n = all[i..].iter().take_while(|&&x| x == all[i]).count();
        i += n;
        let value = all[i - 1];
        if value > 0 {
            packed.push((value, 0, 0));
            n -= 1;
        }
        while n >= 3 {
            let (symbol, least, most, bits) = if value > 0 { (16, 3, 6, 2) } else if n < 11 { (17, 3, 10, 3) } else { (18, 11, 138, 7) };
            let now = n.min(most);
            packed.push((symbol, (now - least) as u8, bits));
            n -= now;
        }
        packed.extend((0..n).map(|_| (value, 0, 0)));
    }
    let mut frequencies = [0u32; 19];
    for p in &packed {
        frequencies[p.0 as usize] += 1;
    }
    let c = Code::new(&frequencies, 7);
    let c_count = ORDER.iter().rposition(|&o| c.lengths[o as usize] > 0).map_or(4, |i| (i + 1).max(4));
    let own = 14 + 3 * c_count as u32 + c.size(&frequencies) + packed.iter().map(|p| p.2 as u32).sum::<u32>() + l.size(literals) + d.size(distances) + extra;
    let fixed_l: Vec<u8> = (0..288).map(|i| if i < 144 { 8 } else if i < 256 { 9 } else if i < 280 { 7 } else { 8 }).collect();
    let fixed = literals.iter().zip(&fixed_l).map(|(&f, &l)| f * l as u32).sum::<u32>() + 5 * distances.iter().sum::<u32>() + extra;

    let last = is_final as u16;
    if (data.len() as u32 + 4) * 8 + 7 < own.min(fixed) {
        to.put(last, 3);
        to.align();
        for v in [data.len() as u16, !(data.len() as u16)] {
            to.out.extend_from_slice(&v.to_le_bytes());
        }
        to.out.extend_from_slice(data);
        return Ok(());
    }
    if fixed <= own {
        to.put(last | 2, 3);
        let l = Code { codes: codes(&fixed_l), lengths: fixed_l };
        let d = Code { codes: codes(&[5; 32]), lengths: vec![5; 32] };
        put_tokens(to, tokens, &l, &d, indexes);
        return Ok(());
    }
    to.put(last | 4, 3);
    to.put((l_count - 257) as u16, 5);
    to.put((d_count - 1) as u16, 5);
    to.put((c_count - 4) as u16, 4);
    for &o in &ORDER[..c_count] {
        to.put(c.lengths[o as usize] as u16, 3);
    }
    for (symbol, value, bits) in packed {
        c.put(to, symbol as usize);
        to.put(value as u16, bits);
    }
    put_tokens(to, tokens, &l, &d, indexes);
    Ok(())
}

/// How often each code is needed
#[inline(never)]
fn count(tokens: &[u32], indexes: &Indexes) -> ([u32; 286], [u32; 30]) {
    let (mut literals, mut distances) = ([0; 286], [0; 30]);
    literals[256] = 1;
    for &token in tokens {
        if token < 512 {
            literals[token as usize] += 1;
        } else {
            literals[257 + indexes.length((token & 511) as usize)] += 1;
            distances[indexes.distance((token >> 9) as usize)] += 1;
        }
    }
    (literals, distances)
}

#[inline(never)]
fn put_tokens<W: FnMut(&[u8]) -> Result<(), Error>>(to: &mut Writer<W>, tokens: &[u32], l: &Code, d: &Code, indexes: &Indexes) {
    for &token in tokens {
        if token < 512 {
            l.put(to, token as usize);
            continue;
        }
        let (length, distance) = ((token & 511) as usize, (token >> 9) as usize);
        let i = indexes.length(length);
        l.put(to, 257 + i);
        to.put(length as u16 - LENGTHS[i], LENGTH_BITS[i]);
        let i = indexes.distance(distance);
        d.put(to, i);
        to.put((distance - DISTANCES[i] as usize) as u16, DISTANCE_BITS[i]);
    }
    l.put(to, 256);
}
