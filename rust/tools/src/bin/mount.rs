// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Disk images in the internal drives: !MOUNT shows them, !MOUNT IMAGE [DRIVE], !MOUNT -u [DRIVE]
#[cfg(target_os = "mega65")]
mega65::usage!("-u --help *");

const HELP: &str = "Usage: mount
       mount IMAGE [DRIVE]
       mount -u [DRIVE]
Without arguments: what is in the drives.
IMAGE: a D81, D71 or D64 of the SD card.
DRIVE: an internal one, else the first.
  -u  takes the image out again; without
      DRIVE those of both";

fn main() {
    let a = tools::arguments("mount", "u=unmount", HELP);
    if let Err(e) = run(&a) {
        println!("mount: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
fn run(_: &tools::Arguments) -> Result<(), String> {
    Err("only on the MEGA65".into())
}
#[cfg(all(target_os = "mega65", not(mos32_sim)))]
fn run(a: &tools::Arguments) -> Result<(), String> {
    use tools::*;
    let internal = drives::internal();
    let drive = |text: &String| {
        let n = drives::number(text)?;
        if internal.contains(&n) { Ok(n) } else { Err(format!("images go only into the internal drives, {} and {}", internal[0], internal[1])) }
    };
    match (a.has('u'), &a.names[..]) {
        (false, []) => {
            for u in internal {
                let (kind, image) = drives::kind(u);
                println!("{:<4}{kind}{}{image}", format!("{u}:"), if image.is_empty() { "" } else { "  " });
            }
            Ok(())
        }
        (true, names) if names.len() < 2 => {
            let units = if let [name] = names { vec![drive(name)?] } else { internal.to_vec() };
            for u in units {
                if !drives::kind(u).1.is_empty() {
                    drives::unmount(u).map_err(|e| format!("{u}: {}", reason(&e)))?;
                }
            }
            Ok(())
        }
        (false, [image]) => mount(image, internal[0]),
        (false, [image, unit]) => mount(image, drive(unit)?),
        _ => Err(format!("wrong arguments\n{HELP}")),
    }
}
#[cfg(all(target_os = "mega65", not(mos32_sim)))]
fn mount(image: &str, unit: u8) -> Result<(), String> {
    use tools::*;
    if !is_card(image) {
        return Err("images are mounted from the SD card".into());
    }
    let e = info(image).map_err(|e| format!("{image}: {}", reason(&e)))?;
    if e.is_folder {
        return Err(format!("{image} is a folder"));
    }
    drives::mount(unit, &real(image)).map_err(|e| {
        // The file is there, so that means HYPPO doesn't take it
        let why = if e.kind() == std::io::ErrorKind::NotFound { "this isn't a disk image".into() } else { reason(&e) };
        format!("{image}: {why}")
    })?;
    let (kind, name) = drives::kind(unit);
    println!("{unit}: {kind}  {name}");
    Ok(())
}
