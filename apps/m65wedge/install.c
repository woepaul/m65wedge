// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
// M65WEDGE.PRG: puts the driver in place and points the KERNAL's vectors at it.
// The driver's pieces come from build.sh (blobs.S); their addresses from driver.elf (-D on the command line).
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "u13.h"

extern const uint8_t stub_bin[], stub_end[], restart_bin[], restart_end[], near_bin[], near_end[], far_bin[];

#define VECTORS ((volatile uint16_t *)0x031a)
#define SYSTEM_ALLOC5 (*(volatile uint8_t *)0x02af)

static void at(uint32_t address, const void *from, uint16_t n) { memcpy((void *)address, from, n); }

// ---------------------------------------------------------------- the start picture
// The driver's own ready screen: a wedge that points to the text beside it, in pastel colors. Programs of our SDK switch to the
// characters with small letters, which have no triangles (the ROM's stripes end in hatched boxes then), but blocks of 2, 4 and 6 lines.
// (Not putchar or fputs: they would bring all of the file functions.)
static void out(uint8_t c) { __asm__ volatile("jsr $ffd2" : "+a"(c) : : "x", "y", "p", "memory"); }
static void text(const char *s) {
  for (; *s; s++)
    out(*s >= 'a' && *s <= 'z' ? *s - 0x20 : *s >= 'A' && *s <= 'Z' ? *s + 0x80 : *s);
}
enum { WEDGE_ROWS = 6, TEXT_COLUMN = 4 * WEDGE_ROWS / 2 + 4 };
// Rows are 4 characters longer than the one before, 1 for each two lines; the lower half is the upper one upside down.
static uint8_t wedge_step(uint8_t r) { return r < WEDGE_ROWS / 2 ? r : WEDGE_ROWS - 1 - r; }
static uint8_t row; // the next one
static void picture_row(const char *s) {
  const uint8_t wide = *(volatile uint8_t *)0xffd3031ul & 0x80; // else 40 columns: only the text
  uint8_t x = 0;
  if (wide && row < WEDGE_ROWS) {
    const uint8_t full = 4 * wedge_step(row);
    out(0x12); // reverse
    for (; x <= full; x++)
      out(' ');
    if (row < WEDGE_ROWS / 2) { // at the bottom of the character
      out(0xb7); // 6 lines
      out(0x92);
      out(0xa2); // 4
      out(0xaf); // 2
    } else { // at the top
      out(0xaf); // 6
      out(0xa2); // 4
      out(0x92);
      out(0xb7); // 2
    }
    x += 3;
  }
  if (wide && *s)
    for (; x < TEXT_COLUMN; x++)
      out(' ');
  text(s);
  out(13);
  row++;
}

// The wedge's colors are none of BASIC's 32: characters with the attributes "bold" and "reverse" take theirs from the VIC-IV's alternate
// palette. That is the normal one after a reset; now a copy of it, with six other colors (16 to 21).
#define PALETTE_BANK (*(volatile uint8_t *)0xffd3070ul) // bits 7-6: the CPU's, 5-4: the screen's, 1-0: the alternate one
#define PALETTE ((volatile uint8_t *)0xffd3100ul)       // red, green, blue: 256 each, the half bytes swapped
static void color_picture(void) {
  enum { ALTERNATE = 2 };
  static const uint8_t pastel[3][WEDGE_ROWS] = {
      // lavender, sky, mint, lemon, peach, rose
      {0xd0, 0xa8, 0xb0, 0xf8, 0xf8, 0xf8},
      {0xb8, 0xd8, 0xf0, 0xf0, 0xc8, 0xa8},
      {0xf8, 0xf8, 0xc0, 0xa8, 0xa0, 0xb8}};
  if (!(*(volatile uint8_t *)0xffd3031ul & 0x80))
    return;
  const uint8_t bank = PALETTE_BANK;
  if ((bank >> 4 & 3) == ALTERNATE)
    return;
  for (uint16_t i = 0; i < 0x300; i++) {
    PALETTE_BANK = (bank & 0x3f) | (bank << 2 & 0xc0);
    const uint8_t c = PALETTE[i];
    PALETTE_BANK = (bank & 0x3f) | ALTERNATE << 6;
    PALETTE[i] = c;
  }
  for (uint8_t i = 0; i < WEDGE_ROWS; i++) {
    for (uint8_t k = 0; k < 3; k++)
      PALETTE[k * 0x100u + 16 + i] = pastel[k][i] >> 4 | pastel[k][i] << 4;
    volatile uint8_t *to = (volatile uint8_t *)0xff80000ul + i * 80;
    for (uint8_t x = 0; x < 4 * wedge_step(i) + 4; x++)
      to[x] = 0x60 | i;
  }
  PALETTE_BANK = (bank & 0xfc) | ALTERNATE;
}

