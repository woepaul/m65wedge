// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::io::Cursor;

/// One stored file, with places that count `front` bytes less than there are
fn stored(name: &[u8], data: &[u8]) -> Vec<u8> {
    let crc = !checksum(&crc_table(), !0, data);
    let mut z = b"PK\x03\x04\x0a\0\0\0\0\0\0\0\0\0".to_vec();
    let tail = |z: &mut Vec<u8>| {
        z.extend(crc.to_le_bytes());
        z.extend((data.len() as u32).to_le_bytes());
        z.extend((data.len() as u32).to_le_bytes());
        z.extend((name.len() as u16).to_le_bytes());
    };
    tail(&mut z);
    z.extend([0, 0]);
    z.extend(name);
    z.extend(data);
    let list = z.len() as u32;
    z.extend(b"PK\x01\x02\x0a\0\x0a\0\0\0\0\0\0\0\0\0");
    tail(&mut z);
    z.extend([0; 16]);
    z.extend(name);
    let size = z.len() as u32 - list;
    z.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
    z.extend(size.to_le_bytes());
    z.extend(list.to_le_bytes());
    z.extend([0, 0]);
    z
}
fn read(z: Vec<u8>) -> Result<Vec<u8>, String> {
    let text = |e| match e { Error::Bad(t) => t, Error::Output(e) => e.to_string() };
    let mut a = Archive::open(Cursor::new(z)).map_err(text)?;
    let mut all = Vec::new();
    a.unpack(0, |d| { all.extend_from_slice(d); Ok(()) }).map_err(text)?;
    Ok(all)
}

#[test]
fn checksums() {
    assert_eq!(!checksum(&crc_table(), !0, b"123456789"), 0xcbf4_3926);
}
#[test]
fn stored_files() {
    let z = stored(b"a", b"hello");
    assert_eq!(read(z.clone()).unwrap(), b"hello");
    assert_eq!(read([b"something in front".to_vec(), z.clone()].concat()).unwrap(), b"hello");
    // With a comment
    let mut c = z.clone();
    let n = c.len();
    c[n - 2] = 200;
    c.extend([b'x'; 200]);
    assert_eq!(read(c).unwrap(), b"hello");
}
#[test]
fn damaged_archives_are_errors() {
    let z = stored(b"name", b"hello, this is a text");
    for n in 0..z.len() {
        assert!(read(z[..n].to_vec()).is_err(), "{n} bytes");
    }
    // Any single byte: an error or the same text (dates and so on), never a crash or a wrong text
    for i in 0..z.len() {
        for v in [0, 1, 0x7f, 0xff] {
            let mut d = z.clone();
            d[i] = v;
            assert!(read(d).is_ok_and(|t| t == b"hello, this is a text") || v != z[i], "byte {i}");
            let mut d = z.clone();
            d[i] = v;
            if let Ok(t) = read(d) {
                assert_eq!(t, b"hello, this is a text", "byte {i} = {v}");
            }
        }
    }
}
#[test]
fn names_stay_in_the_folder() {
    assert_eq!(parts("a/b.txt").unwrap(), ["a", "b.txt"]);
    assert_eq!(parts("/etc//./x").unwrap(), ["etc", "x"]);
    assert_eq!(parts("8:x*/y. ").unwrap(), ["8_x_", "y._"]);
    assert!(parts("../x").is_none() && parts("a/../../x").is_none() && parts("/").is_none());
    assert_eq!(letters(b"dir\\file", false), "dir/file");
    assert_eq!(letters("gr\u{fc}n/x\u{1}".as_bytes(), true), "gr_n/x_");
}

