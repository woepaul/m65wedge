// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! The drives, for df, mount and iec: only on the MEGA65
use crate::CARD;
use core::ffi::{CStr, c_char, c_int};
use std::ffi::CString;
use std::io;

unsafe extern "C" {
    fn dos_drive_kind(unit: u8, image: *mut c_char) -> *const c_char;
    fn dos_internal_unit(drive: u8) -> u8;
    fn dos_set_internal_units(first: u8, second: u8);
    fn dos_mount(unit: u8, image: *const c_char) -> c_int;
    fn dos_unmount(unit: u8) -> c_int;
    fn dos_space(unit: u8, free: *mut u32, all: *mut u32) -> c_int;
    fn dos_command_bytes(unit: u8, command: *const u8, length: u8) -> c_int;
}

/// "D81 image" and its file, "1571 drive", "No drive"
pub fn kind(unit: u8) -> (String, String) {
    let mut image = [0; 33];
    // SAFETY: at most 32 characters and a 0
    unsafe {
        let kind = CStr::from_ptr(dos_drive_kind(unit, image.as_mut_ptr())).to_string_lossy().into_owned();
        (kind, CStr::from_ptr(image.as_ptr()).to_string_lossy().into_owned())
    }
}
pub fn is_there(unit: u8) -> bool {
    internal().contains(&unit) || kind(unit).0 != "No drive"
}
/// The numbers of the two internal drives
pub fn internal() -> [u8; 2] {
    unsafe { [dos_internal_unit(0), dos_internal_unit(1)] }
}
pub fn set_internal(units: [u8; 2]) {
    unsafe { dos_set_internal_units(units[0], units[1]) }
}
/// "10" or "10:"
pub fn number(text: &str) -> Result<u8, String> {
    match text.trim_end_matches(':').parse() {
        Ok(n @ 8..=30) if n != 12 && n != CARD => Ok(n),
        Ok(n) if n == 12 || n == CARD => Err(format!("{n} is the SD card")),
        _ => Err(format!("'{text}' is no drive (8 to 30)")),
    }
}
/// `image` as the file system has it
pub fn mount(unit: u8, image: &str) -> io::Result<()> {
    let image = CString::new(image)?;
    if unsafe { dos_mount(unit, image.as_ptr()) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}
pub fn unmount(unit: u8) -> io::Result<()> {
    if unsafe { dos_unmount(unit) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}
/// Free and all KB; an error for a real drive
pub fn space(unit: u8) -> io::Result<(u32, u32)> {
    let (mut free, mut all) = (0, 0);
    if unsafe { dos_space(unit, &mut free, &mut all) } < 0 { Err(io::Error::last_os_error()) } else { Ok((free, all)) }
}
/// Another number for a drive on the serial bus, until it is switched off
pub fn renumber(old: u8, new: u8) -> Result<(), String> {
    let send = |command: &[u8]| unsafe { dos_command_bytes(old, command.as_ptr(), command.len() as u8) };
    // Small letters: the library makes the drive's capitals of them (and shifted ones of capitals)
    send(&[b'u', b'0', b'>', new]);
    if !is_there(new) {
        // The 1541 has no command for it: its two addresses in memory, for listening and for talking
        send(&[b'm', b'-', b'w', 119, 0, 2, new + 32, new + 64]);
    }
    if is_there(new) { Ok(()) } else { Err(format!("drive {old} doesn't take another number")) }
}