// What scripts/lzpack.py packed
static void unpack(uint8_t *to, const uint8_t *from) {
  for (uint8_t t; (t = *from++);) {
    uint8_t n = t;
    const uint8_t *copy = from;
    if (t < 128) {
      from += n;
    } else {
      n = t - 124;
      copy = to - (from[0] | (uint16_t)from[1] << 8);
      from += 2;
    }
    do // (not memcpy: a copy may begin in what it writes)
      *to++ = *copy++;
    while (--n);
  }
}

_Static_assert(U13_STATE_ADDR + ST_ASIDE == 0x539d8, "unmap-basic.S has the address, too");
// HYPPO's call A with X and Y. The carry: it worked. A, X and Y come back in hyppo_axy.
static volatile uint8_t hyppo_axy[3] __asm__("hyppo_axy") __attribute__((used));
static uint8_t hyppo(uint8_t a, uint8_t x, uint8_t y) {
  uint8_t ok;
  __asm__ volatile("phz\n\tsta $d640\n\tclv\n\tsta hyppo_axy\n\tstx hyppo_axy+1\n\tsty hyppo_axy+2\n\tlda #0\n\trol a\n\tplz"
                   : "=a"(ok), "+x"(x), "+y"(y)
                   : "a"(a)
                   : "p", "memory");
  return ok;
}

// The folders as on Linux, "PRG lookup: /MEGA65/BIN:/TOOLS"; what doesn't fit beside the picture goes into the next line
enum { LOOKUP = sizeof "PRG lookup: " - 1, LOOKUP_WIDTH = 80 - TEXT_COLUMN - 1 };
static char lookup[LOOKUP_WIDTH + 1] = "PRG lookup: ";
static uint8_t lookup_length = LOOKUP;
static void show_folder(const char *folder) { // NULL: the end
  const uint8_t n = folder ? strlen(folder) : 0;
  if (lookup_length > LOOKUP) {
    if (folder)
      lookup[lookup_length++] = ':';
    if (!folder || lookup_length + n >= LOOKUP_WIDTH) {
      lookup[lookup_length] = 0;
      picture_row(lookup);
      memset(lookup, ' ', LOOKUP);
      lookup_length = LOOKUP;
    }
  }
  for (uint8_t i = 0; i < n && lookup_length < LOOKUP_WIDTH - 1; i++)
    lookup[lookup_length++] = folder[i];
}

// HYPPO takes a name only from the start of a page below $7E00, where this program has nothing free: BASIC's line for a moment
static uint8_t find(const char *name) {
  char saved[24];
  volatile char *const page = (volatile char *)0x0200;
  for (uint8_t i = 0; i < sizeof saved; i++) {
    saved[i] = page[i];
    page[i] = name[i];
    if (!name[i])
      break;
  }
  const uint8_t known = hyppo(0x2e, 0, 2);
  for (uint8_t i = 0; i < sizeof saved; i++) {
    const char c = name[i];
    page[i] = saved[i];
    if (!c)
      break;
  }
  return known && hyppo(0x34, 0, 0);
}
enum { NO_FILE = 0xff };
static uint8_t open_file(const char *name) { return find(name) && hyppo(0x18, 0, 0) ? hyppo_axy[0] : NO_FILE; }
#define SECTOR ((const volatile uint8_t *)0xffd6e00ul)

