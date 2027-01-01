// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Shows the CPU's clock and its fast mode, and changes them: !CPU [1|3.5|40] [--FAST ON|OFF] [--MEASURE]
use mega65::cpu::{self, Clock};
use std::io::Write;

mod memory;

mega65::usage!("1 3.5 40 --fast on off --measure --help");

const HELP: &str = "Usage: cpu [CLOCK] [--fast on|off]
           [--measure]
Shows how fast the CPU runs, or sets it.
CLOCK  1, 3.5 or 40 MHz, as with SPEED
--fast  fewer cycles at 40 MHz, if the
  core has it
--measure  Dhrystone 2.1 and the memory,
  4 seconds. A newer cpu can get more
  from the same core: compare with the
  same CPU.PRG.
Examples:
  cpu
  cpu 40 --fast on --measure
Both stay after this program. The reset
button: 40 MHz, fast off.";

const GREY: u8 = 12;

fn name(clock: Clock) -> &'static str {
    match clock {
        Clock::Mhz1 => "1 MHz",
        Clock::Mhz3_5 => "3.5 MHz",
        Clock::Mhz40 => "40 MHz",
    }
}

fn show() {
    let (set, real) = (cpu::clock(), cpu::measure());
    print!("Clock:     {}", name(real));
    if set != real {
        print!(" ({} is set)", name(set));
    }
    println!();
    print!("Fast mode: ");
    match (cpu::is_fast(), real) {
        (true, Clock::Mhz40) => println!("on"),
        (true, _) => println!("on, but only works at 40 MHz"),
        _ if cpu::can_be_fast() => println!("off"),
        _ => {
            let before = mega65::set_text_color(GREY);
            println!("unsupported");
            mega65::set_text_color(before);
        }
    }
}

/// Dhrystones per second, from about 2 seconds, whatever the clock is. None: a wrong result.
fn dhrystones() -> Option<u32> {
    unsafe extern "C" {
        /// Microseconds, 0 if a result was wrong
        safe fn dhrystone(runs: i32) -> u32;
    }
    let time = |runs| Some(dhrystone(runs)).filter(|&t| t != 0);
    let runs = 20 * 2_000_000 / time(20)?;
    let t = time(runs.max(20) as i32)?;
    Some((runs.max(20) as u64 * 1_000_000 / t as u64) as u32)
}

fn measure() {
    print!("Dhrystone: ");
    let _ = std::io::stdout().flush();
    match dhrystones() {
        None => println!("wrong result!"),
        Some(n) => {
            let tenths = (n * 10 + 1757 / 2) / 1757; // a VAX 11/780, 1 MIPS, does 1757
            match n / 1000 {
                0 => print!("{n}"),
                k => print!("{k},{:03}", n % 1000),
            }
            println!(" D/s ({}.{} DMIPS)", tenths / 10, tenths % 10);
        }
    }
}

fn tenths(n: u32) -> String {
    format!("{}.{}", n / 10, n % 10)
}

fn measure_memory() {
    let (fast, attic) = (memory::fast(), memory::attic());
    let row = |name, unit, value: fn(&memory::Speed) -> String| {
        let text = |s: &Option<memory::Speed>| s.as_ref().map_or("-".into(), |s| value(s) + unit);
        println!("{name:11}{:>11}{:>11}", text(&fast), text(&attic));
    };
    println!("{:11}{:>11}{:>11}", "Memory:", "fast RAM", "attic RAM");
    row("Sequential", " MB/s", |s| tenths(s.sequential));
    row("Copy (DMA)", " MB/s", |s| tenths(s.copy));
    row("Random", " ns", |s| s.random.to_string());
}

fn run() -> Result<(), String> {
    let (mut clock, mut fast, mut benchmark) = (None, None, false);
    let mut arguments = std::env::args().skip(1).map(|a| a.to_lowercase());
    while let Some(a) = arguments.next() {
        match a.as_str() {
            "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "--measure" => benchmark = true,
            "1" => clock = Some(Clock::Mhz1),
            "3" | "3.5" => clock = Some(Clock::Mhz3_5),
            "40" => clock = Some(Clock::Mhz40),
            "--fast" => {
                fast = Some(match arguments.next().as_deref() {
                    Some("on") => true,
                    Some("off") => false,
                    _ => return Err("cpu: --fast on or --fast off?".into()),
                })
            }
            _ => return Err(format!("cpu: '{a}'?")),
        }
    }
    if let Some(on) = fast
        && !cpu::set_fast(on)
    {
        return Err("cpu: this core has no fast mode".into());
    }
    if let Some(clock) = clock {
        cpu::set_clock(clock);
    }
    show();
    if benchmark {
        measure();
        measure_memory();
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        println!("{e}\nTry 'cpu --help'");
    }
}
