# m65wedge

**The MEGA65's SD card as disk drive number 13, for BASIC 65.** The ROM can load programs from the card (unit 12), but not save, open files or delete anything there. With
m65wedge the card behaves like a real drive: load, save, files, `COPY`, `RENAME`, `SCRATCH` and so on work with `U13`, folders included.

It also takes over the drives on the serial (IEC) bus, 1541, 1571 and so on. Those with JiffyDOS load about twice as fast as with the ROM. Nothing to type differently there.

```basic
RUN "M65WEDGE.PRG",U12       : REM once; it stays until a reset or GO64
DIR U13
DSAVE "MYGAME",U13
```

**The short way:** everything is in one folder, `/MEGA65/BIN`: `M65WEDGE.PRG`, its `U13PATH.TXT` and the programs for `!name`. With `USE13.PRG` in the card's root, `RUN "USE13.PRG",U12` after a reset
installs it and makes 13 the default unit (`SET DEF 13`); both units are at the card's root then. It is a BASIC program (`use13.bas`): change the folder there if yours is another one.

**With F14 (Shift-F13):** `mega65.d81` (made by `build.sh`) in the card's root, with `USE13.PRG`. HYPPO attaches the image with this name after a reset, BASIC starts its `AUTOBOOT.C65` (`autoboot.bas`), which takes the
image away again (drive 8 is the floppy drive then), puts `RUN "USE13.PRG",U12` on F14 and deletes itself: the machine looks as always, and F14 installs the driver when you want it. It works from the root, where you are after a reset;
in another folder of unit 12 it's `FILE NOT FOUND`. F14's own function (insert a space) is gone until `KEY RESTORE`. To be without it, delete or rename `MEGA65.D81`. It replaces the Intro Disk if yours still has
that name. **A drive on the serial bus that is switched off can stop the MEGA65 at the banner then** (a fault of the ROM's autostart, mega65-rom-public#169): switch it on or unplug it.

Needs ROM 920404 or later (the installer checks) and a FAT32 card. Unit 12 stays as it is. The program is 32 KB; installed, it takes no BASIC memory.

## What you can do

### Programs and memory

| | |
|---|---|
| `DLOAD "GAME",U13`, `RUN "GAME",U13`, `LOAD "GAME",13` | load, run |
| `DSAVE "GAME",U13`, `DSAVE "@GAME",U13` | save; `@` replaces an existing file |
| `DVERIFY "GAME",U13` | compare with memory |
| `BLOAD "DATA",P($40000),U13`, `BSAVE "DATA",P($40000) TO P($48000),U13` | any memory, also the attic RAM (`P($8000000)`) |

### Programs from everywhere: `U13PATH.TXT`

**`!name arguments`** starts a program from unit 13: `!tree -l 1 /` is short for `run "tree",u13:rem -l 1 /`. Only for lines that you type, as the first character. It can't disturb anything: to BASIC
alone, a line that begins with `!` is a syntax error. In an argument, `"` keeps spaces, and `'` keeps everything up to the next `'`: `!jq '.games[] | select(.year < 1985)' games.json`.

**`!cd folder`** changes the folder (the program `!pwd` shows it): `!cd /labs/native`, `!cd ..`, and `!cd` alone for the card's root. It becomes BASIC's `CHDIR`, and `SET DEF` where a unit is named: after `!cd 8:`, drive 8 is where
files are, after `!cd /` the card again. `8:` alone leaves that drive's folder as it is, `!cd 8:/` goes to its root, `!cd 8:sub` to a folder there (D81, 1581). It has to be the first thing in the line. `!cd --help` shows all this. TAB offers the folders. **`!ls`** (`rust/ls`, in `/MEGA65/BIN`) shows a folder or a drive as on Linux: `!ls -l 8:`.

**TAB completes names** while you type a line: programs behind `!` (`!tr` and TAB is `!tree `), files and folders behind a program's name (with `SET DEF 13`, or behind `13:`, as `SET DEF` says where files are), and with `SET DEF 13` also behind an open quote (`CHDIR "NA` and
TAB is `CHDIR "NATIVE/`). Behind `RUN`, `LOAD`, `DLOAD`, `DSAVE` and `DVERIFY` these are programs (and folders), behind `CHDIR` folders, behind `MOUNT` disk images, else all files. It adds what all names that fit have in common; if there is nothing to add, it lists them and types your line again. Everywhere else TAB is the TAB it was, and in programs, too.

**TAB knows a program's arguments**, if its file says them: `!cpu --m` and TAB is `!cpu --measure `, and TAB behind `!cpu ` shows all of them. A program says them with one line,
`MEGA65_USAGE("--all --help *")` in C (`mega65/info.h`) or `mega65::usage!("--all --help *");` in Rust; `*` stands for file names, and without it TAB offers none. The driver only reads the
first 512 bytes of the file for that and doesn't start the program. Programs without it: file names, as before.