/// Unpacks with a buffer of this size, and with pieces of input of any length
fn unpack(packed: &[u8], buffer: usize) -> Result<Vec<u8>, ()> {
    let (mut all, mut rest, mut turn) = (Vec::new(), packed, 0);
    let fetch = |to: &mut [u8]| {
        turn += 1;
        let n = rest.len().min(to.len()).min(1 + turn * 7 % 40);
        to[..n].copy_from_slice(&rest[..n]);
        rest = &rest[n..];
        Ok(n)
    };
    let write = |d: &[u8]| {
        all.extend_from_slice(d);
        if all.len() > 1 << 20 { Err(Error::Bad(String::new())) } else { Ok(()) }
    };
    inflate::inflate(&mut vec![0; buffer], fetch, write).map(|()| all).map_err(drop)
}
static SAMPLE: &[u8] = include_bytes!("sample.bin");
static PACKED: &[u8] = include_bytes!("sample.deflate"); // (with Python's zlib)
#[test]
fn pieces_of_any_size() {
    for buffer in [inflate::LEAST_BUFFER, 65, 100, 1000, 16384] {
        assert!(unpack(PACKED, buffer).unwrap() == SAMPLE, "{buffer}");
    }
}
#[test]
fn damaged_data_never_leaves_the_buffers() {
    // (`packed` checks its pointers in each round here)
    let mut random = 12345u32;
    let mut next = |n: usize| {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        random as usize % n
    };
    for n in 0..PACKED.len() {
        assert!(unpack(&PACKED[..n], 64 + n % 90).is_err(), "only {n} bytes");
    }
    for _ in 0..6000 {
        let mut d = PACKED[..1 + next(PACKED.len())].to_vec();
        for _ in 0..1 + next(3) {
            let last = 1 + next(d.len());
            let i = next(last);
            d[i] = next(256) as u8;
        }
        let _ = unpack(&d, 64 + next(200));
    }
}

