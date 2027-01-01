// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! The cores in the MEGA65's flash, as m65.flash: !FLASH --list, !FLASH CORE.COR SLOT
#[cfg(all(target_os = "mega65", not(mos32_sim)))]
mega65::usage!("--boot --copy --erase --help --list --save --yes *");

const HELP: &str = "Usage: flash [--list]
       flash [--boot] CORE.cor SLOT
       flash [--boot] --copy FROM TO
       flash --save SLOT FILE
       flash --erase SLOT
  --boot  start the core then
  --yes   don't ask
Slot 0, the factory core, can only be read.
Writing needs DIP switch 3 on (inside the
MEGA65); m65.flash on the PC doesn't.";

#[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
fn main() {
    println!("{HELP}");
}

#[cfg(all(target_os = "mega65", not(mos32_sim)))]
fn main() {
    let a = tools::arguments("flash", "l=list b=boot c=copy s=save e=erase y=yes", HELP);
    if let Err(e) = on_the_machine::run(&a) {
        println!("flash: {e}");
        std::process::exit(1);
    }
}

#[cfg(all(target_os = "mega65", not(mos32_sim)))]
mod on_the_machine {
    use std::fs::File;
    use std::io::{Read, Seek, SeekFrom, Write};
    use tools::flash::{self, Chip, Content, Controller, SLOT, Slot, Source};
    use tools::machine::{self, Output};
    use tools::*;

    struct CoreFile(File, u32);
    impl Source for CoreFile {
        fn read(&mut self, at: u32, to: &mut [u8]) -> Result<(), String> {
            let e = |e| format!("the file can't be read: {}", reason(&e));
            if at != self.1 {
                self.0.seek(SeekFrom::Start(at as u64)).map_err(e)?;
            }
            self.0.read_exact(to).map_err(e)?;
            self.1 = at + to.len() as u32;
            Ok(())
        }
    }

    /// "Writing 10% 20% ..."
    struct Progress(u32);
    impl Progress {
        fn start(what: &str) -> Progress {
            print!("{what}");
            let _ = std::io::stdout().flush();
            Progress(0)
        }
        fn at(&mut self, done: u32, all: u32) {
            let tenth = done / (all / 10).max(1);
            while self.0 < tenth.min(10) {
                self.0 += 1;
                print!(" {}%", self.0 * 10);
            }
            let _ = std::io::stdout().flush();
        }
    }

    fn shown(c: &Content) -> String {
        match c {
            Content::Core(c) => format!("{} {}", c.name, c.version),
            Content::Empty => "(empty)".into(),
            Content::Unknown => "(no core, but not empty)".into(),
        }
    }
    fn slot_number(text: &str) -> Result<u32, String> {
        text.parse().map_err(|_| format!("'{text}' is no slot (0 to 7)"))
    }

    const LIGHT_GREEN: u8 = 13;
    /// PETSCII's check mark (with small letters, as `!` sets them)
    const CHECK_MARK: u8 = 0xba;

    /// One line for each slot: number, core, what it starts for. The running one is in light green and has a check mark (a question mark
    /// if two slots have the same version).
    fn list(chip: &mut Controller) -> Result<(), String> {
        unsafe extern "C" {
            fn __putchar(petscii: u8);
        }
        let all = (0..chip.slots()).map(|s| flash::read_slot(chip, s)).collect::<Result<Vec<_>, _>>()?;
        let running = flash::running(&all, flash::commit());
        let names: Vec<String> = all.iter().map(shown).collect();
        let width = names.iter().map(String::len).max().unwrap_or(0);
        for (i, (name, f)) in names.iter().zip(flash::flags(&all, flash::switch(4))).enumerate() {
            let before = running.contains(&i).then(|| mega65::set_text_color(LIGHT_GREEN));
            print!("{i}");
            match running.len() {
                1 if before.is_some() => {
                    let _ = std::io::stdout().flush();
                    // SAFETY: a character for the KERNAL's screen
                    unsafe { __putchar(CHECK_MARK) };
                }
                _ => print!("{}", if before.is_some() { '?' } else { ' ' }),
            }
            let uses = [(0x80, "[default]"), (4, "[MEGA65 cart]"), (2, "[C128 cart]"), (1, "[C64 cart]")];
            let uses: Vec<&str> = uses.iter().filter(|u| f & u.0 != 0).map(|u| u.1).collect();
            if uses.is_empty() { println!(" {name}") } else { println!(" {name:width$}  {}", uses.join(" ")) }
            if let Some(color) = before {
                mega65::set_text_color(color);
            }
        }
        Ok(())
    }

