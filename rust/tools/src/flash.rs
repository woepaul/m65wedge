// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! The cores in the MEGA65's flash, in slots of 8 MB. The order of the steps is m65.flash's: a slot that is left half-written has no core,
//! so nothing starts it.
pub const SLOT: u32 = 8 << 20;
pub const BLOCK: usize = 512;
/// The flash erases so much at once (R4 to R6).
const ERASE: u32 = 256 << 10;
const TRIES: u32 = 3;
pub type Sector = [u8; BLOCK];

/// The flash controller, or the one of the tests
pub trait Chip {
    fn slots(&self) -> u32;
    fn read(&mut self, address: u32, to: &mut Sector) -> Result<(), String>;
    /// Whether the flash has these bytes
    fn verify(&mut self, address: u32, data: &Sector) -> Result<bool, String>;
    /// Ok(false): the chip reports an error
    fn program(&mut self, address: u32, data: &Sector) -> Result<bool, String>;
    /// 256 KB
    fn erase(&mut self, address: u32) -> Result<bool, String>;
    /// What to do if it can't be written
    fn hint(&self) -> &'static str {
        ""
    }
}

/// Where a core comes from: a file, or another slot
pub trait Source {
    fn read(&mut self, at: u32, to: &mut [u8]) -> Result<(), String>;
}
pub struct Slot<'a, C>(pub &'a mut C, pub u32);
impl<C: Chip> Source for Slot<'_, C> {
    fn read(&mut self, at: u32, to: &mut [u8]) -> Result<(), String> {
        slot_read(self.0, self.1, at, to)
    }
}
fn slot_read(chip: &mut impl Chip, slot: u32, at: u32, to: &mut [u8]) -> Result<(), String> {
    let mut sector = [0; BLOCK];
    for (i, part) in to.chunks_mut(BLOCK).enumerate() {
        chip.read(slot * SLOT + at + (i * BLOCK) as u32, &mut sector)?;
        part.copy_from_slice(&sector[..part.len()]);
    }
    Ok(())
}

