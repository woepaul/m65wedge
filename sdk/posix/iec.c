// External drives without the ROM: the four functions file.c does its transfers with (__kernal_open, _close, _read, _write; the
// names are from the time when only the KERNAL did this), for units on the IEC bus with the core's IEC controller ($D697-$D69A).
// Internal drives (disk images, the floppy) go on to the ROM, and so does everything if the core has no such controller.
//
// The controller makes the timing of each byte, in the best protocol the drive has: plain, JiffyDOS or fast (C128). Between two
// bytes the bus waits for us, so interrupts and hypervisor traps do no harm. See docs/iec-design.md of the native toolchain.
//
// A transfer stays open after a call (TALK or LISTEN), so that reading a file in pieces needs only one: the next call for
// another channel ends it.
#include <mega65/attic.h>
#include <stdbool.h>
#include <stdint.h>

#define __near __attribute__((address_space(2)))
#define IO(a) (*(volatile uint8_t __near *)(a))
// IEC_NO_ROM: only units on the bus, all code in fast memory, for a driver that is behind the KERNAL's vectors itself (m65wedge)
#ifdef IEC_NO_ROM
#define COLD __attribute__((minsize))
#define FAR_DATA __attribute__((section(".lbss.channels"))) // bank 0 has little room there
#else
#define COLD __attic_code __attribute__((minsize))
#define FAR_DATA
#endif

unsigned char __rom_open(unsigned char lfn, unsigned char unit, const char __near *name, unsigned char channel,
                         unsigned char length);
void __rom_close(unsigned char lfn);
unsigned short __rom_read(unsigned char lfn, unsigned char count, char __near *to);
unsigned short __rom_write(unsigned char lfn, unsigned char count, const char __near *from);

#define EVENTS IO(0xd697)  // bit 5: ready for a command; bits 0-2 can be written and read: is the controller there?
#define COMMAND IO(0xd698) // read: what happened, and the lines
#define DATA IO(0xd699)
#define DEVICE IO(0xd69a) // the addressed drive: bit 7 there, 6 has JiffyDOS, 5 fast
#define FRAMES IO(0xd7fa)
enum { HAS_JIFFY = 0x40 };
#define RASTER IO(0xd012)
enum { READY = 0x20 };
enum { NO_DEVICE = 0x80, END = 0x40, CLK_HIGH = 8, DATA_HIGH = 4, TIMEOUT = 2 };
enum { ABORT = 0x00, RESTART = 0x01, ATN_BYTE = 0x30, SEND = 0x31, RECEIVE = 0x32, SEND_LAST = 0x34, TURN = 0x35, RELEASE_ATN = 0x41,
       JIFFY = 0x4a, FAST = 0x46, NOT_FAST = 0x66, RELEASE = 0x4c, SET_READY_LIMIT = 0x85 };
enum { GAVE_UP = 0x01 }; // our own bit in what run() returns

#ifndef LIMIT
#define LIMIT 30 // seconds
#endif
enum { CHANNELS = 16, SECOND = 50 };
static struct channel {
  uint8_t lfn; // 0: free
  uint8_t unit, number;
} channels[CHANNELS] FAR_DATA;

static enum { IDLE, TALKS, LISTENS } phase;
static struct channel *current; // the one that talks or listens
static bool has_byte;           // the last byte written waits: the drive wants to know which one is the last
static uint8_t byte;

// A write was broken off (no answer, or RUN/STOP): the drive itself may report "ok" for it. file.c reads and clears it.
bool __iec_broken;

// At least n raster lines of 64 us
COLD static void lines(uint8_t n) {
  for (n++; n; n--) {
    const uint8_t line = RASTER;
    while (RASTER == line)
      ;
  }
}

COLD static bool stop_pressed(void) {
  IO(0xd614) = 7;
  return !(IO(0xd613) & 0x80);
}

// The bus as nobody uses it
COLD static void release_bus(void) {
  COMMAND = RELEASE;
  lines(16);
  phase = IDLE;
}

