// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
use crate::flash::{self, Chip, Content, SLOT, Sector, Slot, Source};
use crate::*;

/// As the MEGA65's flash: erasing sets all bits of 256 KB, programming can only clear bits
struct Fake {
    data: Vec<u8>,
    /// Commands until the power goes
    left: u32,
    /// So many programs go wrong
    bad: u32,
    lowest_write: u32,
}
const SLOTS: u32 = 4;
impl Fake {
    fn new() -> Fake {
        Fake { data: vec![0xff; (SLOTS * SLOT) as usize], left: u32::MAX, bad: 0, lowest_write: u32::MAX }
    }
    fn step(&mut self, address: u32) -> Result<usize, String> {
        self.lowest_write = self.lowest_write.min(address);
        self.left = self.left.checked_sub(1).ok_or("power")?;
        Ok(address as usize)
    }
}
impl Chip for Fake {
    fn slots(&self) -> u32 {
        SLOTS
    }
    fn read(&mut self, address: u32, to: &mut Sector) -> Result<(), String> {
        to.copy_from_slice(&self.data[address as usize..][..512]);
        Ok(())
    }
    fn verify(&mut self, address: u32, data: &Sector) -> Result<bool, String> {
        Ok(self.data[address as usize..][..512] == data[..])
    }
    fn program(&mut self, address: u32, data: &Sector) -> Result<bool, String> {
        let a = self.step(address)?;
        for (old, new) in self.data[a..a + 512].iter_mut().zip(data) {
            *old &= new;
        }
        if self.bad > 0 {
            self.bad -= 1;
            self.data[a + 7] = 0;
        }
        Ok(true)
    }
    fn erase(&mut self, address: u32) -> Result<bool, String> {
        let a = self.step(address)?;
        assert_eq!(a % (256 << 10), 0);
        self.data[a..a + (256 << 10)].fill(0xff);
        Ok(true)
    }
}
impl Source for &[u8] {
    fn read(&mut self, at: u32, to: &mut [u8]) -> Result<(), String> {
        to.copy_from_slice(self.get(at as usize..at as usize + to.len()).ok_or("too short")?);
        Ok(())
    }
}

/// Bit by bit, not the table of the program
fn crc(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |c, &b| (0..8).fold(c ^ b as u32, |c, _| if c & 1 != 0 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }))
}
fn core(name: &str, length: usize, seed: u32) -> Vec<u8> {
    let mut x = seed;
    let mut c: Vec<u8> = (0..length)
        .map(|_| {
            x = x.wrapping_mul(1103515245).wrapping_add(12345);
            (x >> 16) as u8
        })
        .collect();
    c[..512].fill(0);
    c[..16].copy_from_slice(b"MEGA65BITSTREAM0");
    c[16..16 + name.len()].copy_from_slice(name.as_bytes());
    c[0x30..0x32].copy_from_slice(b"V1");
    c[0x70] = 6;
    c[0x80..0x84].copy_from_slice(&(length as u32).to_le_bytes());
    c[0x84..0x88].fill(0xf0);
    let sum = crc(&c);
    c[0x84..0x88].copy_from_slice(&sum.to_le_bytes());
    c
}
fn write(f: &mut Fake, slot: u32, c: &[u8]) -> Result<bool, String> {
    flash::check(&mut &*c, c.len() as u32, 6, &mut |_, _| Ok(()))?;
    flash::write(f, slot, &mut &*c, c.len() as u32, &mut |_| {})
}

#[test]
fn flash_writes() {
    let mut f = Fake::new();
    let (a, b) = (core("first", 700_001, 1), core("second", 300_000, 2));
    assert_eq!(write(&mut f, 2, &a), Ok(true));
    assert_eq!(f.data[2 * SLOT as usize..][..a.len()], a[..]);
    assert_eq!(write(&mut f, 2, &a), Ok(false)); // it is there already
    assert_eq!(write(&mut f, 2, &b), Ok(true)); // over a longer one
    assert_eq!(f.data[2 * SLOT as usize..][..b.len()], b[..]);
    let c = flash::core_in(&mut f, 2).unwrap();
    assert_eq!((c.name.as_str(), c.version.as_str(), c.length), ("second", "V1", 300_000));
    // The other slots are as they were
    assert!(f.data[..2 * SLOT as usize].iter().chain(&f.data[3 * SLOT as usize..]).all(|&b| b == 0xff));
    // Reading it back
    let mut back = Vec::new();
    let got = flash::check(&mut Slot(&mut f, 2), SLOT, 6, &mut |d, _| {
        back.extend_from_slice(d);
        Ok(())
    });
    assert_eq!((got.unwrap().name.as_str(), back == b), ("second", true));
    flash::erase(&mut f, 2).unwrap();
    assert_eq!(flash::read_slot(&mut f, 2), Ok(Content::Empty));
    assert!(flash::core_in(&mut f, 2).is_err());
}

