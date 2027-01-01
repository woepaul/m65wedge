// Code and data that a program seldom needs, such as help texts: always in the slow attic RAM
// (when the program has one, see attic.ld), so that the fast memory stays for the rest.
#ifndef MEGA65_ATTIC_H
#define MEGA65_ATTIC_H

// A function: far, never inlined (that would take its code to the caller). Only for functions
// the program's own code calls (static, or with LTO); others stay near.
#define __attic_code __attribute__((section(".ltext.attic"), noinline))

// An object, with its name: __attic_data(help) static const char help[] = ...
#define __attic_data(name) __attribute__((section(".ldata.attic." #name)))
#define __attic_rodata(name) __attribute__((section(".lrodata.attic." #name)))
// A variable that is 0 at the start: it takes no room in the program's file (with __attic_data it does).
#define __attic_bss(name) __attribute__((section(".lbss.attic." #name)))

#endif
