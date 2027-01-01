# m65wedge

**Reads and writes the MEGA65's SD card as disk drive 13 in BASIC 65, and adds commands as on Linux.** The file system is based on the FAT32 implementation of [m65fs](https://github.com/woepaul/m65fs).

```basic
DSAVE "MYGAME",U13
!LS -L /GAMES
!CP 8:* /BACKUP
!EDIT HELLO.BAS
!BOOT 2
```

- **Unit 13 is the SD card, for reading and writing**, with what a real drive can do: `DSAVE`, `DOPEN`, `PRINT#`, `COPY`, `RENAME`, `SCRATCH`, folders, long names. The ROM's own unit 12 can only load programs and show directories. Loading is two to three times faster, too.
- **Programs with arguments:** `!NAME ARGUMENTS` starts a PRG file from wherever you are ([more below](#programs-with-arguments)).
- **TAB** completes names and arguments, **ALT + cursor up** brings back the lines typed before.
- **Start another core** without the menu at power-on: `!BOOT 2` starts the one in slot 2, `!BOOT` says which one is running, `!FLASH` lists them all.
- Faster external drives on the serial bus (1541, 1571 ...).
- It takes no BASIC memory. A reset or `GO64` removes it.

All of it is described in the [manual](apps/m65wedge/README.md).

## Installing

Needs a MEGA65 with attic RAM, **ROM 920404 or later**, a current development core and a FAT32 SD card. Tested on an R6 with ROM 920423 and cores of December 2026; other models weren't tried.

1. Unpack the zip file of the [latest release](../../releases) and copy the folder `MEGA65` and the file `USE13.PRG` to the root of the SD card.
2. On the MEGA65: `RUN "USE13.PRG",U12`

That's all: type `!LS`. After a reset or power-on, do step 2 again. The short way for that is the F14 key (Shift-F13): copy `F14/MEGA65.D81` to the root of the card, too.
It replaces the Intro Disk if yours still has that name, so rename that first. More about it is in the manual.

To remove everything, delete `MEGA65/BIN`, `MEGA65/CFG`, `USE13.PRG` and this `MEGA65.D81`.

## Programs with arguments

BASIC has no way to give a program arguments, but it ignores what is behind `REM`. So the wedge turns the line that you type into an ordinary BASIC line:

| You type | BASIC gets |
|---|---|
| `!TREE -L 1 /` | `RUN"TREE",U13:REM -L 1 /` |
| `!CP "MY GAME.PRG" 8:` | `RUN"CP",U13:REM "MY GAME.PRG" 8:` |

- `TREE.PRG` is looked for in the current folder, then in the folders of `U13PATH.TXT` (`/MEGA65/BIN`), like `PATH` on Linux.
- The program finds the line in BASIC's input buffer at `$0200` and reads its arguments behind the `REM`. In C they come as `argc` and `argv`, in Rust from `std::env::args()`, if our toolchain compiled it. Any other program can look there, too.
- `"` keeps spaces in an argument, and `'` keeps everything up to the next `'`.
- Programs that know nothing of arguments start as well: `!MYGAME`.
- It can't get in the way of BASIC, where a line that begins with `!` is a syntax error. Without the wedge, the long form works with unit 12, in the program's folder: `RUN "TREE",U12:REM -L 1 /`.

## The commands

All of them know `--HELP`.

| | |
|---|---|
| `!LS`, `!TREE`, `!FIND`, `!PWD`, `!CD` | look around (`!CD` is part of the wedge) |
| `!CP`, `!MV`, `!RM`, `!MKDIR` | files and folders, also between the card, drives and disk images |
| `!CAT` | shows ASCII and PETSCII texts and BASIC programs |
| `!EDIT` | an editor with windows, mouse and syntax colors, for ASCII, PETSCII and BASIC |
| `!ZIP`, `!UNZIP` | zip archives |
| `!JQ` | shows JSON files and picks things out of them |
| `!MOUNT`, `!DF`, `!IEC` | disk images, free space, the serial bus |
| `!CPU` | the CPU's speed, with a measurement |
| `!BOOT` | starts a core from another slot, or says which one is running |
| `!FLASH` | lists the cores in all slots, saves, copies, writes and erases them. Writing needs DIP switch 3 on, inside the MEGA65 (the core asks for that); slot 0 can only be read. Writing was tested only with a simulated chip, not on a real machine |
| `!HISTORY` | the lines typed before; `--SAVE` keeps them for the next time |
| `!SNAKE`, `!LIFE` | a game, and Conway's Game of Life |
| `!LUA` | Turbo Lua: Lua 5.4 with an editor, a debugger and help (only in the release, its source isn't here) |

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
