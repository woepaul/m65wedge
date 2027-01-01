// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! How much room is on the SD card and on the disk images that are mounted: !DF [DRIVE]...
#[cfg(target_os = "mega65")]
mega65::usage!("--help");

const HELP: &str = "Usage: df [DRIVE]...
The size of the SD card and of the mounted
disk images, and how much of it is free.
Of other drives, DIR shows the free blocks.";

fn main() {
    let a = tools::arguments("df", "h=human-readable", HELP);
    std::process::exit(show(&a.names) as i32);
}

#[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
fn show(_: &[String]) -> bool {
    println!("df: only on the MEGA65");
    true
}
/// Whether something failed
#[cfg(all(target_os = "mega65", not(mos32_sim)))]
fn show(names: &[String]) -> bool {
    use tools::{CARD, drives, kilobytes, unit_of};
    let mut failed = false;
    let units: Vec<u8> = if names.is_empty() {
        let images = drives::internal().into_iter().filter(|&u| !drives::kind(u).1.is_empty());
        core::iter::once(CARD).chain(images).collect()
    } else {
        names.iter().map(|n| n.parse().unwrap_or_else(|_| unit_of(n))).map(|u| if u == 12 { CARD } else { u }).collect()
    };
    println!("Drive   Size   Used   Free  Use%");
    for unit in units {
        match drives::space(unit) {
            // The card's file system has the number, but doesn't have to
            Ok((u32::MAX, all)) => println!("{:<6}{:>6}      ?      ?     ?", format!("{unit}:"), kilobytes(all)),
            Ok((free, all)) => {
                let used = all - free.min(all);
                // As df: rounded up, and without more than 32 bits
                let percent = if all > 1 << 24 { (used >> 8) * 100 / (all >> 8) + 1 } else { (used * 100).div_ceil(all.max(1)) };
                println!("{:<6}{:>6} {:>6} {:>6} {percent:>4}%  {}", format!("{unit}:"), kilobytes(all), kilobytes(used), kilobytes(free), drives::kind(unit).1);
            }
            Err(_) => {
                println!("{:<6} {}", format!("{unit}:"), drives::kind(unit).0);
                failed = true;
            }
        }
    }
    failed
}
