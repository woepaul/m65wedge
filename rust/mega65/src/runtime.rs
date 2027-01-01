// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//! For programs without `std` (feature "runtime"): the heap, `print!`, panics, `main`. 29 KB less than with `std`.
use core::alloc::{GlobalAlloc, Layout};
use core::ffi::c_void;
use core::fmt;

unsafe extern "C" {
    fn malloc(n: usize) -> *mut c_void;
    fn realloc(p: *mut c_void, n: usize) -> *mut c_void;
    fn __malloc_slow(n: usize) -> *mut c_void;
    fn __realloc_slow(p: *mut c_void, n: usize) -> *mut c_void;
    static __heap_prefer_slow: u8;
    fn aligned_alloc(align: usize, n: usize) -> *mut c_void;
    fn free(p: *mut c_void);
    fn putchar(c: i32) -> i32;
    fn exit(code: i32) -> !;
    static __console_leave: Option<unsafe extern "C" fn()>;
}

struct Heap;
const MALLOC_ALIGN: usize = 4;
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe {
            if l.align() <= MALLOC_ALIGN {
                if __heap_prefer_slow != 0 { __malloc_slow(l.size()) as *mut u8 } else { malloc(l.size()) as *mut u8 }
            } else { aligned_alloc(l.align(), l.size().next_multiple_of(l.align())) as *mut u8 }
        }
    }
    unsafe fn dealloc(&self, p: *mut u8, _: Layout) {
        unsafe { free(p as *mut c_void) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        unsafe {
            if l.align() <= MALLOC_ALIGN {
                return if __heap_prefer_slow != 0 { __realloc_slow(p as *mut c_void, n) } else { realloc(p as *mut c_void, n) } as *mut u8;
            }
            let q = self.alloc(Layout::from_size_align_unchecked(n, l.align()));
            if !q.is_null() {
                core::ptr::copy_nonoverlapping(p, q, l.size().min(n));
                self.dealloc(p, l);
            }
            q
        }
    }
}
#[global_allocator]
static HEAP: Heap = Heap;

pub struct Stdout;
impl fmt::Write for Stdout {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            unsafe { putchar(b as i32) };
        }
        Ok(())
    }
}
#[doc(hidden)]
pub fn _print(a: fmt::Arguments) {
    let _ = fmt::Write::write_fmt(&mut Stdout, a);
}
#[macro_export]
macro_rules! print { ($($a:tt)*) => { $crate::runtime::_print(::core::format_args!($($a)*)) } }
#[macro_export]
macro_rules! println {
    () => { $crate::print!("\n") };
    ($($a:tt)*) => { $crate::runtime::_print(::core::format_args!("{}\n", ::core::format_args!($($a)*))) };
}
/// The program's start: `#![no_std] #![no_main]` and `mega65::main!(main);` with `fn main()`.
#[macro_export]
macro_rules! main {
    ($f:path) => {
        const _: () = {
            #[unsafe(export_name = "main")]
            extern "C" fn start() -> i32 { $f(); 0 }
        };
    };
}


#[panic_handler]
fn panic(i: &core::panic::PanicInfo) -> ! {
    // Windows and the screen close first, or nobody could read the message
    if let Some(leave) = unsafe { __console_leave } {
        unsafe { leave() };
    }
    println!("{i}");
    unsafe { exit(101) }
}
