# m65wedge

**The MEGA65's SD card as disk drive 13, and commands as on Linux, in BASIC 65.**

```basic
DSAVE "MYGAME",U13                 : REM save, open files, delete, folders: all on the SD card
!LS -L /GAMES                      : REM ! starts a program from everywhere, with arguments
!CP 8:* /BACKUP                    : REM between the card and any drive
!EDIT HELLO.BAS
```

- **Unit 13 is the SD card** with everything a real drive can do: `DSAVE`, `DOPEN`, `COPY`, `RENAME`, `SCRATCH`, folders, long names. It loads up to three times faster than the ROM's unit 12.
- **`!NAME ARGUMENTS`** starts a program from a list of folders, like `PATH` on Linux. **TAB** completes names and arguments, **ALT + cursor up** brings back the lines typed before.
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

Much of this was written with the help of Claude (Anthropic).