// The lines that !HISTORY --SAVE wrote: from the folder CFG beside ours, or from ours. The newest first, as the driver has them
static void read_history(uint8_t installed) {
  static const char name[] = "HISTORY.TXT"; // (HYPPO didn't find M65WEDGE.HISTORY: a long name in two parts)
  uint8_t number = open_file(name);
  if (number == NO_FILE && installed && find("..") && hyppo(0x0c, 0, 0) && find("CFG") && hyppo(0x0c, 0, 0))
    number = open_file(name);
  if (number == NO_FILE)
    return;
  uint8_t *to = (uint8_t *)U13_HISTORY_ADDR, *line = to, *const end = to + U13_HISTORY - 1;
  uint16_t n;
  do {
    if (!hyppo(0x1a, number, 0))
      break;
    n = hyppo_axy[1] | (uint16_t)hyppo_axy[2] << 8;
    for (uint16_t i = 0; i < n && to < end; i++) {
      const uint8_t c = SECTOR[i];
      if (c != '\n' && c != '\r' && c) {
        if (to - line < 160) // BASIC's line
          *to++ = c;
      } else if (to != line) {
        *to++ = 0;
        line = to;
      }
    }
  } while (n == 512 && to < end);
  if (to >= end) // the oldest lost its end
    while (to > line)
      *--to = 0;
  hyppo(0x20, number, 0);
}

// U13PATH.TXT beside this program: where the driver looks for programs that aren't in the current directory. A directory in each line,
// # begins a comment. To the driver as strings behind each other, with an empty one at the end; the driver's memory is zero before.
// With this file, this is the folder of the programs (/MEGA65/BIN), not one to work in: both units begin at the card's root.
static void read_path(void) {
  const uint8_t number = open_file("U13PATH.TXT");
  if (number == NO_FILE) {
    read_history(0);
    return;
  }
  if (hyppo(0x1a, number, 0)) { // the first sector is enough
    const uint16_t n = hyppo_axy[1] | (uint16_t)hyppo_axy[2] << 8;
    const volatile uint8_t *from = SECTOR;
    char *to = (char *)U13_PATH_ADDR, *line = to, *const end = to + U13_PATH_SIZE - 2;
    for (uint16_t i = 0; i <= n && i < 512; i++) {
      uint8_t c = i < n ? from[i] : '\n';
      if (c >= 0xc1 && c <= 0xda) // PETSCII capitals
        c -= 0x80;
      if (c >= ' ') {
        if (to < end)
          *to++ = c;
        continue;
      }
      while (to > line && to[-1] == ' ')
        to--;
      if (to == line || *line == '#') {
        to = line;
        continue;
      }
      *to++ = 0;
      show_folder(line);
      line = to;
    }
    *line = 0;
    show_folder(NULL);
  }
  hyppo(0x20, number, 0);
  read_history(1);
  hyppo(0x04, 0, 0);               // the current disk
  hyppo(0x3c, hyppo_axy[0], 0);    // its root, for unit 12
  for (uint8_t k = 0; k < 4; k++)  // and for the driver
    ((volatile uint8_t *)(U13_STATE_ADDR + ST_START))[k] = 0;
}