**ALT and cursor up** bring back the lines you typed before, one after the other, also those that started programs; ALT and cursor down go forward again, at the end to an empty line. **Type the beginning first**, and you get only the lines that start like that: `!find *` and ALT and cursor up is the last search with a `*`. (What counts is what is left of the cursor.) RETURN runs the line, or you change it first.
The last 1000 characters are kept until a reset. Lines with a number aren't: they are in your program.

**`!history`** (`rust/history`) shows these lines, the oldest first. **`!history --save`** keeps them: in `/MEGA65/CFG/HISTORY.TXT` (`CFG` beside the program's folder; if there is none, in its own folder). m65wedge
loads that file whenever it is started. It is a text file with a line for each, the newest first; delete it to begin with an empty history. Nothing is saved by itself.

As `PATH` on Linux: a text file `U13PATH.TXT` beside `M65WEDGE.PRG` names the folders where programs are looked for if they aren't in the current one. With `SET DEF 13` tools feel like commands of BASIC:

```
# one folder in a line, from the card's root
/MEGA65/BIN
/MY/TOOLS
```
```basic
CHDIR "2SID"
!tree
```

- It is read **once, when the driver is loaded** (its first 512 bytes); the installer shows the folders (`PRG lookup: /MEGA65/BIN:/MY/TOOLS`). With this file, units 12 and 13 begin at the card's root, without it in the folder where the driver was started. After a change: reset, and load the driver again.
- The current folder comes first, then the lines in their order. A name with `*`, `?` or `/` is only looked for where it says.
- Only `RUN`, `DLOAD`, `LOAD`, `BLOAD` and `BOOT` look there. `OPEN`, `DOPEN`, `DVERIFY`, saving, `SCRATCH` and `DIR` never leave the current folder.
- The program itself begins in the current folder. The second part of a large one (`TREE.BIN`) comes from where the first was found; other files that it needs, such as `BAT`'s, it doesn't find there.

### Files

```basic
10 DOPEN#2,"NOTES,S",W,U13 : PRINT#2,"HELLO" : DCLOSE#2       : REM write
20 APPEND#2,"NOTES",U13 : PRINT#2,"MORE" : DCLOSE#2           : REM add to it
30 DOPEN#2,"NOTES,S",U13 : INPUT#2,A$ : PRINT A$ : DCLOSE#2   : REM read
40 OPEN 2,13,2,"NOTES,S,R" : GET#2,A$ : CLOSE 2               : REM the classic way
50 TYPE "NOTES",U13
```

`ST` is 64 with the last byte, as with a drive. Up to four files at a time, one of them for writing.

### Folders and housekeeping

| | |
|---|---|
| `DIR U13`, `DIR "G*",U13`, `LOAD "$",13` | the directory; `*` and `?` match. **The first line is the path of the current folder** (`/GAMES/NEW`), the last entry is `".."` |
| cursor up to the line `".."`, type `CHDIR` over the number, RETURN | one folder up (with unit 13 as the default) |
| `CHDIR "GAMES",U13`, `CHDIR "..",U13`, `CHDIR "/",U13` | change the folder: one down, one up, the top |
| `SCRATCH "OLD*",U13` | delete files |
| `RENAME "A" TO "B",U13` | rename |
| `COPY "A",U13 TO "B"`, `CONCAT "A" TO "B",U13` | copy a file, add A to the end of B |
| `COPY "*",U8 TO U13`, `COPY "GAME",U13 TO U8` | **copy between the card and any other drive**, disk images too; the files keep their names |
| `OPEN 15,13,15,"MD:NEW":CLOSE 15` | make a folder (BASIC's `MKDIR` is for the internal drives only) |
| `OPEN 15,13,15,"RD:NEW":CLOSE 15` | remove an empty folder |
| `PRINT DS$` | the status, as from a drive: `00, OK,00,00` |
| `SET DEF 13` | makes it the default: `DIR`, `RUN "GAME"`, `DSAVE "GAME"` without `,U13` |

The command channel (`OPEN 15,13,15`) takes `S:`, `R:new=old`, `C:new=old,old`, `MD:`, `RD:`, `CD:name`, `CD/`, `/`, `I`, `UI` and `UJ`.

**Programs made with our toolchain** (Turbo Lua, Rust, C) that you start from unit 13 begin in that unit's folder, and find their files there. For them `12:NAME`, `13:NAME` and, if 13 is the default unit, `NAME` are the same file.
`RUN "BAT"` starts `BAT.PRG`, even if there is a folder `BAT` beside it.

It starts in the folder where the ROM's unit 12 is when you install it (with a HYPPO from the core's development branch since November 2026), otherwise at the top.

### Names

- Long file names are shown and found; upper and lower case don't matter.
- The extension is the file type: `NOTES,S` is `NOTES.SEQ` on the card, a program is `.PRG`, `,U` is `.USR`. You don't have to type it: `RUN "GAME"` finds `GAME.PRG`. A file with
  exactly the name you typed comes first.
- The files are ordinary FAT32 files: a PC reads and writes them.

### Drives on the serial bus (units 8 to 30)

With the core's IEC controller (cores since 0.97), `LOAD`, `SAVE`, `VERIFY`, `OPEN`, `GET#`, `INPUT#`, `PRINT#`, `CLOSE`, `DIR`, `RECORD` and `DS$` go through our own code instead of the
ROM's. Block commands and relative files work, too. Only `COPY` between two units uses the ROM's bus routines for them. It uses JiffyDOS if the drive has it, else the plain protocol. RUN/STOP ends a transfer that got stuck.

The internal drives, disk images and printers stay with the ROM.

## How fast it is

Measured with version 0.3 on a MEGA65 R6 with ROM 920423 on 2027-01-01, by the PC's clock. **BASIC's `TI` can't measure unit 12**: it stands still while the ROM reads the card.

| | unit 12 (ROM) | unit 13 (m65wedge) |
|---|---|---|
| **read** 50 KB (`RUN`, a tiny program with data behind it) | 118 ms, 435 KB/s | 55 ms, **927 KB/s** |
| **write** 60 KB (`BSAVE`, replacing a file) | not possible | 348 ms, **177 KB/s** |
| `RUN`, 1 KB, the first file in its folder | 9 ms | **7 ms** |
| `RUN`, 1 KB, behind 60 other files | 73 ms | **17 ms** |
| `RUN`, 8 KB | 38 ms | **22 ms** |
| `RUN`, 50 KB, all of it BASIC lines | 170 ms | **105 ms** |
| `DIR`, 66 files | 200 ms | **154 ms** |
| `TYPE`, 8 KB (mostly the screen) | **471 ms** | 500 ms |
| `BLOAD`, 60 KB | not possible | **76 ms** |
| read 200 lines, 4 KB, with `INPUT#` | not possible | **89 ms** |
| write 200 lines, 4 KB, with `PRINT#` | not possible | **154 ms** |

Unit 12 searches the folder from its start, and that takes longer for each file in front of the one it looks for.

Loading is close to what the SD controller can do: it needs 0.45 ms for each sector of 512 bytes, our code adds 12 %. In `RUN`, about half of the time for a large program is BASIC, which links its lines
again. Saving is slower, as every sector is read back and compared.

The external drive, a 1571 with JiffyDOS in its 1541 mode, was measured on 2026-12-26, with our own build of the core:

| 8 KB | ROM | m65wedge |
|---|---|---|
| load | 22.8 s | **9.8 s** |
| save | 34.7 s | **20.9 s** |
| relative files | 42 s | 42 s |

Only the 1571 was tested; a 1541, a 1581 or an SD2IEC should work, but we have none.

## Safety

- A file being written is separate until it is closed; only then does it get its place in the folder and replace an old one. If the power goes before, the old file is still there.
- Every sector is read back after writing.
- It writes only to the FAT32 partition's files, never to the partition table or the system partition.

## Limits

- Only one file on the card can be open for writing at a time.
- On external drives, up to six files at a time; a seventh goes through the ROM.
- No relative files (`RECORD`) and no block commands on the card itself, and no access into disk images: mount those with `MOUNT` as before.
- It uses bank 5 (`$50000`-`$5FFFF`) and `$1EA5`-`$1EFF` in bank 0. **Don't load anything into bank 5.** (Programs made with this toolchain, as Turbo Lua, may use it: they save the driver and put it back when they end.) BASIC's graphics knows that the bank is taken.
- `COPY "*",U13 TO U8` stops at the first file whose name is longer than 16 characters: BASIC steps through the directory in lines of 32 bytes. Copy the others by name.
- A bug of the ROM (920423): `COPY` between two units finds nothing if the statement before was an `OPEN`. `POKE 189,0` before it helps. It happens with other drives, too.
- Inside a program, BASIC doesn't renew `DS$` after `COPY`, `RENAME` and `SCRATCH` (with any drive). Read channel 15 instead.
- Interrupts are off during a transfer, so music played by an interrupt stops for that time.
- A reset or `GO64` removes it; C64 mode never uses it.
- `DIR` can show at most 65535 blocks free.

## How it works

The vectors and variables of the ROM that it uses, and its memory: [ARCHITECTURE.md](../../ARCHITECTURE.md).

## Licence

GPL-3.0: [LICENSE](../../LICENSE). The disk code in `sdk/` is under the Apache License 2.0 with the LLVM exception.
