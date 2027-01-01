// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
// m65wedge: what the assembly part (entry.S) and the C part (driver.c) share.
#ifndef U13_H
#define U13_H

#define U13_UNIT 13
#define U13_SLOTS 17   // channels 0-15, and 16: what is written to channel 15 (a command)
#define U13_COMMAND 16
// Files on external drives: slot 17 is what is written (one buffer for all, as each CLRCHN sends it), 18-23 the open files with
// what was read ahead. A seventh file goes to the ROM.
#define U13_IEC_OUT 17
#define U13_IEC 18
#define U13_ALL_SLOTS 24
#define U13_BUFFERS 6  // 0: the status (channel 15 read), 1: the command, 2-5 files and listings
#define U13_FILL 255   // bytes in a buffer at most (the length is a byte)

// The KERNAL's variables (system.src)
#define K_STATUS 0x90
#define K_VERIFY 0x93
#define K_LDTND 0x98
#define K_DFLTN 0x99
#define K_DFLTO 0x9a
#define K_EAL 0xad    // 4: end address of a LOAD, of a SAVE (eal+2: bank)
#define K_SAL 0xa9    // 4: SAVE start (sal+2: bank, sal+3: megabyte)
#define K_FNLEN 0xb7
#define K_LA 0xb8
#define K_SA 0xb9
#define K_FA 0xba
#define K_FNADR 0xbb  // 2
#define K_FNBANK 0xbd
#define K_FNBANKHI 0xbe
#define K_STAL 0xc0   // 2: SAVE start
#define K_MEMUSS 0xc2 // 2: LOAD address for sa 0
#define K_DSBANK 0xcc
#define K_DSBANKHI 0xcd
#define K_LAT 0x034c  // the file tables: logical file, device, secondary address (| $60)
#define K_FAT 0x0356
#define K_SAT 0x0360
#define K_DEFAULT_DRIVE 0x1106
#define K_FILES 10

// The memory that the C part takes while it runs (copied to bank 5 and back)
#define U13_NEAR 0x1200
#define U13_STUB 0x1ea5
#define U13_NEAR_SIZE (U13_STUB - U13_NEAR)
#define U13_STUB_SIZE (0x1f00 - U13_STUB)

// C has the zero page up to here, for itself (BASIC's is in u13_zp then). From here on it's the KERNAL's, as always.
#define U13_KERNAL_ZP 0x90
// While C runs, the state is in the near part, too, at its end (.swap, u13.ld): an access has 3 bytes there, and 14 in bank 5

#define U13_PATH_SIZE 512 // the installer's list of directories for programs

// The state in the window page: offsets in u13_state, arrays of U13_SLOTS
#define ST_KIND 0x00    // what a slot is (KIND_*)
#define ST_POS 0x18     // the next byte in its buffer
#define ST_LEN 0x30     // bytes in its buffer (reading)
#define ST_EOF 0x48     // 1: no more bytes after the buffer (reading)
#define ST_PAGE 0x60    // the window's high byte of its buffer (0: none)
#define ST_CUR_IN 0x78  // the slot of CHKIN
#define ST_CUR_OUT 0x79 // of CHKOUT
#define ST_OP 0x7a      // what C is to do (OP_*), and its slot
#define ST_SLOT 0x7b
#define ST_A 0x7c       // the caller's registers, and what goes back
#define ST_X 0x7d
#define ST_Y 0x7e
#define ST_Z 0x7f
#define ST_P 0x80
#define ST_CARRY 0x81   // 1: an error (A: its number)
#define ST_TMP 0x82
#define ST_OLD 0x84     // [2 * 13] the vectors before, minus 1 (for RTS), in the order of the stub's entries
#define ST_START 0xa0   // [4] the current directory (its first cluster; 0: the root), at first HYPPO's. Programs of our SDK read it (posix/file.c)
#define ST_KEY_OLD 0xa4 // [2] the vector for keys before, minus 1
#define ST_HELD 0xa6    // the modifier keys of a key that waits in the KERNAL's buffer while TAB types
#define ST_ERROR 0xa7    // the number of the error that stopped a program, before a line typed now, or $FF. Programs of our SDK read it (basic.c)
#define ST_LA 0xa8      // [24] a slot's logical file (external drives)
#define ST_IEC_IN 0xc0  // not 0: the KERNAL's input is one of our files on an external drive
#define ST_IEC_OUT 0xc1 // the slot that the output goes to, or 0
// TALK, LISTEN and so on with unit 13: BASIC's COPY between two units talks to the bus itself
#define ST_BUS_OLD 0xc2  // [12] the six vectors that are ours only while unit 13 is addressed
#define ST_BUS_ON 0xce   // not 0: they are
#define ST_BUS_MODE 0xcf // what CIOUT's bytes are (BUS_*)
#define ST_BUS_SA 0xd0   // the channel of an OPEN
#define ST_UP 0xd3       // 1: the cursor-up key is held with ALT, and the history has seen it
#define ST_FEED 0xd1     // [2] what TAB types: where its next character is in the window, high byte 0: nothing
// [4] the directory of the program that was loaded last (its first cluster), and bit 31, so that 0 is "not known". Programs of our SDK read it
#define ST_PROGRAM 0xd4
#define ST_SIZE 0xd8
// $539D8-$539FE, a fixed place: the stub's entries as jumps to the vectors before. Programs of our SDK put them in the
// stub while they run, as they may need bank 5 (unmap-basic.S)
#define ST_ASIDE 0xd8
#define ST_HISTORY 0xff // the history's first page in bank 5
#define BUS_NOTHING 0
#define BUS_DATA 1
#define BUS_NAME 2

