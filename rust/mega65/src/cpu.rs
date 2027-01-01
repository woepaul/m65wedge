// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! The CPU's clock and, on cores that have it, its fast mode. Both are the whole machine's: they stay after the program.
use crate::{peek, poke};

const FAST: u32 = 0xffd3031; // bit 6: 3.5 MHz, and with VFAST 40
const VFAST: u32 = 0xffd3054; // bit 6
const HOT_REGISTERS: u32 = 0xffd305d; // bit 7: a write to an old VIC register sets up the whole picture again
const ERRATA: u32 = 0xffd308f; // from 2 on: the fast mode
const FRAMES: u32 = 0xffd37fa;
const CPU_PORT: u32 = 0x1000_0000; // address 0 (the CPU takes 28 bits), which Rust doesn't let us write
const BIT: u8 = 0x40;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Clock {
    /// As a C64
    Mhz1,
    /// As a C65
    Mhz3_5,
    Mhz40,
}

/// What is set, as BASIC's RSPEED. `POKE 0,65` keeps the CPU at 40 MHz all the same, and can't be read: see `measure`.
pub fn clock() -> Clock {
    match unsafe { (peek(FAST) & BIT, peek(VFAST) & BIT) } {
        (0, _) => Clock::Mhz1,
        (_, 0) => Clock::Mhz3_5,
        _ => Clock::Mhz40,
    }
}

/// As BASIC's SPEED; also ends what `POKE 0,65` does.
pub fn set_clock(clock: Clock) {
    let bit = |on| if on { BIT } else { 0 };
    unsafe {
        let hot = peek(HOT_REGISTERS);
        poke(HOT_REGISTERS, hot & 0x7f);
        poke(VFAST, peek(VFAST) & !BIT | bit(clock == Clock::Mhz40));
        poke(FAST, peek(FAST) & !BIT | bit(clock != Clock::Mhz1));
        poke(HOT_REGISTERS, hot & 0x7f); // nothing of it is left waiting
        poke(HOT_REGISTERS, hot);
        poke(CPU_PORT, 64); // ends POKE 0,65
    }
}

/// The clock the CPU really runs with now, from what it does in a picture. Takes 2 pictures (40 ms).
pub fn measure() -> Clock {
    let frame = || unsafe { peek(FRAMES) };
    let before = frame();
    while frame() == before {}
    let (start, mut rounds) = (frame(), 0u32);
    while frame() == start {
        rounds += 1;
    }
    match rounds { // on the R6 978, 3956 and 31,100 (PAL)
        ..2000 => Clock::Mhz1,
        ..11000 => Clock::Mhz3_5,
        _ => Clock::Mhz40,
    }
}

/// Whether the fast mode is on: fewer cycles for many instructions, at 40 MHz only, and not in every core
pub fn is_fast() -> bool {
    unsafe { peek(ERRATA) >= 2 }
}

/// Whether this core has the fast mode
pub fn can_be_fast() -> bool {
    is_fast() || set_fast(true) && set_fast(false)
}

/// False: this core has no fast mode, and nothing has changed.
pub fn set_fast(on: bool) -> bool {
    unsafe {
        let before = peek(ERRATA);
        poke(ERRATA, if on { 2 } else { 0 });
        if on && peek(ERRATA) < 2 {
            poke(ERRATA, before); // others know 0 and 1, and 1 moves the picture
            return false;
        }
    }
    true
}