fn packed(data: &[u8], piece: usize) -> Vec<u8> {
    let (mut z, mut rest) = (Vec::new(), data);
    let mut p = pack::Packer::new(|d| { z.extend_from_slice(d); Ok(()) });
    let sizes = p.file("a", 0, |b| {
        let n = b.len().min(rest.len()).min(piece);
        b[..n].copy_from_slice(&rest[..n]);
        rest = &rest[n..];
        Ok(n)
    });
    assert_eq!(sizes.ok().unwrap().0, data.len() as u32);
    assert!(p.finish().is_ok());
    z
}
/// Data of many kinds and lengths comes back as it was
#[test]
fn packing_and_unpacking() {
    let mut seed = 1u32;
    let mut random = move || { seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); seed >> 16 };
    for n in [0, 1, 2, 3, 4, 257, 258, 259, 32767, 32768, 32769, 33026, 33027, 65535, 65536, 65537, 66052, 131_072, 200_000] {
        for kind in 0..5 {
            let mut data: Vec<u8> = Vec::new();
            while data.len() < n {
                match kind {
                    0 => data.push(0),
                    1 => data.push(random() as u8),
                    2 => data.extend(format!("{} ", random() % 500).bytes()),
                    3 => data.push(b"ab"[(random() % 20 == 0) as usize]),
                    // Repetitions of any length and distance
                    _ => {
                        let (from, length) = (data.len().saturating_sub(random() as usize % 40000), random() as usize % 600);
                        for i in 0..length { data.push(data.get(from + i).copied().unwrap_or(i as u8)); }
                        data.push(random() as u8);
                    }
                }
            }
            data.truncate(n);
            let z = packed(&data, if kind == 2 { 777 } else { 16384 });
            assert!(z.len() < n + n / 1000 + 200, "{n} bytes of kind {kind} became {}", z.len());
            assert!(read(z).unwrap() == data, "{n} bytes of kind {kind}");
        }
    }
}
/// Frequencies like Fibonacci's numbers give the longest codes, longer than allowed
#[test]
fn very_long_codes() {
    let mut data = Vec::new();
    let (mut a, mut b) = (1, 1);
    for c in 0..21u8 {
        data.extend(vec![c * 7; a]);
        (a, b) = (b, a + b);
    }
    // (Mixed, so that there are no repetitions)
    let n = data.len();
    let mixed: Vec<u8> = (0..n).map(|i| data[i * 7919 % n]).collect();
    assert!(read(packed(&mixed, 5000)).unwrap() == mixed);
}
/// Codes of 15 bits for a length and a distance, with all of their extra bits, at every place in a byte: no other test needs as many bits at once
#[test]
fn most_bits_at_once() {
    struct Bits(Vec<u8>, u32);
    impl Bits {
        fn put(&mut self, value: u32, n: u32) {
            for i in 0..n {
                if self.1 % 8 == 0 { self.0.push(0); }
                *self.0.last_mut().unwrap() |= ((value >> i & 1) as u8) << (self.1 % 8);
                self.1 += 1;
            }
        }
        /// The code number `length` of a code with the lengths 1, 2, ... 14, 15, 15: ones, and a zero at its end
        fn code(&mut self, length: u32) { self.put((1 << (length - 1)) - 1, length); }
    }
    let mut z = Bits(Vec::new(), 0);
    z.put(1 | 2 << 1, 3); // the last block, with codes of its own
    z.put(29, 5);
    z.put(29, 5);
    z.put(15, 4);
    // The code for the lengths: 0 to 15 with 4 bits each
    for s in inflate::ORDER { z.put(if s < 16 { 4 } else { 0 }, 3); }
    let length = |z: &mut Bits, n: u32| z.put(n.reverse_bits() >> 28, 4);
    // 'a' 1 bit, ... 'm' 13 bits, the end 14 bits, 284 and 285 15 bits
    for s in 0..286 {
        length(&mut z, match s { 97..110 => s - 96, 256 => 14, 284 | 285 => 15, _ => 0 });
    }
    // The distances 16 to 29: 1 to 14 bits; the last two 15 bits
    for s in 0..30 { length(&mut z, match s { 15..28 => s - 14, 14 => 14, 28 | 29 => 15, _ => 0 }); }
    let mut want = Vec::new();
    for i in 0..32768u32 {
        let c = 1 + (i * i >> 3) % 13;
        z.code(c);
        want.push(96 + c as u8);
    }
    for i in 0..200u32 {
        for _ in 0..i % 3 { z.code(1); want.push(b'a'); }
        z.code(15); // 284: from 227 on, and 5 bits
        z.put(i % 31, 5);
        z.put((1 << 15) - 1, 15); // the distance 29: from 24577 on, and 13 bits
        z.put(i * 41 % 8192, 13);
        for _ in 0..227 + i % 31 { want.push(want[want.len() - 24577 - (i * 41 % 8192) as usize]); }
    }
    z.code(14);
    for size in [64, 100, 16384] {
        let (mut at, mut got, mut buffer) = (0, Vec::new(), vec![0; size]);
        let fetch = |b: &mut [u8]| { let n = b.len().min(z.0.len() - at); b[..n].copy_from_slice(&z.0[at..at + n]); at += n; Ok(n) };
        assert!(inflate::inflate(&mut buffer, fetch, |d| { got.extend_from_slice(d); Ok(()) }).is_ok(), "buffer {size}");
        assert!(got == want, "buffer {size}");
    }
}
#[test]
fn dates() {
    let date = |t: u32| { let d = pack::dos_time(t); (1980 + (d >> 25), d >> 21 & 15, d >> 16 & 31, d >> 11 & 31, d >> 5 & 63, (d & 31) * 2) };
    assert_eq!(date(0), (1980, 1, 1, 0, 0, 0));
    assert_eq!(date(951_827_696), (2000, 2, 29, 12, 34, 56));
    assert_eq!(date(1_798_761_598), (2026, 12, 31, 23, 59, 58));
}
#[test]
fn several_files() {
    let mut z = Vec::new();
    let mut p = pack::Packer::new(|d| { z.extend_from_slice(d); Ok(()) });
    assert!(p.folder("docs", 0).is_ok());
    for i in 0..3u8 {
        let mut data = vec![i; 1000 * i as usize];
        assert!(p.file(&format!("docs/{i}"), 0, |b| { let n = data.len(); b[..n].copy_from_slice(&data); data.clear(); Ok(n) }).is_ok());
    }
    assert!(p.finish().is_ok());
    let mut a = Archive::open(Cursor::new(z)).ok().unwrap();
    let list: Vec<_> = a.entries.iter().map(|e| (e.name.clone(), e.size, e.is_folder)).collect();
    assert_eq!(list, [("docs/".into(), 0, true), ("docs/0".into(), 0, false), ("docs/1".into(), 1000, false), ("docs/2".into(), 2000, false)]);
    for i in 1..4 {
        assert!(a.unpack(i, |d| { assert!(d.iter().all(|&b| b == i as u8 - 1)); Ok(()) }).is_ok());
    }
}