// A command and the wait for its end: 0, or the bits that say what went wrong. A drive that works on its disk holds the bus for
// seconds; one that is off, forever.
COLD static uint8_t run(uint8_t command) {
  COMMAND = command;
  (void)EVENTS; // "not ready" shows a few cycles later
  (void)EVENTS;
  if (!(EVENTS & READY)) {
    uint8_t frame = FRAMES, seconds = 0, left = SECOND;
    while (!(EVENTS & READY)) {
      if (FRAMES == frame)
        continue;
      frame = FRAMES;
      if (!--left) {
        left = SECOND;
        seconds++;
      }
      if (seconds == LIMIT || (seconds && stop_pressed())) {
        COMMAND = ABORT;
        release_bus();
        return GAVE_UP;
      }
    }
  }
  return COMMAND & (NO_DEVICE | TIMEOUT);
}

COLD static uint8_t put(uint8_t command, uint8_t value) {
  DATA = value;
  return run(command);
}

// Ends the transfer that is open, with a pause before ATN. After the last byte the drive sent it needs 60 us, else it sends that
// again. After the last byte we sent, a 1571 in 1571 mode hangs if ATN comes 20 to 35 us later, because the controller lets go
// of CLK then (tests/iec/window.c; 40 us to 5 ms are safe).
COLD static void finish(void) {
  if (phase == LISTENS && has_byte && put(SEND_LAST, byte))
    __iec_broken = true;
  has_byte = false;
  if (phase == IDLE) // also if that was broken off
    return;
  lines(2);
  put(ATN_BYTE, phase == TALKS ? 0x5f : 0x3f);
  release_bus();
}

// Is the controller there? Tried once; then it gets its settings.
COLD static bool controller(void) {
  static uint8_t state; // 1 no, 2 yes
  if (!state) {
    state = 1;
    EVENTS = 5;
    if ((EVENTS & 0x0f) == 5) {
      EVENTS = 2;
      if ((EVENTS & 0x0f) == 2)
        state = 2;
    }
    EVENTS = 0;
    if (state == 2) {
      COMMAND = ABORT; // of a program before us: a reset of the MEGA65 over the network doesn't reach the controller
      COMMAND = RESTART;
      release_bus();
      COMMAND = JIFFY;
      // The fast protocol, if the controller keeps the limit set here: then it answers with the one before, else with 0.
      put(SET_READY_LIMIT, 1);
      put(SET_READY_LIMIT, 1);
      const bool fast = DATA == 1;
      put(SET_READY_LIMIT, 0);
      COMMAND = fast ? FAST : NOT_FAST;
    }
  }
  return state == 2;
}

// Not an internal drive, and the core has the controller
COLD bool __iec_on_the_bus(uint8_t unit) {
  const volatile uint8_t *internal = (const volatile uint8_t *)0x10113; // the ROM DOS's unit numbers
  return unit != internal[0] && unit != internal[1] && controller();
}

COLD static struct channel *find(uint8_t lfn) {
  for (struct channel *c = channels; c < channels + CHANNELS; c++)
    if (c->lfn == lfn)
      return c;
  return 0;
}

// TALK or LISTEN and the secondary address: 0 if the drive is there
COLD static uint8_t begin(struct channel *c, uint8_t talk_or_listen, uint8_t secondary) {
  finish();
  // A drive that is off holds the lines
  for (uint8_t i = 0; (COMMAND & (CLK_HIGH | DATA_HIGH)) != (CLK_HIGH | DATA_HIGH); i++) {
    if (i == 250)
      return NO_DEVICE;
    lines(16);
  }
  uint8_t error = put(ATN_BYTE, talk_or_listen | c->unit);
  if (!error)
    error = put(ATN_BYTE, secondary | c->number);
  current = c;
  if (talk_or_listen == 0x40) {
    if (!error)
      error = run(TURN);
    phase = TALKS;
  } else if (!error) {
    // All drives answer under ATN. Only the one meant holds DATA after it; with JiffyDOS it releases DATA after 250 us,
    // but there it has shown itself under ATN.
    phase = LISTENS;
    COMMAND = RELEASE_ATN;
    lines(16);
    if (!(DEVICE & HAS_JIFFY) && (COMMAND & DATA_HIGH))
      error = NO_DEVICE;
  }
  if (error)
    release_bus();
  return error;
}