// With a section it's never far code (build.sh says why)
__attribute__((section(".text.main"))) int main(void) {
  static const uint8_t slots[U13_ENTRIES] = U13_VECTOR_SLOTS;
  if (VECTORS[slots[0]] == U13_STUB_ADDR) {
    puts("m65wedge is installed already.");
    return 0;
  }
  // The driver reads the KERNAL's zero page as ROM 920404 and later have it (fnbank $BD, fnbankhi $BE, dsbank
  // $CC): their SETBNK (JMP at $FF6B, the KERNAL in $3E000-$3FFFF) starts with CMP #$80, the old one with STA $BD.
  const volatile uint8_t *jump = (const volatile uint8_t *)0x3ff6bul;
  if (jump[0] != 0x4c || *(const volatile uint8_t *)(0x30000ul | jump[1] | (uint16_t)jump[2] << 8) != 0xc9) {
    puts("m65wedge needs ROM 920404 or later.");
    return 1;
  }
  if (SYSTEM_ALLOC5 & U13_ALLOC5) {
    puts("Bank 5 is in use.");
    return 1;
  }
  // The far part, its zeros, the near part's image, then the stub
  unpack((uint8_t *)U13_FAR_ADDR, far_bin);
  memset((void *)U13_LBSS_ADDR, 0, U13_LBSS_SIZE);
  memset((void *)U13_BSS_ADDR, 0, U13_BSS_SIZE);
  memset((void *)U13_HISTORY_ADDR, 0, U13_HISTORY);
  ((volatile uint8_t *)U13_STATE_ADDR)[ST_HISTORY] = U13_HISTORY_ADDR >> 8 & 0xff;
  at(U13_IMAGE_ADDR, near_bin, near_end - near_bin);
  __asm__ volatile("sei");
  at(U13_STUB_ADDR, stub_bin, stub_end - stub_bin);
  volatile uint8_t *old = (volatile uint8_t *)(U13_STATE_ADDR + ST_OLD);
  for (uint8_t k = 0; k < U13_ENTRIES; k++) {
    uint16_t v = VECTORS[slots[k]] - 1; // for RTS
    old[2 * k] = v;
    old[2 * k + 1] = v >> 8;
    volatile uint8_t *aside = (volatile uint8_t *)(U13_STATE_ADDR + ST_ASIDE) + 3 * k;
    aside[0] = 0x4c; // JMP
    aside[1] = v + 1;
    aside[2] = (uint16_t)(v + 1) >> 8;
  }
  for (uint8_t k = 0; k < U13_ENTRIES; k++)
    VECTORS[slots[k]] = U13_STUB_ADDR + 3 * k;
  // BASIC's vector for typed lines (!NAME ARGUMENTS)
  volatile uint16_t *const crunch = (volatile uint16_t *)V_CRUNCH;
  const uint16_t before = *crunch - 1;
  ((volatile uint8_t *)(U13_STATE_ADDR + ST_CRUNCH_OLD))[0] = before;
  ((volatile uint8_t *)(U13_STATE_ADDR + ST_CRUNCH_OLD))[1] = before >> 8;
  *crunch = U13_STUB_ADDR + 3 * U13_CRUNCH_ENTRY;
  // RUN/STOP and RESTORE: not if somebody else is there, or a ROM that has its warm start elsewhere
  at(U13_PARKED, restart_bin, restart_end - restart_bin);
  volatile uint16_t *const restart = (volatile uint16_t *)V_RESTART;
  if (*restart == 0x2003)
    *restart = U13_RESTART;
  // Unit 13 starts in HYPPO's current directory, as the ROM's unit 12, or at the root (read_path) (getcwd, $0A: its first cluster in A/X/Y/Z)
  static uint8_t hyppo_q[4] __asm__("hyppo_q") __attribute__((used));
  uint8_t ok;
  __asm__ volatile("phz\n\tlda #$0a\n\tsta $d640\n\tclv\n\tsta hyppo_q\n\tstx hyppo_q+1\n\tsty hyppo_q+2\n\t"
                   "stz hyppo_q+3\n\tlda #0\n\trol a\n\tplz"
                   : "=a"(ok)
                   :
                   : "x", "y", "p", "memory");
  for (uint8_t k = 0; k < 4; k++)
    ((volatile uint8_t *)(U13_STATE_ADDR + ST_START))[k] = ok ? hyppo_q[k] : 0;
  SYSTEM_ALLOC5 |= U13_ALLOC5;
  __asm__ volatile("cli");
  out(0x93); // a clear screen
  picture_row("m65wedge 0.3");
  picture_row("github.com/woepaul");
  picture_row("");
  picture_row("The SD card is unit 13");
  picture_row("!name runs a program, TAB completes names");
  picture_row("ALT + cursor up: the lines typed before");
  read_path();
  while (row < WEDGE_ROWS)
    picture_row("");
  color_picture();
  return 0;
}