#[derive(Clone, PartialEq, Debug)]
pub struct Core {
    pub name: String,
    pub version: String,
    /// The hardware it is for: 6 is the R6
    pub model: u8,
    /// Bit 7: started by default; 0 to 2: with a cartridge for the C64, C128, MEGA65
    pub flags: u8,
    pub length: u32,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Content {
    Core(Core),
    Empty,
    /// Neither erased nor a core
    Unknown,
}

/// From a core's first 512 bytes, which are the same in the file and in the flash
pub fn content(header: &[u8]) -> Content {
    if !header.starts_with(b"MEGA65BITSTREAM0") {
        return if header.iter().all(|&b| b == 0xff) { Content::Empty } else { Content::Unknown };
    }
    let text = |at: usize| {
        let all = header[at..at + 32].split(|&b| b == 0).next().unwrap_or_default();
        String::from(all.iter().map(|&b| if (b' '..=b'~').contains(&b) { b as char } else { '?' }).collect::<String>().trim())
    };
    Content::Core(Core { name: text(0x10), version: text(0x30), model: header[0x70], flags: header[0x7c], length: word(header, 0x80) })
}
fn word(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

pub fn read_slot(chip: &mut impl Chip, slot: u32) -> Result<Content, String> {
    if slot >= chip.slots() {
        return Err(format!("there is no slot {slot} (0 to {})", chip.slots() - 1));
    }
    let mut header = [0; BLOCK];
    chip.read(slot * SLOT, &mut header)?;
    Ok(content(&header))
}
pub fn core_in(chip: &mut impl Chip, slot: u32) -> Result<Core, String> {
    match read_slot(chip, slot)? {
        Content::Core(c) => Ok(c),
        _ => Err(format!("slot {slot} has no core")),
    }
}

/// Reading with a checksum: CRC-32 with the polynomial of zip
struct Crc {
    table: Vec<u32>,
    value: u32,
}
impl Crc {
    fn new() -> Crc {
        let table = (0..256u32).map(|i| (0..8).fold(i, |c, _| if c & 1 != 0 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 })).collect();
        Crc { table, value: !0 }
    }
    fn add(&mut self, data: &[u8]) {
        let table: &[u32; 256] = self.table[..].try_into().unwrap();
        self.value = data.iter().fold(self.value, |c, &b| c >> 8 ^ table[(c as u8 ^ b) as usize]);
    }
}

/// Reads a whole core and checks it: its header, the MEGA65's `model`, its length and its checksum. `each` gets all of its bytes, and
/// how many there are; what it returns as an error ends the reading.
pub fn check(source: &mut dyn Source, size: u32, model: u8, each: &mut dyn FnMut(&[u8], u32) -> Result<(), String>) -> Result<Core, String> {
    let mut buffer = vec![0; 16384];
    if size < 4096 {
        return Err("this isn't a core file (.cor)".into());
    }
    source.read(0, &mut buffer[..BLOCK])?;
    let Content::Core(core) = content(&buffer[..BLOCK]) else {
        return Err("this isn't a core file (.cor)".into());
    };
    if core.model != model {
        return Err(format!("the core is for another MEGA65 (model {}, this one is {model})", core.model));
    }
    if core.length < 4096 || core.length > SLOT || core.length > size {
        return Err(format!("the core's length ({} bytes) can't be right", core.length));
    }
    let stored = word(&buffer, 0x84);
    let (mut crc, mut at) = (Crc::new(), 0);
    while at < core.length {
        let n = (core.length - at).min(buffer.len() as u32) as usize;
        source.read(at, &mut buffer[..n])?;
        each(&buffer[..n], core.length)?;
        if at == 0 {
            // The checksum was made with $F0 in its own place.
            buffer[0x84..0x88].fill(0xf0);
        }
        crc.add(&buffer[..n]);
        at += n as u32;
    }
    if !crc.value != stored {
        return Err("the core is damaged (wrong checksum)".into());
    }
    Ok(core)
}

/// The block that begins at `start` in the slot: whether the flash has it already
fn is_same(chip: &mut impl Chip, slot: u32, data: &[Sector], start: u32) -> Result<bool, String> {
    for (i, sector) in data.iter().enumerate() {
        if !chip.verify(slot * SLOT + start + (i * BLOCK) as u32, sector)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Writes a core that `check` found to be good. The first block, with the core's name, is erased first and written last, from its end to
/// its start. Blocks that are right already stay. `progress`: bytes done. Ok(false): all of it was there already.
pub fn write(chip: &mut impl Chip, slot: u32, source: &mut dyn Source, length: u32, progress: &mut dyn FnMut(u32)) -> Result<bool, String> {
    check_slot(chip, slot)?;
    let blocks = length.div_ceil(ERASE);
    let mut data: Vec<Sector> = Vec::new();
    // The block's bytes, filled up with $FF, as erased flash has them
    let mut load = |data: &mut Vec<Sector>, b: u32| {
        let n = (length - b * ERASE).min(ERASE);
        data.clear();
        data.resize(n.div_ceil(BLOCK as u32) as usize, [0xff; BLOCK]);
        source.read(b * ERASE, &mut data.as_flattened_mut()[..n as usize])
    };
    let mut same = Vec::new();
    for b in 0..blocks {
        load(&mut data, b)?;
        same.push(is_same(chip, slot, &data, b * ERASE)?);
    }
    if same.iter().all(|s| *s) {
        return Ok(false);
    }
    // From here on there is no core in this slot, until the last step.
    erase(chip, slot)?;
    same[0] = false;
    let mut done = 0;
    for b in (0..blocks).rev() {
        let start = b * ERASE;
        load(&mut data, b)?;
        let mut tries = 0;
        while !same[b as usize] {
            if tries == TRIES {
                return Err(format!("block {b} is wrong after {TRIES} tries; the slot has no core now"));
            }
            tries += 1;
            if chip.erase(slot * SLOT + start)? {
                for (i, sector) in data.iter().enumerate().rev() {
                    if !chip.program(slot * SLOT + start + (i * BLOCK) as u32, sector)? {
                        break;
                    }
                }
            }
            same[b as usize] = is_same(chip, slot, &data, start)?;
        }
        done += (length - start).min(ERASE);
        progress(done);
    }
    Ok(true)
}

/// The slot has no core then; the rest of it stays, and nothing starts it. Looks whether it really happened: a core may ignore the command.
pub fn erase(chip: &mut impl Chip, slot: u32) -> Result<(), String> {
    check_slot(chip, slot)?;
    let before = read_slot(chip, slot)?;
    let obeyed = chip.erase(slot * SLOT)?;
    let after = read_slot(chip, slot)?;
    if !obeyed || after != Content::Empty {
        let changed = if after == before { "nothing was changed" } else { "the slot has no good core now" };
        return Err(format!("slot {slot} can't be erased; {changed}{}", chip.hint()));
    }
    Ok(())
}
/// Slot 0 is the core that the MEGA65 needs if all others are broken: it is never written.
pub fn check_slot(chip: &impl Chip, slot: u32) -> Result<(), String> {
    match slot {
        0 => Err("slot 0 is the factory core, which is never changed".into()),
        s if s >= chip.slots() => Err(format!("there is no slot {s} (1 to {})", chip.slots() - 1)),
        _ => Ok(()),
    }
}

/// For the list: which core starts by default and with which cartridge. Each flag counts in the first slot that has it; if none is the
/// default, it's slot 1, or 2 with DIP switch 4.
pub fn flags(slots: &[Content], switch_4: bool) -> Vec<u8> {
    let own = |c: &Content| if let Content::Core(c) = c { c.flags } else { 0 };
    let has_default = slots.iter().any(|c| own(c) & 0x80 != 0);
    let mut taken = 0;
    slots
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let f = own(c) & !taken;
            taken |= f;
            f | if !has_default && i == 1 + switch_4 as usize { 0x80 } else { 0 }
        })
        .collect()
}

/// The slots that the running core can be from. The FPGA doesn't keep that: each core clears the start address while it loads. But the
/// core knows its Git commit, and the version in the slot has it, too ("my-branch 4de1210").
pub fn running(slots: &[Content], commit: u32) -> Vec<usize> {
    let commit = &format!("{commit:08x}")[..7];
    let is_it = |c: &Content| matches!(c, Content::Core(c) if c.version.to_ascii_lowercase().contains(commit));
    slots.iter().enumerate().filter(|s| is_it(s.1)).map(|s| s.0).collect()
}

#[cfg(all(target_os = "mega65", not(mos32_sim)))]
pub use controller::*;
#[cfg(all(target_os = "mega65", not(mos32_sim)))]
mod controller {
    //! The flash controller of the cores since 2026. It shares the SD controller's command and sector registers, so nothing else may use
    //! the card between a command and its end; the program itself doesn't.
    use super::*;
    use mega65::{peek, poke};
    use std::time::{Duration, Instant};