// Kinds: bit 0 readable, bit 1 writable
#define KIND_CLOSED 0
#define KIND_READ 1
#define KIND_WRITE 2
#define KIND_COMMAND 3
#define KIND_ABSENT 4 // an external drive that didn't answer

// Operations of the C part
#define OP_OPEN 1
#define OP_CLOSE 2
#define OP_CLALL 3
#define OP_FILL 4   // a buffer for reading is empty
#define OP_FLUSH 5  // one for writing is full, or channel 15 got a RETURN
#define OP_LOAD 6
#define OP_SAVE 7
// OPEN, LOAD and SAVE of another unit: C does it if that is an external drive and the core has the IEC controller, or sets
// OP_PASS: the vector before gets it
#define OP_IEC_LOAD 8
#define OP_IEC_SAVE 9
#define OP_IEC_OPEN 10
#define OP_IEC_CLOSE 11
#define OP_BUS_TALK 12   // the secondary address (ST_SLOT) after TALK, after LISTEN; UNLISTEN
#define OP_BUS_LISTEN 13
#define OP_BUS_END 14
#define OP_REMEMBER 16  // a line in direct mode, for the history
#define OP_HISTORY 17   // ALT and cursor up or down while BASIC waits for a line; afterwards OP_COMPLETE
#define OP_COMPLETE 15   // TAB while BASIC waits for a line, or OP_PASS: it's an ordinary TAB
#define OP_RESTART 18   // RUN/STOP and RESTORE have set the KERNAL's vectors: ours again
#define OP_PASS 0xff

// The stub's entries, in this order: the vectors at $031A + 2 * these (STOP and the monitor's are not hooked), the last two TALK and
// LISTEN; then six more for V_BUS, which entry.S hooks while unit 13 is addressed: TALKSA, SECOND, ACPTR, CIOUT, UNTALK, UNLISTEN
#define U13_ENTRIES 13
#define U13_VECTOR_SLOTS {0, 1, 2, 3, 4, 5, 6, 8, 9, 11, 12, 13, 14}
#define U13_BUS_ENTRIES 6
#define V_BUS 0x0338
// The last entry: BASIC's vector for a line that was typed, before it is made into tokens (icrnch). Its old value is behind ST_OLD's others.
#define V_CRUNCH 0x0304
#define U13_CRUNCH_ENTRY 28 // it is that many times 3 bytes behind the stub's start
#define ST_CRUNCH_OLD (ST_OLD + 2 * U13_ENTRIES)
// And the editor's for a key ($FF: none), A, with its modifier keys, Y (keyscan_char). Ours only while BASIC waits for a line in direct
// mode: a program may use the KERNAL's keyboard and bank 5.
#define V_KEY 0x034a
#define U13_KEY_ENTRY 29
#define V_NMI 0x0318
// Where RUN/STOP and RESTORE go at last (BASIC's warm start, $2003)
#define V_RESTART 0x1100
#define U13_PARKED 0x1e18
#define U13_RESTART 0x1e24
#define U13_RESTART_ENTRY 135 // the low byte of its JSR's return address ($1E2E) - ($1EA5 + 2), as the others' 3 * number
#define U13_FEED_SIZE 512
// The lines typed last, one after the other with their 0, the newest first: the last pages of bank 5, for the program !HISTORY (rust/history),
// which finds the first one's number in ST_HISTORY
#define U13_HISTORY 1024
#define U13_HISTORY_ADDR 0x5fc00

// The screen editor's variables
#define K_TEXT 0x3b    // 2: BASIC's: where it reads its line
#define K_RUNMOD 0x7e  // BASIC's: bit 7 set while a program runs
#define K_NDX 0xd0     // characters in the keyboard buffer
#define K_KEYD 0x2b0   // the buffer: 10
#define K_LINE 0xc4    // 4: the cursor's row in the screen memory
#define K_SCLF 0xe6    // the window's columns, the first and the last
#define K_SCRT 0xe7
#define K_TBLX 0xeb    // the cursor's row and column
#define K_PNTR 0xec
#define K_COLUMNS 0xee // the last column of the screen
#define K_BITABL 0x1131 // a bit for each row, $80 first: it continues the row above

#endif
