// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Starts a core from the flash, as m65.boot: !BOOT SLOT; !BOOT alone says which one is running
#[cfg(target_os = "mega65")]
mega65::usage!("--help");

const HELP: &str = "Usage: boot [SLOT]
Without SLOT: shows the slot of the core that
is running. With it: starts the core in this
slot of the flash (!flash shows them), as
after switching on: what is in memory is
lost. After a power cycle the default core
starts again.";

fn main() {
    let a = tools::arguments("boot", "", HELP);
    let done = match &a.names[..] {
        [] => show(),
        [slot] => boot(slot),
        _ => {
            println!("{HELP}");
            std::process::exit(2);
        }
    };
    if let Err(e) = done {
        println!("boot: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
fn show() -> Result<(), String> {
    boot("")
}
#[cfg(all(target_os = "mega65", not(mos32_sim)))]
fn show() -> Result<(), String> {
    use tools::flash::{self, Content};
    let mut chip = flash::Controller::open()?;
    let all = (0..flash::Chip::slots(&chip)).map(|s| flash::read_slot(&mut chip, s)).collect::<Result<Vec<_>, _>>()?;
    let (commit, found) = (flash::commit(), flash::running(&all, flash::commit()));
    for &i in &found {
        if let Content::Core(c) = &all[i] {
            println!("Slot {i}: {} {}", c.name, c.version);
        }
    }
    match found.len() {
        1 => {}
        0 => println!("The running core (commit {:07x}) is in no slot,\nor its slot doesn't name the commit.", commit >> 4),
        _ => println!("One of these: they are the same version."),
    }
    Ok(())
}

#[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
fn boot(_: &str) -> Result<(), String> {
    Err("only on the MEGA65".into())
}
#[cfg(all(target_os = "mega65", not(mos32_sim)))]
fn boot(slot: &str) -> Result<(), String> {
    use tools::flash;
    let slot = slot.parse().map_err(|_| format!("'{slot}' is no slot (0 to 7)"))?;
    let core = flash::core_in(&mut flash::Controller::open()?, slot)?;
    if core.model != flash::model() {
        return Err(format!("{} is for another MEGA65 (model {}, this one is {})", core.name, core.model, flash::model()));
    }
    println!("Starting {} {}", core.name, core.version);
    flash::boot(slot)
}