    const COMMAND: u32 = 0xffd3680; // reading: bit 0 is set while it works
    const ADDRESS: u32 = 0xffd3681;
    const STATUS: u32 = 0xffd36c1; // bit 0: an error, or a difference; 1 and 2: faults
    const BUFFER: *mut Sector = 0xffd6a00 as *mut Sector;
    const MODEL: u32 = 0xffd3629;
    const SWITCHES: u32 = 0xffd369d;
    const BOOT_ADDRESS: u32 = 0xffd36c8;
    const BOOT: u32 = 0xffd36cf;

    const COMMIT: u32 = 0xffd3632;

    /// The Git commit that the running core was built from
    pub fn commit() -> u32 {
        u32::from_le_bytes(core::array::from_fn(|i| unsafe { peek(COMMIT + i as u32) }))
    }
    pub fn model() -> u8 {
        unsafe { peek(MODEL) }
    }
    pub fn switch(number: u8) -> bool {
        unsafe { peek(SWITCHES) >> (number - 1) & 1 != 0 }
    }

    pub struct Controller {
        megabytes: u32,
        erases_256k: bool,
    }
    impl Controller {
        /// Err: a MEGA65 or a core whose flash this program doesn't know. It sends no command then.
        pub fn open() -> Result<Controller, String> {
            let m = model();
            if !(3..=6).contains(&m) {
                return Err(format!("only for a MEGA65 R3 to R6 (this is model {m})"));
            }
            let [status, megabytes, erase] = [0, 1, 2].map(|i| unsafe { peek(STATUS + i) });
            if status & 0xfe != 0 || ![16, 32, 64].contains(&megabytes) || ![0x40, 0x11].contains(&erase) {
                return Err(format!("this core has no flash controller that can be used here ($D6C1: {status:02x} {megabytes:02x} {erase:02x})"));
            }
            Ok(Controller { megabytes: megabytes as u32, erases_256k: erase == 0x40 })
        }
        /// Whether this program can write. Err: what to do.
        pub fn check_write(&self) -> Result<(), String> {
            if !self.erases_256k {
                return Err("writing works only with the flash chips of the R4 to R6".into());
            }
            Ok(())
        }
        /// Waits until the last command has ended
        fn wait(&self) -> Result<(), String> {
            let start = Instant::now();
            while unsafe { peek(COMMAND) } & 1 != 0 {
                if start.elapsed() > Duration::from_secs(10) {
                    return Err("the flash doesn't answer".into());
                }
            }
            Ok(())
        }
        fn command(&mut self, command: u8, address: u32) -> Result<bool, String> {
            self.wait()?;
            for (i, b) in address.to_le_bytes().into_iter().enumerate() {
                unsafe { poke(ADDRESS + i as u32, b) };
            }
            // It works from the next cycles on: the first look is for that
            unsafe {
                poke(COMMAND, command);
                peek(COMMAND);
            }
            self.wait()?;
            match unsafe { peek(STATUS) } & 7 {
                0 => Ok(true),
                1 => Ok(false),
                s => Err(format!("the flash controller reports the error {s}")),
            }
        }
        fn change(&mut self, command: u8, address: u32) -> Result<bool, String> {
            if address < SLOT || address >= self.megabytes << 20 {
                return Err("this isn't in a slot that may be changed".into());
            }
            self.check_write()?;
            self.command(command, address)
        }
    }
    impl Chip for Controller {
        fn slots(&self) -> u32 {
            self.megabytes / (SLOT >> 20)
        }
        fn read(&mut self, address: u32, to: &mut Sector) -> Result<(), String> {
            if !self.command(0x61, address)? {
                return Err("the flash can't be read".into());
            }
            // SAFETY: the controller's own 512 bytes
            unsafe { core::ptr::copy_nonoverlapping(BUFFER, to, 1) };
            Ok(())
        }
        fn verify(&mut self, address: u32, data: &Sector) -> Result<bool, String> {
            self.wait()?;
            unsafe { core::ptr::copy_nonoverlapping(data, BUFFER, 1) };
            self.command(0x62, address)
        }
        fn program(&mut self, address: u32, data: &Sector) -> Result<bool, String> {
            self.wait()?;
            unsafe { core::ptr::copy_nonoverlapping(data, BUFFER, 1) };
            self.change(0x63, address)
        }
        fn erase(&mut self, address: u32) -> Result<bool, String> {
            self.change(0x6a, address)
        }
        fn hint(&self) -> &'static str {
            if switch(3) { "" } else { ".\nDIP switch 3 inside the MEGA65 is off:\nturn it on, or use m65.flash on the PC" }
        }
    }

    /// Starts the core in a slot, as after switching on: this program and all in memory is gone.
    pub fn boot(slot: u32) -> ! {
        // Its bitstream begins after 4 KB; the FPGA counts in 256 bytes
        let address = (slot * SLOT + 4096) >> 8;
        for (i, b) in address.to_le_bytes().into_iter().enumerate() {
            unsafe { poke(BOOT_ADDRESS + i as u32, b) };
        }
        loop {
            // The core passes the address on in every second round of its own (reconfig.vhdl), about 110 cycles. Too early, the FPGA
            // starts from the old address, which is 0: slot 0.
            std::thread::sleep(Duration::from_millis(2));
            unsafe { poke(BOOT, 0x42) };
        }
    }
}
