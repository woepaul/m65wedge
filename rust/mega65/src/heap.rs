// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! The heap has a fast part, 30 to 100 KB of chip RAM, and a slow one, megabytes of attic RAM, where each byte read costs 14 cycles more, and each one written 3.
//! Whoever comes first gets the fast one.

unsafe extern "C" {
    static mut __heap_prefer_slow: u8;
}

/// What FUNCTION allocates comes from the slow part: for large tables, or what is needed only once in a while, so that the fast part stays free for the rest.
/// ```
/// let help = mega65::heap::slow(|| std::fs::read_to_string("13:HELP.TXT"));
/// ```
pub fn slow<T>(function: impl FnOnce() -> T) -> T {
    set(1, function)
}

/// Inside of `slow`: for something that is used often after all.
pub fn fast<T>(function: impl FnOnce() -> T) -> T {
    set(0, function)
}

fn set<T>(value: u8, function: impl FnOnce() -> T) -> T {
    unsafe {
        let before = __heap_prefer_slow;
        __heap_prefer_slow = value;
        let result = function();
        __heap_prefer_slow = before;
        result
    }
}

/// How much of the fast part the program needs, in bytes: once in the program itself, not in a library (the linker adds them up).
/// Without it, the linker keeps 24 to 32 KB for the heap if the program is too large for the chip RAM, and gives the rest to code. With it, more
/// code goes to the slow attic RAM, what is used least first. At most about 110 KB; the linker warns if it can't be had.
/// ```
/// mega65::fast_heap!(size_of::<Table>() + 10_000);
/// ```
#[macro_export]
macro_rules! fast_heap {
    ($bytes:expr) => {
        const _: () = {
            #[used]
            #[unsafe(link_section = ".fast_heap_size")]
            static SIZE: u32 = ($bytes) as u32;
        };
    };
}