#[test]
fn flash_never_writes_slot_0() {
    let mut f = Fake::new();
    let a = core("a", 5000, 1);
    for slot in [0, SLOTS, SLOTS + 1, u32::MAX] {
        assert!(write(&mut f, slot, &a).is_err());
        assert!(flash::erase(&mut f, slot).is_err());
    }
    write(&mut f, 1, &a).unwrap();
    assert!(f.lowest_write >= SLOT);
    assert!(f.data[..SLOT as usize].iter().all(|&b| b == 0xff));
}

/// Whenever the power goes, the slot has the old core, none, or the new one: never a name in front of something else
#[test]
fn flash_survives_power_loss() {
    let (old, new) = (core("old", 530_000, 1), core("new", 560_000, 2));
    let mut start = Fake::new();
    write(&mut start, 1, &old).unwrap();
    let all = 3 + 1 + 560_000u32.div_ceil(512);
    let (mut none, mut done) = (0, 0);
    for left in (0..40).chain((40..all - 40).step_by(37)).chain(all - 40..=all) {
        let mut f = Fake { data: start.data.clone(), left, bad: 0, lowest_write: u32::MAX };
        let r = write(&mut f, 1, &new);
        let at = &f.data[SLOT as usize..];
        match flash::read_slot(&mut Fake { data: f.data.clone(), ..Fake::new() }, 1).unwrap() {
            Content::Core(c) if c.name == "old" => assert!(left == 0 && at[..old.len()] == old[..]),
            Content::Core(c) => {
                assert_eq!((c.name.as_str(), at[..new.len()] == new[..]), ("new", true), "{left}");
                done += 1;
            }
            _ => none += 1,
        }
        assert_eq!(r.is_ok(), left >= all, "{left}");
    }
    assert!(none > 50 && done == 1, "{none} {done}");
}

#[test]
fn flash_tries_again() {
    let a = core("a", 300_000, 3);
    let mut f = Fake { bad: 2, ..Fake::new() };
    assert_eq!(write(&mut f, 1, &a), Ok(true));
    assert_eq!(f.data[SLOT as usize..][..a.len()], a[..]);
    let mut f = Fake { bad: u32::MAX, ..Fake::new() };
    assert!(write(&mut f, 1, &a).is_err());
    assert_eq!(flash::read_slot(&mut f, 1), Ok(Content::Empty));
}

#[test]
fn flash_refuses_bad_files() {
    let good = core("a", 20_000, 1);
    let mut f = Fake::new();
    let mut bad = |why: &str, c: Vec<u8>| {
        let e = write(&mut f, 1, &c).unwrap_err();
        assert!(e.contains(why), "{e}");
        assert_eq!(f.lowest_write, u32::MAX);
    };
    bad("isn't a core", vec![0; 100_000]);
    bad("isn't a core", good[..3000].to_vec());
    bad("length", good[..19_999].to_vec());
    for at in [0x20, 0x90, 512, 19_999] {
        let mut c = good.clone();
        c[at] ^= 1;
        bad("damaged", c);
    }
    let mut c = good.clone();
    c[0x70] = 3;
    bad("another MEGA65", c);
}

#[test]
fn flash_flags() {
    let c = |flags| Content::Core(flash::Core { name: "x".into(), version: String::new(), model: 6, flags, length: 5000 });
    assert_eq!(flash::flags(&[c(0), c(4), c(5), Content::Empty], false), [0, 0x84, 1, 0]);
    assert_eq!(flash::flags(&[c(0), c(0), c(0)], true), [0, 0, 0x80]);
    assert_eq!(flash::flags(&[c(0), c(0), c(0x80), c(0x80)], false), [0, 0, 0x80, 0]);
}

/// A real one: M65_COR=FILE.cor cargo test real -- --ignored
#[test]
#[ignore]
fn real_core() {
    let c = std::fs::read(std::env::var("M65_COR").unwrap()).unwrap();
    let mut f = Fake::new();
    println!("{:?}", flash::check(&mut &c[..], c.len() as u32, 6, &mut |_, _| Ok(())).unwrap());
    assert_eq!(write(&mut f, 3, &c), Ok(true));
}

