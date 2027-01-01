# How m65wedge works with the ROM

m65wedge changes nothing in the ROM. It puts its own addresses into **vectors in RAM** that the KERNAL and BASIC jump through, answers what is meant for it, and passes everything else on to
the address that was there before. This file describes that interface: what the wedge hooks, what it reads and writes, and what it takes for granted.

It's written for two kinds of readers: those who want to change the wedge, and those who change the ROM and want to know [what would break it](#what-a-rom-must-keep). The addresses are those of ROM 920423.
How to use the wedge is in the [manual](apps/m65wedge/README.md).

- [Overview](#overview)
- [The vectors](#the-vectors)
- [Variables of the ROM](#variables-of-the-rom)
- [What the wedge expects from BASIC and the editor](#what-the-wedge-expects-from-basic-and-the-editor)
- [From a vector into the driver and back](#from-a-vector-into-the-driver-and-back)
- [Memory](#memory)
- [HYPPO and the hardware](#hyppo-and-the-hardware)
- [RUN/STOP and RESTORE, reset, GO64](#runstop-and-restore-reset-go64)
- [Interface for programs](#interface-for-programs)
- [What a ROM must keep](#what-a-rom-must-keep)

## Overview

```
 BASIC 65:  DSAVE "X",U13      PRINT#2      a typed line      waiting for a key
                 |                |              |                   |
 KERNAL:      SAVE             CHROUT            |                   |
                 |                |              |                   |
 vectors:     ($0332)          ($0326)        ($0304)             ($034A)
                 |                |              |                   |
                 +----------------+------+-------+-------------------+
                                         |
 stub, bank 0:                    $1EA5: JSR, far jump to bank 5
                                         |
 driver, bank 5:          for us?  --no--> the address that was in the vector before
                                         |
                                        yes: answered in assembly, or in C: FAT32 --> SD controller
                                                                            IEC   --> IEC controller
```

**Why this is enough for unit 13:** BASIC 65 handles unit 12 by itself, in a few commands. All other units go through the KERNAL, and neither BASIC nor the KERNAL treats unit 13 in a special way. So `DSAVE`, `DOPEN`,
`GET#`, `DIR`, `DS$`, `SCRATCH` and so on work with unit 13 as soon as the KERNAL's calls do. BASIC itself has only one hook, for typed lines.

## The vectors

Each is a 16-bit address in bank 0. The installer (`install.c`) remembers the old one and writes its own.

### Hooked for good

| Vector | KERNAL call | Ours if |
|---|---|---|
| `$031A` | `OPEN` | the unit is 13 or an external drive |
| `$031C` | `CLOSE` | the file is one of ours |
| `$031E` | `CHKIN` | the file is one of ours |
| `$0320` | `CHKOUT` | the file is one of ours |
| `$0322` | `CLRCHN` | never alone: we finish our part, then the old vector runs, too |
| `$0324` | `CHRIN` (`BASIN`) | the input is one of our files |
| `$0326` | `CHROUT` (`BSOUT`) | the output is one of our files |
| `$032A` | `GETIN` | the input is one of our files |
| `$032C` | `CLALL` | never alone, as `CLRCHN` |
| `$0330` | `LOAD` | the unit is 13 or an external drive |
| `$0332` | `SAVE` | the unit is 13 or an external drive |
| `$0334` | `TALK` | the unit is 13 |
| `$0336` | `LISTEN` | the unit is 13 |
| `$0304` | BASIC: make tokens from a line (`ICRNCH`) | never alone: we may change the line, then the old vector runs |
| `$1100` | where the ROM goes after RUN/STOP and RESTORE | always; hooked only if it was `$2003`, BASIC's warm start |

Not hooked: `STOP` (`$0328`), the monitor's vector (`$032E`), IRQ and BRK.

"External drive": a unit from 8 on, except 12 and the two internal drives, and only if the core has the IEC controller. Otherwise the ROM does it, as without the wedge. Unit 1 means BASIC's default unit.

### Hooked for a while

| Vector | What | When |
|---|---|---|
| `$0338`-`$0343` | `TALKSA`, `SECOND`, `ACPTR`, `CIOUT`, `UNTALK`, `UNLISTEN` | from `TALK` or `LISTEN` with unit 13 until `UNTALK` or `UNLISTEN`, so that other drives lose no time for each byte. BASIC's `COPY` between two units needs them, as it talks to the bus itself |
| `$034A` | the editor's vector for a key, before function keys are replaced by their texts | while BASIC waits for a line in direct mode: set in `CHRIN`, given back when the line arrives at `$0304`. A running program never has it |
| `$0318` | NMI | while C code runs: RESTORE is ignored then, as BASIC's memory isn't in its place |

### Calling conventions

- **KERNAL calls:** registers, carry and errors as documented for the KERNAL. Errors come back with the carry set and the number in A: 1 too many files, 2 file open, 4 file not found, 5 device not present, 6 not input file,
  7 not output file, 8 missing file name. B, Z and the map are as they were.
- **`CLOSE` with the carry set** closes channel 15 only in the KERNAL's table, without telling the drive. BASIC reads `DS$` that way.
- **The key vector:** A is the character in PETSCII, or `$FF` for none; Y the modifier keys (bit 4: ALT); the carry is set if the character comes from a function key's text. The editor calls it all the time while it waits.
- **The line vector:** the line is in the input buffer at `$0200`, and `$3B`/`$3C` points to its first character that isn't a space.

### Together with other programs

Who hooks a vector **after** the wedge gets the calls first and passes them on to it: that works. Programs that were there **before** it get all that isn't for the wedge. Nobody can take the wedge out again; a reset does that.

## Variables of the ROM

**r**: the wedge reads it, **w**: it writes it.

### The KERNAL's zero page

| Address | | What |
|---|---|---|
| `$90` | r w | status: `$01`/`$02` errors, `$10` `VERIFY` found a difference, `$40` end of file, `$80` no device |
| `$93` | r w | `LOAD`'s kind: bit 0 verify, bit 6 raw (no load address in the file) |
| `$98` | r w | number of open files |
| `$99`, `$9A` | r w | the units of input and output (0 keyboard, 3 screen) |
| `$A9`-`$AC` | r w | start: bits 16-27 of `SAVE`'s in `$AB`/`$AC`; `LOAD` leaves its own here, BASIC shows it |
| `$AD`-`$B0` | r w | end address: given to `SAVE`, left by `LOAD` |
| `$B7` | r w | length of the file name |
| `$B8`, `$B9`, `$BA` | r w | logical file, secondary address, unit |
| `$BB`-`$BE` | r w | address of the file name, 28 bits: low, high, bank, megabyte |
| `$C0`, `$C1` | r | `SAVE`'s start, lower 16 bits |
| `$C2`, `$C3` | r | `LOAD`'s address for secondary address 0 |
| `$CC`, `$CD` | r | bank and megabyte for the data of `LOAD` |

**This is why the wedge needs ROM 920404 or later:** older ROMs have the banks in other places. The installer doesn't look at the version, but at the KERNAL's `SETBNK` itself: `$3FF6B` must hold a `JMP`, and the code it leads to
must begin with `CMP #` (`$C9`).

### The screen editor's

| Address | | What |
|---|---|---|
| `$C4`-`$C7` | r | address of the cursor's row in the screen memory, 32 bits |
| `$D0` | r w | number of characters in the keyboard buffer |
| `$02B0`-`$02B9` | r w | the keyboard buffer: a key pressed while TAB "types" goes back to its front |
| `$E6`, `$E7` | r | the window's first and last column |
| `$EB`, `$EC` | r | the cursor's row and column |
| `$EE` | r | the screen's last column |
| `$1131`-`$1137` | r | a bit for each row, `$80` first: it continues the row above |

### File tables and system

| Address | | What |
|---|---|---|
| `$034C`, `$0356`, `$0360` | r w | 10 each: logical files, their units, their secondary addresses (with `$60`) |
| `$011C`, `$011D` | r | the lower half of the current memory map, in the form that `MAP` wants in A and X |
| `$02AF` | r w | which parts of bank 5 are taken, a bit for each 8 KB: must be 0 at the start, then the wedge sets it to `$FF`, and BASIC's graphics takes nothing there |
| `$1106` | r | the default unit (`SET DEF`) |
| `$10113`, `$10114` | r | the unit numbers of the internal drives, in the memory of the ROM's DOS |

### BASIC's

| Address | | What |
|---|---|---|
| `$0200`-`$02A0` | r w | the input buffer |
| `$3B`, `$3C` | r | pointer into it |
| `$7E` | r | bit 7: a program runs |
| `$02C7`, `$02C9` | r | the number of the last error (`ER`), and the high byte of its line (`EL`): `$FF` if there was none |

## What the wedge expects from BASIC and the editor

**`!` and `!CD` become BASIC commands.** In direct mode, a line that begins with `!` is rewritten in the input buffer before BASIC makes tokens from it. BASIC then executes it as if it had been typed:

| Typed | BASIC gets |
|---|---|
| `!tree` | `RUN"TREE",U13` |
| `!tree -l 1 /` | `RUN"TREE",U13:REM -L 1 /` |
| `!cd games` | `CHDIR"GAMES"` |
| `!cd 8:games` | `CHDIR"GAMES",U08:SET DEF 08` |

The arguments behind `REM` need nothing from BASIC but that it leaves the input buffer alone: the program finds them at `$0200`. Lines with a number aren't touched, nor is `!` inside of a program.

**TAB and ALT with the cursor keys are typed by the wedge.** The key vector hands the editor one character after the other, as if somebody typed them. Besides letters, the wedge uses these of the editor's control characters: ESC J (to the line's
start), ESC Q (clear to its end), `$8D` (new row, without executing the line) and `$14` (delete).

**ALT with the real cursor-up key** gives no character, so the wedge asks the hardware for it: `$D60F` bit 1 (the key) and `$D611` bit 4 (ALT).

**`DIR`, `DLOAD` and so on** work as with a disk drive: a listing is a BASIC program with the name `$`, commands and the status go through channel 15, and a command is executed at the RETURN or when the output ends.
`COPY` between two units reads the listing in steps of 32 bytes, so the lines for it have exactly this length.

## From a vector into the driver and back

BASIC's memory map shows only the lower 8 KB of RAM, so a vector has to point below `$2000`, where there's hardly any room. That's why there is a small **stub** there, and the driver is in bank 5.

1. Each vector points to a `JSR common` of its own in the stub. The return address on the stack says which one it was.
2. `common` saves the processor status, switches interrupts off and jumps far to `$50000`. The CPU then sees `$50000`-`$53FFF` at `$4000`-`$7FFF`.
3. **Fast paths** (`entry.S`): `CHRIN`, `GETIN` and `CHROUT` take a byte from a 256-byte buffer or put one there, without calling C. `CHKIN`, `CHKOUT` and `CLRCHN` mostly need only the file tables.
4. **All else is C** (`driver.c`). C needs zero page and some memory in bank 0. So DMA copies `$02`-`$8F` and `$1200`-`$1EA4` to bank 5 first and back afterwards. From `$90` on, the zero page is the KERNAL's, and C works with it
   in place.
5. If the call isn't ours, the old vector's address goes onto the stack, and the way back leads there, with all registers as they came.
6. The way back (`u13_exit`) restores the lower half of the memory map from `$011C`, where the KERNAL keeps the current one. The upper half was never changed.

**Interrupts are off while C runs**, for a `LOAD` until the file is loaded.

**The driver calls no routines of the ROM.** It only goes on to the old vectors, and to BASIC's warm or cold start after RESTORE. The installer prints its text with `CHROUT` (`$FFD2`).

`LOAD` and `SAVE` take addresses in the whole memory. What belongs into the areas that are copied away goes to the copies. Only the stub itself can't be loaded over: that ends with error 72 on channel 15.

## Memory

| Where | What | When |
|---|---|---|
| `$1EA5`-`$1EFE` | the stub | always |
| `$1E18`-`$1E2E` | the code for RUN/STOP and RESTORE | always |
| `$02`-`$8F`, `$1200`-`$1EA4` | C's zero page, data and stack | only while C runs; the contents are saved |
| `$50000`-`$5FFFF` | the driver: code, buffers, history | always |

In bank 5:

| Where | What |
|---|---|
| `$50000`-`$52FFF` | entry, fast paths, and the first part of the C code |
| `$53000`-`$53FFF` | what the fast paths need: buffers, and the driver's state at `$53900` |
| `$54000`-`$5FBFF` | C code and data, and the copies of the zero page and of `$1200`-`$1EA4` |
| `$5FC00`-`$5FFFF` | the history: lines in PETSCII, each with a 0 at its end, the newest first |

BASIC's program and variables lose nothing. What can't be used besides the wedge is graphics that need bank 5, and machine code in the places above.

## HYPPO and the hardware

**HYPPO is called only by the installer** (trap `$D640`), to read `U13PATH.TXT` and `HISTORY.TXT` and to find the current folder:

| A | Call | | A | Call |
|---|---|---|---|---|
| `$04` | current partition | | `$1A` | read a sector of a file |
| `$0A` | current folder | | `$20` | close a file |
| `$0C` | change the folder | | `$2E` | set the file name |
| `$18` | open a file | | `$34` | find a file |
| `$3C` | change to the root | | | |

`$0A` is new (development core since November 2026). Without it, unit 13 begins in the card's root.

**The driver has its own FAT32** (`sdk/fat32.c`) and works with the SD controller directly: `$D680` (command, status), `$D681`-`$D684` (sector), `$D689` bit 7 (which buffer is visible) and the sector buffer at `$FFD6E00`.
HYPPO has set up the card before. So unit 12 and unit 13 each have a current folder of their own.

Other hardware: the IEC controller (`$D697`-`$D69A`), the DMA controller, the math unit, the real-time clock (`$FFD7110`, for the dates of files), and `$D60F`/`$D611`/`$D613`/`$D614` (keys). For the picture at the start, the installer also uses the alternate palette.

## RUN/STOP and RESTORE, reset, GO64

- **RUN/STOP and RESTORE:** the ROM sets its vectors from `$0314` on again and ends with a jump through `$1100`. That one it leaves alone, and so the wedge comes back: it hooks those vectors again that lead into the ROM (`$C000` and up),
  switches small letters on and goes to `$2003`, BASIC's warm start. On its way, the ROM writes a 1 to `$50000` while it looks for memory; the wedge puts its own byte back there.
- **A reset and GO64** remove the wedge, as they set all vectors. C64 mode has its own KERNAL and never uses it.

## Interface for programs

Programs made with our library take all of BASIC's memory and maybe bank 5, too. They **park** the wedge: bank 5 is saved to attic RAM, and the stub's first 39 bytes are replaced by 13 jumps to the old vectors, which are ready at
`$539D8`. At the end, both come back. These addresses are fixed:

| Address | What |
|---|---|
| `$1EA5` | the stub; `20 DE 1E` (`JSR $1EDE`) there means: the wedge is installed and active |
| `$539A0` | the current folder of unit 13: its first cluster, 4 bytes, 0 is the root |
| `$539A7` | the number of the error that stopped the last BASIC program, or `$FF` |
| `$539D4` | the folder of the program that was loaded last, with bit 31 set; 0: not known |
| `$539D8` | 13 `JMP` to the old vectors, in the order of the first table |
| `$539FF` | the page of the history in bank 5 (`$FC`: it begins at `$5FC00`) |

If RUN/STOP and RESTORE hit while the wedge is parked, BASIC's zero page is lost. The code at `$1E24` sees that from the stub and goes to BASIC's cold start (`$2000`) instead.

## What a ROM must keep

If you change the ROM, these are the points the wedge depends on. If one of them has to change, please [open an issue](https://github.com/woepaul/m65wedge/issues).

1. **The vectors** `$0304`, `$0318`, `$031A`-`$0343`, `$034A` and `$1100`: their places, their order, and that KERNAL and BASIC use them for each call. For `$1100` also that its value is `$2003`.
2. **The variables** in the [tables above](#variables-of-the-rom), above all the KERNAL's zero page and the file tables.
3. **`$011C`** holds the current memory map whenever a vector is called.
4. **`$02AF`** says which parts of bank 5 are taken, and BASIC respects that.
5. **Units other than 12 go through the KERNAL**, in all of BASIC's commands.
6. **These places stay free** in bank 0: `$1E18`-`$1E2E` and `$1EA5`-`$1EFE`.
7. **The key vector's registers**, and that the editor takes a character from it that no key has made.
8. **The line vector comes before the tokens**, and `RUN` and `REM` leave the input buffer at `$0200` as it is.
9. **`SETBNK` begins with `CMP #`**, as the installer recognizes a ROM it can work with from that.

Things that may change without harm: all addresses inside of the ROM besides `$2000`, `$2003` and the KERNAL's jump table, BASIC's tokens, and everything about unit 12.