    /// Checks all of it, then asks, then writes
    fn write(chip: &mut Controller, slot: u32, source: &mut dyn FnMut(&mut Controller, Step) -> Result<(), String>, a: &Arguments) -> Result<(), String> {
        flash::check_slot(chip, slot)?;
        chip.check_write()?;
        let mut core = None;
        source(chip, Step::Check(&mut core))?;
        let core = core.ok_or("no core")?;
        let old = flash::read_slot(chip, slot)?;
        println!("Slot {slot} now: {}", shown(&old));
        println!("Slot {slot} new: {} {}", core.name, core.version);
        if !a.has('y') && !machine::ask("Write it?") {
            return Err("nothing was changed".into());
        }
        println!("Don't switch the MEGA65 off.");
        let mut p = Progress::start("Writing");
        let mut written = false;
        let done = source(chip, Step::Write(slot, core.length, &mut |n| p.at(n, core.length), &mut written));
        println!();
        done?;
        println!("{}", if written { "Written and verified." } else { "This core is there already." });
        if a.has('b') {
            println!("Starting slot {slot}");
            flash::boot(slot);
        }
        Ok(())
    }
    enum Step<'a> {
        Check(&'a mut Option<flash::Core>),
        Write(u32, u32, &'a mut dyn FnMut(u32), &'a mut bool),
    }
    /// For the first reading of all bytes, which can still be stopped
    fn checking() -> impl FnMut(&[u8], u32) -> Result<(), String> {
        let (mut p, mut at) = (Progress::start("Checking"), 0);
        move |d, all| {
            if machine::stopped() {
                println!();
                return Err("stopped, nothing was changed".into());
            }
            at += d.len() as u32;
            p.at(at, all);
            if at >= all {
                println!();
            }
            Ok(())
        }
    }

    fn save(chip: &mut Controller, slot: u32, to: &str, a: &Arguments) -> Result<(), String> {
        let core = flash::core_in(chip, slot)?;
        let mut to = to.to_string();
        if info(&to).is_ok_and(|e| e.is_folder) {
            let name: String = format!("{} {}", core.name, core.version).trim().chars().map(|c| if c.is_ascii_alphanumeric() || "-._".contains(c) { c } else { '-' }).collect();
            to = join(&to, &format!("{name}.cor"));
        }
        if !is_card(&to) {
            return Err("a core has no room on a disk, only on the SD card".into());
        }
        if info(&to).is_ok() && !a.has('y') && !machine::ask(&format!("Replace {to}?")) {
            return Err("nothing was changed".into());
        }
        println!("{} {} -> {to}", core.name, core.version);
        let mut out = Output::create(&real(&to)).map_err(|e| reason(&e))?;
        let (mut p, mut at) = (Progress::start("Saving"), 0);
        // A wrong checksum: the file isn't made
        let done = flash::check(&mut Slot(chip, slot), SLOT, core.model, &mut |d, all| {
            if machine::stopped() {
                return Err("stopped, no file was made".into());
            }
            out.write(d).map_err(|e| reason(&e))?;
            at += d.len() as u32;
            p.at(at, all);
            Ok(())
        });
        println!();
        done?;
        out.finish().map_err(|e| reason(&e))
    }

    pub fn run(a: &Arguments) -> Result<(), String> {
        let names: Vec<&str> = a.names.iter().map(String::as_str).collect();
        let actions = "lcse".chars().filter(|&c| a.has(c)).count();
        let mut chip = Controller::open()?;
        match names[..] {
            _ if actions > 1 => Err("only one of --list, --copy, --save, --erase".into()),
            [] if a.has('l') || actions == 0 => list(&mut chip),
            [slot, to] if a.has('s') => save(&mut chip, slot_number(slot)?, to, a),
            [slot] if a.has('e') => {
                let slot = slot_number(slot)?;
                flash::check_slot(&chip, slot)?;
                chip.check_write()?;
                println!("Slot {slot}: {}", shown(&flash::read_slot(&mut chip, slot)?));
                if !a.has('y') && !machine::ask("Erase it?") {
                    return Err("nothing was changed".into());
                }
                flash::erase(&mut chip, slot)
            }
            [from, to] if a.has('c') => {
                let (from, to) = (slot_number(from)?, slot_number(to)?);
                if from == to {
                    return Err("this is the same slot".into());
                }
                // The controller reads one slot and writes the other: two of them for the same chip
                let mut other = Controller::open()?;
                let model = flash::model();
                write(&mut chip, to, &mut |chip, step| {
                    let mut source = Slot(&mut other, from);
                    match step {
                        Step::Check(core) => *core = Some(flash::check(&mut source, SLOT, model, &mut checking())?),
                        Step::Write(slot, length, p, written) => *written = flash::write(chip, slot, &mut source, length, p)?,
                    }
                    Ok(())
                }, a)
            }
            [file, slot] if actions == 0 => {
                let slot = slot_number(slot)?;
                let size = info(file).map_err(|e| format!("{file}: {}", reason(&e)))?.size;
                let f = File::open(real(file)).map_err(|e| format!("{file}: {}", reason(&e)))?;
                let mut source = CoreFile(f, 0);
                write(&mut chip, slot, &mut |chip, step| {
                    match step {
                        Step::Check(core) => *core = Some(flash::check(&mut source, size, flash::model(), &mut checking())?),
                        Step::Write(slot, length, p, written) => *written = flash::write(chip, slot, &mut source, length, p)?,
                    }
                    Ok(())
                }, a)
            }
            _ => Err(format!("wrong arguments\n{}", super::HELP)),
        }
    }
}
