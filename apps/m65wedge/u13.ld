/* m65wedge's driver: not a program but three pieces that install.c puts in place.
 *   .stub         $1EA5-$1EFF in bank 0, for good
 *   .restart      $1E18-$1E2F: RUN/STOP and RESTORE, for good (C's stack lies over it while C runs)
 *   near part     $1200-$1EA4 in bank 0 while C runs (its image is u13_near_image in the window page)
 *   far part      $50000-$5FFFF: the window page (entry.S, its end: the fast paths' state and buffers), the C
 *                 code and its far data
 * The zero page is all ours while C runs (entry.S saves BASIC's). */

__basic_zp_start = 0x0002;
__basic_zp_end = 0x0090; /* behind it is the KERNAL's: U13_KERNAL_ZP */

/* The math unit, as mega65.ld */
__div_busy = 0xd70f;
__div_out  = 0xd768;
__dma_inline = 0xD707;
__mult_a   = 0xd770;
__mult_b   = 0xd774;
__mult_out = 0xd778;

__rc0 = __basic_zp_start;
INCLUDE imag-regs.ld
__rc32 = __basic_zp_start + 32;
INCLUDE imag-regs-32.ld

MEMORY {
    zp : ORIGIN = __rc47 + 1, LENGTH = __basic_zp_end - (__rc47 + 1)
    ram (rwx) : ORIGIN = 0x1200, LENGTH = 0xca5
    stub (rx) : ORIGIN = 0x1ea5, LENGTH = 0x5b
    restart (rx) : ORIGIN = 0x1e18, LENGTH = 0x18
    far (rwx) : ORIGIN = 0x50000, LENGTH = 0xfc00 /* to U13_HISTORY_ADDR */
    /* The end of the window page: the fast paths' state and buffers (lld places no far code in "reserved" regions) */
    reserved_window (rw) : ORIGIN = 0x53000, LENGTH = 0x1000
}
REGION_ALIAS("c_readonly", ram)
REGION_ALIAS("c_writeable", ram)

__far_start = 0x50000;
__stack = 0x1ea5;

SECTIONS {
    .stub : { KEEP(*(.stub)) } >stub
    .restart : { KEEP(*(.restart)) } >restart
    INCLUDE c.ld
    .swap (NOLOAD) : { *(.swap .swap.*) } >ram /* the copy of bank 5's state, only while C runs */
    .ltext : { KEEP(*(.ltext.0u13win)) *(SORT_NONE(.ltext) SORT_NONE(.ltext.*)) } >far =0xD860D860
    .ldata : { *(.lrodata .lrodata.*) *(.ldata .ldata.*) } >far
    .lbss (NOLOAD) : {
        *(.lbss .lbss.*) *(COMMON)
        u13_near_image = .; /* the installer copies the near part here */
        . = . + ABSOLUTE(ADDR(.noinit) + SIZEOF(.noinit) - 0x1200);
    } >far
}
u13_near_used = ABSOLUTE(ADDR(.noinit) + SIZEOF(.noinit) - 0x1200);
__far_end = ADDR(.lbss) + SIZEOF(.lbss);
/* The far parts' zeros: .lbss and the window page's reserved end, cleared by the installer */
__lbss_start = ADDR(.lbss);
__lbss_size = SIZEOF(.lbss);

/* What C changes in the near part and must keep: written back into the image after each call (entry.S) */
u13_wb_start = ADDR(.data);
u13_lists_in_d = ABSOLUTE(ABSOLUTE(lists_in) - 0x50000);
u13_lists_out_d = ABSOLUTE(ABSOLUTE(lists_out) - 0x50000);
u13_wb_to = ABSOLUTE(ABSOLUTE(u13_near_image) - 0x50000 + ABSOLUTE(u13_wb_start) - 0x1200);
u13_wb_size = MAX(ADDR(.noinit) + SIZEOF(.noinit) - ADDR(.data), 1);

ASSERT(ADDR(.ltext) < 0x50100, "entry.S's code must be first in bank 5, in the window page")
/* The fast paths' state and buffers (entry.S, driver.c), at the reserved end of the window page */
u13_state = 0x53900;
u13_buffers = 0x53a00;
u13_iec_buffers = 0x53000; /* 7 pages */
u13_feed = 0x53700; /* 2 pages */
__u13bss_start = 0x53000;
__u13bss_size = 0x1000;
__far_image_end = ADDR(.ldata) + SIZEOF(.ldata);
ASSERT(ADDR(.lbss) + SIZEOF(.lbss) <= 0x5fc00, "the driver doesn't fit in bank 5")
/* The longest way through the calls needs 240 (2026-12-29; most frames are static) */
ASSERT(__stack - (ADDR(.swap) + SIZEOF(.swap)) > 320, "320 bytes or less for C's stack")
/* entry.S gives C the zero page as BASIC left it: nothing there may have to keep its value between calls */
ASSERT(SIZEOF(.zp.data) + SIZEOF(.zp.bss) == 0, "zero page variables with initial values or zeros: entry.S does not load them")
ASSERT(u13_common == 0x1ede, "unmap-basic.S has this address, and so has every program made until now")
ASSERT(u13_crunch == u13_stub + 3 * 28, "U13_CRUNCH_ENTRY in u13.h")
ASSERT(u13_restart == 0x1e24, "U13_RESTART in u13.h")
ASSERT(ADDR(.restart) + SIZEOF(.restart) == 0x1e2f, "U13_RESTART_ENTRY in u13.h (and m65fs has $1E30 and up)")
ASSERT(u13_key == u13_stub + 3 * 29, "U13_KEY_ENTRY in u13.h")
