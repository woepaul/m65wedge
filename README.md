# m65wedge

**Reads and writes the MEGA65's SD card as disk drive 13 in BASIC 65, and adds commands as on Linux.** The file system is based on the FAT32 implementation of [m65fs](https://github.com/woepaul/m65fs).

![m65wedge right after its start](docs/start.png)

```basic
dsave "mygame",u13
!ls -l /games
!cp 8:* /backup
!edit hello.bas
!boot 2
```

- **Unit 13 is the SD card, for [fast](#how-fast-it-is) reading and writing**, with almost everything a **real** drive can do: `DSAVE`, `DOPEN`, `PRINT#`, `COPY`, `RENAME`, `SCRATCH`, folders, long names. The ROM's own unit 12 can only load programs and show directories.
- **Programs with arguments:** `!name arguments` starts a PRG file from wherever you are ([more below](#programs-with-arguments)).
- **TAB** completes names and arguments, **ALT + cursor up** brings back the lines typed before.
- **Start another core** without the menu at power-on: `!boot 2` starts the one in slot 2, `!boot` says which one is running, `!flash` lists them all.
- **Drives with JiffyDOS** on the serial bus load about twice as fast as with the ROM. Drives without it work, too.
- It takes no BASIC memory. A reset or `GO64` removes it.

All of it is described in the [manual](apps/m65wedge/README.md). How the wedge works with the ROM, and what it depends on there, is in [ARCHITECTURE.md](ARCHITECTURE.md).

## Installing

Needs a MEGA65 with attic RAM, **ROM 920404 or later**, a current development core and a FAT32 SD card. Tested on an R6 with ROM 920423 and cores of December 2026; other models weren't tried.

1. Unpack the zip file of the [latest release](../../releases) and copy the folder `MEGA65` and the file `USE13.PRG` to the root of the SD card.
2. On the MEGA65: `RUN "USE13.PRG",U12`

That's all: type `!ls`. After a reset or power-on, do step 2 again. The short way for that is the F14 key (Shift-F13): copy `F14/MEGA65.D81` to the root of the card, too.
It replaces the Intro Disk if yours still has that name, so rename that first. More about it is in the manual.

To remove everything, delete `MEGA65/BIN`, `MEGA65/CFG`, `USE13.PRG` and this `MEGA65.D81`.

## Programs with arguments

BASIC has no way to give a program arguments, but it ignores what is behind `REM`. So the wedge turns the line that you type into an ordinary BASIC line:

| You type | BASIC gets |
|---|---|
| `!tree -l 1 /` | `run"tree",u13:rem -l 1 /` |
| `!cp "my game.prg" 8:` | `run"cp",u13:rem "my game.prg" 8:` |

- `TREE.PRG` is looked for in the current folder, then in the folders of `U13PATH.TXT` (`/MEGA65/BIN`), like `PATH` on Linux.
- The program finds the line in BASIC's input buffer at `$0200` and reads its arguments behind the `REM`. In C they come as `argc` and `argv`, in Rust from `std::env::args()`, if our toolchain compiled it. Any other program can look there, too.
- `"` keeps spaces in an argument, and `'` keeps everything up to the next `'`.
- Programs that know nothing of arguments start as well: `!mygame`.
- It can't get in the way of BASIC, where a line that begins with `!` is a syntax error. Without the wedge, the long form works with unit 12, in the program's folder: `run "tree",u12:rem -l 1 /`.

## How fast it is

Measured with version 0.3 on a MEGA65 R6 with ROM 920423 on 2027-01-01, averages over many rounds, by a PC's clock. Times include BASIC's own work: after loading, it goes through all lines of a program, which takes as long as
reading it from unit 13. 1 KB/s is 1000 bytes per second.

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

Unit 12 searches the folder from its start, and that takes longer for each file in front: small programs gain the most, in full folders. "Not possible" is `?DEVICE NOT PRESENT ERROR`. Writing is slower than reading,
because each sector is read back and compared.

## The commands

All of them know `--help`.

| | |
|---|---|
| `!ls`, `!tree`, `!find`, `!pwd`, `!cd` | look around (`!cd` is part of the wedge) |
| `!cp`, `!mv`, `!rm`, `!mkdir` | files and folders, also between the card, drives and disk images |
| `!cat` | shows ASCII and PETSCII texts and BASIC programs |
| `!edit` | an editor with windows, mouse and syntax colors, for ASCII, PETSCII and BASIC |
| `!zip`, `!unzip` | zip archives |
| `!jq` | shows JSON files and picks things out of them |
| `!mount`, `!df`, `!iec` | disk images, free space, the serial bus |
| `!cpu` | the CPU's speed, with a measurement |
| `!boot` | starts a core from another slot, or says which one is running |
| `!flash` | lists the cores in all slots, saves, copies, writes and erases them. Writing needs DIP switch 3 on, inside the MEGA65 (the core asks for that); slot 0 can only be read. Writing was tested only with a simulated chip, not on a real machine |
| `!history` | the lines typed before; `--save` keeps them for the next time |
| `!snake`, `!life` | a game, and Conway's Game of Life |
| `!lua` | Turbo Lua: Lua 5.4 with an editor, a debugger and help (only in the release, its source isn't here) |

## The source

| | |
|---|---|
| `apps/m65wedge/` | the driver (C and assembly) and its installer |
| `rust/` | the commands, and the crate `mega65` with screen, windows, keys and sound |
| `sdk/` | our disk code that the driver contains: FAT32, the SD card controller, the serial bus |

It is compiled with `mos32-mega65`, our own 32-bit toolchain for the MEGA65 (C and Rust, based on LLVM). **That toolchain isn't public, so you can read and change this code, but not build it at the moment.**

## Licence

Copyright (C) 2026-2027 Paul David Wögerer

The driver and the commands are free software under the **GNU General Public License, version 3** ([LICENSE](LICENSE)), without any warranty, and with [one more permission](EXCEPTION.txt): whoever passes the programs on doesn't have to supply the toolchain or its libraries. `rust/mega65`, `rust/snake`, `rust/life` and `sdk` are under the
Apache License 2.0 with the LLVM exception ([LICENSES](LICENSES)). Each file says which one is meant. Turbo Lua is under the MIT License, as Lua is.
What the programs contain from others is listed in the release, in `LICENSES.txt`.

## How it is made

This project uses agentic coding.
