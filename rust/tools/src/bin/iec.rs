// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! The drives and their numbers, as m65.iec: !IEC shows them, !IEC --renumber OLD NEW
#[cfg(target_os = "mega65")]
mega65::usage!("--help --internal --renumber");

const HELP: &str = "Usage: iec
       iec --renumber OLD NEW
       iec --internal FIRST SECOND
Without arguments: the drives 8 to 11.
--renumber: drive OLD is NEW from now on
--internal: the numbers of both internal
  drives. iec --internal 10 11 makes 8 and 9
  free for drives on the serial bus.
Until a reset, or until an external drive is
switched off. Numbers: 8 to 30.";

fn main() {
    let a = tools::arguments("iec", "r=renumber i=internal", HELP);
    if let Err(e) = run(&a) {
        println!("iec: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
fn run(_: &tools::Arguments) -> Result<(), String> {
    Err("only on the MEGA65".into())
}
#[cfg(all(target_os = "mega65", not(mos32_sim)))]
fn run(a: &tools::Arguments) -> Result<(), String> {
    use tools::drives::*;
    let mut units = internal();
    match (a.options.as_str(), &a.names[..]) {
        ("", []) => {
            for u in (8..=11).chain(units.into_iter().filter(|u| *u > 11)) {
                let (kind, image) = kind(u);
                let place = if units.contains(&u) { "internal" } else if kind == "No drive" { "" } else { "serial bus" };
                println!("{:<4}{kind:<14}{place}  {image}", format!("{u}:"));
            }
            Ok(())
        }
        ("i", [first, second]) => {
            let new = [number(first)?, number(second)?];
            if new[0] == new[1] {
                return Err("the two numbers have to be different".into());
            }
            set_internal(new);
            Ok(())
        }
        ("r", [old, new]) => {
            let (old, new) = (number(old)?, number(new)?);
            if is_there(new) {
                return Err(format!("{new} is another drive already"));
            }
            match units.iter().position(|&u| u == old) {
                Some(i) => {
                    units[i] = new;
                    set_internal(units);
                    Ok(())
                }
                None if is_there(old) => renumber(old, new),
                None => Err(format!("no drive answers at {old}")),
            }
        }
        _ => Err(format!("wrong arguments\n{HELP}")),
    }
}
