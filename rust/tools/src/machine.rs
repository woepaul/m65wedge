// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! What the MEGA65 does through our C library, and the same on the PC and the simulator for the tests
#[cfg(all(target_os = "mega65", not(mos32_sim)))]
mod here {
    use crate::Entry;
    use core::ffi::{CStr, c_char, c_int, c_void};
    use std::ffi::CString;
    use std::io;

    unsafe extern "C" {
        fn dos_default_unit() -> u8;
        fn dos_drive_in_folder(unit: u8) -> bool;
        fn dos_dir_type() -> u8;
        fn dos_abandon(fd: c_int) -> c_int;
        fn __rust_dir(path: *const c_char, entry: unsafe extern "C" fn(*const c_char, u32, bool, *mut c_void), context: *mut c_void) -> c_int;
        fn __rust_dir_stat(to: *mut [u32; 4]); // size, time, folder, read only
        fn open(path: *const c_char, flags: c_int, ...) -> c_int;
        fn write(fd: c_int, from: *const u8, n: usize) -> isize;
        fn close(fd: c_int) -> c_int;
    }
    const WRITE_NEW: c_int = 1 | 0x40 | 0x200; // O_WRONLY, O_CREAT, O_TRUNC

    pub fn default_unit() -> u8 {
        unsafe { dos_default_unit() }
    }
    pub fn in_folder(unit: u8) -> bool {
        unsafe { dos_drive_in_folder(unit) }
    }
    pub fn current_folder() -> String {
        let all = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        crate::split_unit(&all).1.into()
    }
    pub use mega65::keys::stop_was_pressed as stopped;

    fn name(path: &str) -> io::Result<CString> {
        CString::new(path).map_err(|_| io::ErrorKind::InvalidInput.into())
    }
    pub fn list(path: &str) -> io::Result<Vec<Entry>> {
        unsafe extern "C" fn entry(name: *const c_char, _: u32, _: bool, list: *mut c_void) {
            // SAFETY: as the C library calls it
            unsafe {
                let name = CStr::from_ptr(name).to_string_lossy().into_owned();
                if name != "." && name != ".." {
                    let mut s = [0; 4];
                    __rust_dir_stat(&mut s);
                    (*list.cast::<Vec<Entry>>()).push(Entry { name, size: s[0], is_folder: s[2] != 0, is_read_only: s[3] != 0, kind: dos_dir_type() });
                }
            }
        }
        let path = name(path)?;
        let mut all: Vec<Entry> = Vec::new();
        if unsafe { __rust_dir(path.as_ptr(), entry, (&raw mut all).cast()) } < 0 { Err(io::Error::last_os_error()) } else { Ok(all) }
    }

    /// A new file, or a new content for an old one. Only `finish` puts it on the card; without it the old one stays.
    pub struct Output(c_int);
    impl Output {
        pub fn create(path: &str) -> io::Result<Output> {
            let path = name(path)?;
            let fd = unsafe { open(path.as_ptr(), WRITE_NEW, 0o666) };
            if fd < 0 { Err(io::Error::last_os_error()) } else { Ok(Output(fd)) }
        }
        pub fn write(&mut self, mut data: &[u8]) -> io::Result<()> {
            while !data.is_empty() {
                let n = unsafe { write(self.0, data.as_ptr(), data.len()) };
                match n {
                    1.. => data = &data[n as usize..],
                    0 => return Err(io::ErrorKind::WriteZero.into()),
                    _ => return Err(io::Error::last_os_error()),
                }
            }
            Ok(())
        }
        pub fn finish(self) -> io::Result<()> {
            let fd = self.0;
            core::mem::forget(self);
            if unsafe { close(fd) } < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
        }
    }
    impl Output {
        /// Gives it up. True: on a real drive a part of it is there now (the drive writes at once).
        pub fn abandon(self) -> bool {
            let fd = self.0;
            core::mem::forget(self);
            unsafe { dos_abandon(fd) != 0 }
        }
    }
    impl Drop for Output {
        fn drop(&mut self) {
            unsafe { dos_abandon(self.0) };
        }
    }

    /// Asks for y or n
    pub fn ask(question: &str) -> bool {
        use mega65::keys::{self, Key};
        print!("{question} (y/n) ");
        let _ = io::Write::flush(&mut io::stdout());
        keys::flush();
        let yes = loop {
            match keys::wait() {
                Key::Char('y' | 'Y') => break true,
                Key::Char('n' | 'N') => break false,
                k if k.is_stop() => break false,
                _ => {}
            }
        };
        println!("{}", if yes { "yes" } else { "no" });
        yes
    }
    pub fn rows() -> usize {
        24
    }
    /// For the next page; false: the end
    pub fn more() -> bool {
        use mega65::keys::{self, Key};
        print!("-- more --");
        let _ = io::Write::flush(&mut io::stdout());
        let k = keys::wait();
        println!();
        !(k.is_stop() || matches!(k, Key::Char('q' | 'Q' | '\u{1b}')))
    }
}

#[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
mod here {
    use crate::Entry;
    use std::{fs, io};

    pub fn default_unit() -> u8 {
        crate::CARD
    }
    pub fn in_folder(_: u8) -> bool {
        false
    }
    pub fn current_folder() -> String {
        std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    }
    pub fn stopped() -> bool {
        false
    }
    pub fn list(path: &str) -> io::Result<Vec<Entry>> {
        fs::read_dir(path)?
            .map(|e| {
                let e = e?;
                let m = e.metadata()?;
                Ok(Entry { name: e.file_name().to_string_lossy().into(), size: if m.is_dir() { 0 } else { m.len() as u32 }, is_folder: m.is_dir(), is_read_only: m.permissions().readonly(), kind: 0 })
            })
            .collect()
    }
    /// As on the MEGA65: the old file stays until `finish`
    pub struct Output {
        path: String,
        data: Vec<u8>,
    }
    impl Output {
        pub fn create(path: &str) -> io::Result<Output> {
            if fs::metadata(path).is_ok_and(|m| m.is_dir()) {
                return Err(io::ErrorKind::IsADirectory.into());
            }
            Ok(Output { path: path.into(), data: Vec::new() })
        }
        pub fn write(&mut self, data: &[u8]) -> io::Result<()> {
            self.data.extend_from_slice(data);
            Ok(())
        }
        pub fn abandon(self) -> bool {
            false
        }
        pub fn finish(self) -> io::Result<()> {
            fs::write(&self.path, &self.data)
        }
    }
    pub fn ask(question: &str) -> bool {
        println!("{question} (y/n)");
        let mut line = String::new();
        io::stdin().read_line(&mut line).is_ok() && line.starts_with(['y', 'Y'])
    }
    pub fn rows() -> usize {
        usize::MAX
    }
    pub fn more() -> bool {
        true
    }
}
pub use here::*;
