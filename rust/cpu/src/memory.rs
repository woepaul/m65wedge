// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! How fast the fast RAM and the attic RAM are: reading one after the other, copying (as in STREAM), and here and there (as lat_mem_rd of
//! lmbench: each cell has the address of the next one).
use mega65::heap;
use std::ptr::{read_volatile, write_volatile};
use std::time::{Duration, Instant};

const CELLS: usize = 2048; // of 4 bytes
const PASSES: usize = 4; // through all cells, between two looks at the clock
const TIME: Duration = Duration::from_millis(200); // for each of the six numbers

pub struct Speed {
    /// Tenths of MB/s (a million bytes), with 32-bit reads
    pub sequential: u32,
    /// Tenths of MB/s, as memcpy does it, with DMA
    pub copy: u32,
    /// Nanoseconds for a 32-bit read
    pub random: u32,
}

/// Runs it as often as it fits into the time; the microseconds and the rounds
fn time(mut pass: impl FnMut()) -> (u32, u32) {
    let (start, mut rounds) = (Instant::now(), 0);
    loop {
        pass();
        rounds += 1;
        let t = start.elapsed();
        if t >= TIME {
            return (t.as_micros() as u32, rounds);
        }
    }
}

fn rate(bytes: usize, pass: impl FnMut()) -> u32 {
    let (t, rounds) = time(pass);
    (bytes as u64 * rounds as u64 * 10 / t as u64) as u32
}

macro_rules! eight_times {
    ($e:expr) => { $e; $e; $e; $e; $e; $e; $e; $e; };
}

macro_rules! read {
    ($p:ident, $($n:literal)*) => { $(read_volatile($p.add($n));)* };
}

fn speed(cells: &mut [u32]) -> Option<Speed> {
    let first = cells.as_mut_ptr();
    let sequential = rate(PASSES * CELLS * 4, || {
        for _ in 0..PASSES {
            let mut p: *const u32 = first;
            let end = unsafe { p.add(CELLS) };
            while p != end {
                unsafe {
                    read!(p, 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15);
                    p = p.add(16);
                }
            }
        }
    });
    let copy = rate(PASSES * CELLS * 2, || {
        for _ in 0..PASSES {
            let (from, to) = cells.split_at_mut(CELLS / 2);
            std::hint::black_box(to).copy_from_slice(from);
        }
    });
    // Comes to every cell once before it is back: 1229 is 1 more than a multiple of 4, and 1021 is odd. No other address may be in
    // there, so it's read back (the R6's attic RAM can lose a write).
    let next = |i: usize| first as u32 + ((i * 1229 + 1021) % CELLS * 4) as u32;
    let mut lost = CELLS;
    for _ in 0..3 {
        lost = 0;
        for i in 0..CELLS {
            unsafe { write_volatile(first.add(i), next(i)) };
        }
        for i in 0..CELLS {
            lost += (unsafe { read_volatile(first.add(i)) } != next(i)) as usize;
        }
        if lost == 0 {
            break;
        }
    }
    if lost != 0 {
        return None;
    }
    let mut p = first as u32;
    let (t, rounds) = time(|| {
        for _ in 0..PASSES * CELLS / 8 {
            eight_times!(p = unsafe { read_volatile(p as *const u32) });
        }
    });
    std::hint::black_box(p);
    Some(Speed { sequential, copy, random: (t as u64 * 1000 / (rounds as u64 * (PASSES * CELLS) as u64)) as u32 })
}

const ATTIC: usize = 0x8000000;

/// None: there is no such memory, or it doesn't keep what is written
pub fn fast() -> Option<Speed> {
    let mut cells = heap::fast(|| vec![0u32; CELLS]);
    if cells.as_ptr() as usize >= ATTIC { None } else { speed(&mut cells) }
}

pub fn attic() -> Option<Speed> {
    let mut cells = heap::slow(|| vec![0u32; CELLS]);
    if (cells.as_ptr() as usize) < ATTIC { None } else { speed(&mut cells) }
}