fn file(name: &str, kind: u8) -> Entry {
    Entry { name: name.into(), size: 1, is_folder: false, is_read_only: false, kind }
}
#[test]
fn names_between_card_and_disk() {
    let t = |from: &str, name: &str, kind, to| copy::target_name(from, &file(name, kind), to);
    assert_eq!(t("8:game", "game", b'P', "13:").unwrap(), "game.prg");
    assert_eq!(t("8:notes", "notes", b'S', "/labs").unwrap(), "notes.seq");
    assert_eq!(t("8:x.prg", "x.prg", b'P', "/labs").unwrap(), "x.prg");
    assert_eq!(t("8:a/b?", "a/b?", b'U', "/").unwrap(), "a_b_.usr");
    assert_eq!(t("8:game", "game", b'P', "9:").unwrap(), "game,p");
    assert_eq!(t("/GAME.PRG", "GAME.PRG", 0, "8:").unwrap(), "game,p");
    assert_eq!(t("/My Game.prg", "My Game.prg", 0, "8:").unwrap(), "My Game,p");
    assert_eq!(t("/notes.txt", "notes.txt", 0, "8:").unwrap(), "notes.txt,s");
    assert_eq!(t("/a.seq", "a.seq", 0, "8:").unwrap(), "a,s");
    assert_eq!(t("/a,b.seq", "a,b.seq", 0, "8:").unwrap(), "a-b,s");
    assert_eq!(t("/.prg", ".prg", 0, "8:").unwrap(), ".prg,s");
    assert_eq!(t("/1234567890123456.prg", "1234567890123456.prg", 0, "8:").unwrap(), "1234567890123456,p");
    assert!(t("/12345678901234567.prg", "12345678901234567.prg", 0, "8:").is_err());
    assert_eq!(t("/Long Name.cor", "Long Name.cor", 0, "/x").unwrap(), "Long Name.cor");
}
#[test]
fn paths() {
    assert_eq!((unit_of("8:x"), unit_of("12:x"), unit_of("/x"), unit_of("x"), unit_of("a:b")), (8, 13, 13, 13, 13));
    assert_eq!((file_name("8:x"), file_name("/a/b/"), file_name("13:/"), file_name("..")), ("x", "b", "", ".."));
    assert_eq!((join("8:", "x"), join("/a", "x"), join("/", "x"), join("", "x")), ("8:x".into(), "/a/x".into(), "/x".into(), "x".into()));
    assert!(is_top("8:") && is_top("8:/") && is_top("/") && is_top("13:/") && !is_top("13:") && !is_top("a") && !is_top(""));
    assert_eq!(place("/A/./b//../C").unwrap(), "/a/c");
    assert_eq!(place("13:/../..").unwrap(), "");
    assert_eq!(place("8:x"), None);
    assert!(is_in("/a/b", "/a") && is_in("/a", "/a") && !is_in("/ab", "/a") && is_in("/a", ""));
    assert_eq!((plain("game,p"), plain("a,b"), plain(",p")), ("game", "a,b", ",p"));
}
#[test]
fn options() {
    let p = |w: &str| parse(w.split(' ').map(String::from), "r=recursive v=verbose");
    let a = p("-rv a --recursive -- -v -").unwrap().unwrap();
    assert_eq!((a.options.as_str(), a.names.join("|")), ("rvr", "a|-v|-".into()));
    assert!(p("--help").unwrap().is_none() && p("-x").is_err() && p("--verb").is_err() && p("-=").is_err());
}
#[test]
fn sizes() {
    assert_eq!([0, 1023, 1024, 1500, 131072, 1 << 20, 31_000_000].map(kilobytes), ["0K", "1023K", "1.0M", "1.5M", "128M", "1.0G", "30G"]);
}

/// Only the answers: nothing is deleted here. (The program itself runs only in xemu, on a copy of a card.)
#[test]
fn what_rm_refuses() {
    let n = |path: &str, is_folder| Named { path: path.into(), entry: Entry { name: String::new(), size: 0, is_folder, is_read_only: false, kind: 0 }, by_pattern: false };
    for path in ["/", "//", "13:/", "13:", "8:", "8:/", ".", "..", "./", "../", "/a/..", "/a/.", "/a/../", "a/b/../..", "/..", "/../..", "13:.."] {
        assert!(undeletable(&n(path, true), true).is_some(), "{path}");
    }
    // The current folder and all above it, however they are written
    let here = machine::current_folder();
    let mut above = here.as_str();
    while !above.is_empty() {
        for path in [above.to_string(), format!("{above}/"), above.to_uppercase(), format!("/x/..{above}")] {
            assert!(undeletable(&n(&path, true), true).is_some(), "{path}");
        }
        above = &above[..above.rfind('/').unwrap()];
    }
    assert!(undeletable(&n("a", true), false).is_some() && undeletable(&n("8:sub", true), true).is_some());
    for (path, folder) in [("a", true), ("/zzz", true), ("a/", true), ("8:x", false), ("a", false), ("/a/b", false)] {
        assert_eq!(undeletable(&n(path, folder), true), None, "{path}");
    }
}

#[test]
fn the_running_slot() {
    use crate::flash::{Content, Core, running};
    let core = |v: &str| Content::Core(Core { name: "MEGA65".into(), version: v.into(), model: 6, flags: 0, length: 5000 });
    let slots = [core("development #179 1234567"), core("my-branch 4de1210"), Content::Empty, core("cpu-speedup23 950ec85d8"), Content::Unknown, core("V2")];
    assert_eq!(running(&slots, 0x4de1210f), [1]);
    assert_eq!(running(&slots, 0x950ec85d), [3]);
    assert!(running(&slots, 0x11111111).is_empty());
}