COLD static uint8_t send(uint8_t value) {
  uint8_t error = 0;
  if (has_byte)
    error = put(SEND, byte);
  has_byte = !error;
  byte = value;
  return error;
}

// 0, or the KERNAL's error: 1 too many files, 5 device not present
COLD static unsigned char iec_open(uint8_t lfn, uint8_t unit, const char __near *name, uint8_t number, uint8_t length) {
  struct channel *c = find(0);
  if (!c)
    return 1;
  c->unit = unit;
  c->number = number;
  // Without a name nothing is opened: only asks if the drive is there
  uint8_t error = begin(c, 0x20, length ? 0xf0 : 0x60);
  for (uint8_t i = 0; i < length && !error; i++)
    error = send(name[i]);
  finish();
  if (error)
    return 5;
  c->lfn = lfn;
  return 0;
}

COLD static void iec_close(struct channel *c) {
  begin(c, 0x20, 0xe0);
  finish();
  c->lfn = 0;
}

COLD static unsigned short iec_read(struct channel *c, uint8_t count, char __near *to) {
  if ((phase != TALKS || current != c) && begin(c, 0x40, 0x60))
    return 0x8000;
  uint8_t n = 0, status = 0;
  while (n < count && !status) {
    status = run(RECEIVE);
    if (status) { // no byte: nothing (more) to read, or broken off
      status = status & GAVE_UP ? NO_DEVICE : status;
      break;
    }
    to[n++] = DATA;
    status = COMMAND & END;
  }
  if (status)
    finish();
  return n | status << 8;
}

COLD static unsigned short iec_write(struct channel *c, uint8_t count, const char __near *from) {
  if ((phase != LISTENS || current != c) && begin(c, 0x20, 0x60))
    return 0x8000;
  for (uint8_t n = 0; n < count; n++)
    if (send(from[n])) {
      __iec_broken = true;
      has_byte = false;
      finish();
      return n | 0x8000;
    }
  return count;
}

#ifdef IEC_NO_ROM
// Removes a file without telling the drive
COLD void __iec_forget(uint8_t lfn) {
  struct channel *c = find(lfn);
  if (c) {
    finish();
    c->lfn = 0;
  }
}
#endif

// The end of all transfers: before the program ends, or before the ROM uses the bus
void __iec_end(void) { finish(); }

unsigned char __kernal_open(unsigned char lfn, unsigned char unit, const char __near *name, unsigned char number,
                            unsigned char length) {
  if (__iec_on_the_bus(unit))
    return iec_open(lfn, unit, name, number, length);
#ifdef IEC_NO_ROM
  return 5;
#else
  finish();
  return __rom_open(lfn, unit, name, number, length);
#endif
}

void __kernal_close(unsigned char lfn) {
  struct channel *c = find(lfn);
  if (c)
    iec_close(c);
#ifndef IEC_NO_ROM
  else
    __rom_close(lfn);
#endif
}

unsigned short __kernal_read(unsigned char lfn, unsigned char count, char __near *to) {
  struct channel *c = find(lfn);
#ifdef IEC_NO_ROM
  return c ? iec_read(c, count, to) : 0x8000;
#else
  return c ? iec_read(c, count, to) : __rom_read(lfn, count, to);
#endif
}

unsigned short __kernal_write(unsigned char lfn, unsigned char count, const char __near *from) {
  struct channel *c = find(lfn);
#ifdef IEC_NO_ROM
  return c ? iec_write(c, count, from) : 0x8000;
#else
  return c ? iec_write(c, count, from) : __rom_write(lfn, count, from);
#endif
}
