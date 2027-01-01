// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
// m65wedge's C part: OPEN, CLOSE, CLALL, LOAD, SAVE, empty and full buffers, commands and
// the directory listing. entry.S calls u13_c with the near part swapped in; BASIC's zero page is in u13_zp
// (written back afterwards), the KERNAL's part of it and its file tables are where they always are.
#include <mega65/fat32.h>
#include <stdint.h>
#include <string.h>

#include "u13.h"

// In the window page (entry.S): a .lbss section name makes the compiler use 32-bit addresses
#define FAR(name) __attribute__((section(".lbss." #name)))
__attribute__((section(".swap.state"), used)) uint8_t u13_s[ST_SIZE];
extern uint8_t u13_buffers[U13_BUFFERS * 256] FAR(u13_buffers);
extern uint8_t u13_zp[256] FAR(u13_zp);
extern uint8_t u13_save_s[U13_NEAR_SIZE] FAR(u13_save_s);

// Not where time counts (a key, a command): as small as possible, and not a part of its caller. Bank 5 is nearly full.
#define SMALL __attribute__((minsize, noinline))

#define S u13_s
#define KZ(x) (*(volatile uint8_t *)(x)) // the KERNAL's variable at x
#define LAT ((volatile uint8_t *)K_LAT)
#define FAT ((volatile uint8_t *)K_FAT)
#define SAT ((volatile uint8_t *)K_SAT)

static uint8_t *buffer(uint8_t i) { return u13_buffers + ((uint16_t)i << 8); }
static uint8_t window_page(uint8_t i) { return (uint8_t)(((uint32_t)u13_buffers - 0x4c000u) >> 8) + i; }

// ---------------------------------------------------------------- memory as the caller sees it
// BASIC's zero page and $1200-$1EA4 are elsewhere while C runs; the stub's bytes may not change.
// The KERNAL's 32-bit pointers (lda [fnadr],z, ROM 920422 and later): address, bank byte (bits 16-23), top byte
// (bits 24-27)
static uint32_t address(uint8_t lo, uint8_t hi, uint8_t bank, uint8_t top) {
  return ((uint32_t)(top & 15) << 24) | ((uint32_t)bank << 16) | ((uint16_t)hi << 8) | lo;
}
static uint8_t *place(uint32_t a) {
  if (a < U13_KERNAL_ZP)
    return u13_zp + a;
  if (a >= U13_NEAR && a < U13_STUB)
    return u13_save_s + (a - U13_NEAR);
  return (uint8_t *)a;
}
// How many bytes from a may be accessed at place(a) in one piece (at most n); 0: the stub's bytes
static uint32_t piece(uint32_t a, uint32_t n) {
  uint32_t end;
  if (a < U13_KERNAL_ZP)
    end = U13_KERNAL_ZP;
  else if (a < U13_NEAR)
    end = U13_NEAR;
  else if (a < U13_STUB)
    end = U13_STUB;
  else if (a < 0x1f00)
    return 0;
  else
    end = a + n;
  return end - a < n ? end - a : n;
}

// ---------------------------------------------------------------- status (channel 15)
static uint8_t status_code;
static const char *status_text = " OK"; // (before any command: 00, OK)
static uint8_t status_track;
static void status(uint8_t code, const char *text) {
  status_code = code;
  status_text = text;
  status_track = 0;
  S[ST_LEN + 15] = S[ST_POS + 15] = S[ST_EOF + 15] = 0; // the channel reads the new one from its start
}
static void status_error(int8_t r) {
  switch (r) {
  case FAT32_ENOENT:
    status(62, "FILE NOT FOUND");
    break;
  case FAT32_EEXIST:
    status(63, "FILE EXISTS");
    break;
  case FAT32_ENOTDIR:
  case FAT32_EISDIR:
    status(64, "FILE TYPE MISMATCH");
    break;
  case FAT32_ENAME:
  case FAT32_EINVAL:
    status(33, "SYNTAX ERROR");
    break;
  case FAT32_ENOSPC:
    status(72, "DISK FULL");
    break;
  case FAT32_ENOTEMPTY:
    status(63, "DIRECTORY NOT EMPTY");
    break;
  case FAT32_EBUSY:
    status(70, "NO CHANNEL");
    break;
  default:
    status(74, "DRIVE NOT READY");
  }
}
static char *put_number(char *to, uint16_t n) {
  char digits[5];
  uint8_t k = 0;
  do {
    digits[k++] = '0' + n % 10;
    n /= 10;
  } while (n);
  while (k)
    *to++ = digits[--k];
  return to;
}

// ---------------------------------------------------------------- the volume
static uint8_t mounted;
static uint32_t home; // where unit 13 started; with a path_list the root
static int8_t mount(void) {
  if (mounted) {
    fat32_forget(); // HYPPO, the ROM's unit 12 or the PC may have changed the card
    return FAT32_OK;
  }
  int8_t r = fat32_mount();
  if (r == FAT32_OK) {
    mounted = 1;
    // The first directory: HYPPO's when installing (the root if it's gone)
    uint32_t start = S[ST_START] | (uint32_t)S[ST_START + 1] << 8 | (uint32_t)S[ST_START + 2] << 16 |
                     (uint32_t)S[ST_START + 3] << 24;
    if (start)
      fat32_set_cwd(start);
    home = fat32_cwd();
  }
  else
    status(74, "DRIVE NOT READY");
  return r;
}

// ---------------------------------------------------------------- names
static char name[FAT32_NAME_MAX + 1 + 4];
static uint8_t name_length;

// At most n characters and a 0; how many. (Not strncpy: the C library's functions are near, where space is short.)
static uint8_t copy_text(char *to, const char *from, uint8_t n) {
  uint8_t k = 0;
  for (; k < n && from[k]; k++)
    to[k] = from[k];
  to[k] = 0;
  return k;
}

// PETSCII to ASCII as m65fs: $41-$5A capitals, $C1-$DA lower case
static char ascii(uint8_t c) {
  if (c >= 0xc1 && c <= 0xda)
    return c - 0x60;
  if (c >= 0x61 && c <= 0x7a)
    return c - 0x20;
  return c >= 0x20 && c < 0x7f ? c : '_';
}
// ASCII to PETSCII for the listing: both cases as $41-$5A
static uint8_t petscii(char c) { return c >= 'a' && c <= 'z' ? c - 0x20 : (uint8_t)c; }
// For the screen: BASIC's font has an arrow for '_', but a low line at $A4, which ascii() takes for '_', too
SMALL static uint8_t shown_as(char c) { return c == '_' ? 0xa4 : petscii(c); }

static uint8_t match(const char *pattern, const char *s) {
  for (;; pattern++, s++) {
    char p = *pattern, c = *s;
    if (p == '*')
      return 1;
    if (!p)
      return !c;
    if (!c)
      return 0;
    if (p >= 'a' && p <= 'z')
      p -= 0x20;
    if (c >= 'a' && c <= 'z')
      c -= 0x20;
    if (p != '?' && p != c)
      return 0;
  }
}
static uint8_t wild(const char *s) {
  for (; *s; s++)
    if (*s == '*' || *s == '?')
      return 1;
  return 0;
}

// The file types and their extensions on the card
static const char *const extensions[] = {".PRG", ".SEQ", ".USR"};
static const char type_letters[] = "PSU";
static const char *const type_names[] = {"PRG", "SEQ", "USR", "DIR"};
// The type of a card file by its extension (0 PRG for any other), and the length of its name without it
static uint8_t type_of(const char *s, uint8_t *shown) {
  uint8_t n = strlen(s);
  *shown = n;
  if (n > 4 && s[n - 4] == '.') {
    for (uint8_t t = 0; t < 3; t++) {
      const char *e = extensions[t];
      if (petscii(s[n - 3]) == e[1] && petscii(s[n - 2]) == e[2] && petscii(s[n - 1]) == e[3]) {
        *shown = n - 4;
        return t;
      }
    }
  }
  return 0;
}

static struct fat32_entry entry;

// find: the entry for name, a pattern, or name with the extension of type
enum { ANY_TYPE = 0xff }; // for find: the name as it is, then with each extension
enum { NAMED = 0x80, NOT_NAMED = 0xff };
// Is s name (NAMED), or name with the extension of a type (that type)?
static uint8_t named(const char *s) {
  const char *n = name;
  for (; *n; n++, s++) {
    char a = *n, b = *s;
    if (a >= 'a' && a <= 'z')
      a -= 0x20;
    if (b >= 'a' && b <= 'z')
      b -= 0x20;
    if (a != b)
      return NOT_NAMED;
  }
  if (!*s)
    return NAMED;
  for (uint8_t t = 0; t < 3; t++)
    if (match(extensions[t], s))
      return t;
  return NOT_NAMED;
}
static struct fat32_dir dir __attribute__((section(".lbss.dir"))); // (locals are near, where space is short)
static int8_t find(uint8_t type) {
  int8_t r;
  if (wild(name)) {
    if ((r = fat32_dir_open(&dir, fat32_cwd())) != FAT32_OK)
      return r;
    while ((r = fat32_dir_next(&dir, &entry)) == 1) {
      uint8_t shown;
      type_of(entry.name, &shown);
      char c = entry.name[shown];
      entry.name[shown] = 0;
      uint8_t m = !(entry.attributes & FAT32_DIRECTORY) && match(name, entry.name);
      entry.name[shown] = c;
      if (m)
        return FAT32_OK;
    }
    return r ? r : FAT32_ENOENT;
  }
  // A name without an extension: the file of that name, else one with an extension, else a folder, found in one pass over the
  // directory (RUN "BAT" with BAT.PRG and a folder BAT is the program)
  enum { FOLDER = 3, NOTHING = 4 };
  if (name_length && !strchr(name, '.') && !strchr(name, '/')) {
    static struct fat32_entry other __attribute__((section(".lbss.other")));
    uint8_t best = NOTHING;
    if ((r = fat32_dir_open(&dir, fat32_cwd())) != FAT32_OK)
      return r;
    while ((r = fat32_dir_next(&dir, &entry)) == 1) {
      uint8_t t = named(entry.name);
      if (t == NOT_NAMED)
        t = named(entry.short_name);
      if (entry.attributes & FAT32_DIRECTORY)
        t = t == NAMED ? FOLDER : NOT_NAMED;
      if (t == NAMED)
        return FAT32_OK;
      if (t < best && (type == ANY_TYPE || t == type || t == FOLDER)) {
        best = t;
        other = entry;
      }
    }
    if (r)
      return r;
    if (best == NOTHING)
      return FAT32_ENOENT;
    entry = other;
    return FAT32_OK;
  }
  return fat32_find(name, &entry);
}

// ---------------------------------------------------------------- the listing ("$")
static struct listing {
  uint8_t state; // 0 header, 1 entries, 2 blocks free, 3 end, 4 done
  uint8_t up;    // the line ".." at the end
  struct fat32_dir dir;
  char pattern[17];
  uint8_t line[FAT32_NAME_MAX + 40];
  uint16_t length, at;
} listings[4]; // one per file buffer

// The current directory's path for the listing's header, up to size (76) characters. If it is longer: "../" and its
// last parts.
static const char *title(uint8_t size) {
  static char path[80] __attribute__((section(".lbss.title")));
  char *start = fat32_path(fat32_cwd(), path + 2, size + 1, &entry); // (2: room for the "..")
  if (*start == '/')
    return start;
  if (!*start) // not even the last name fits
    return "..";
  if (strlen(start) + 3 > size)
    return start;
  start[-1] = '/';
  start[-2] = start[-3] = '.';
  return start - 3;
}

static uint8_t *line_start(struct listing *l, uint16_t number) {
  uint8_t *p = l->line;
  *p++ = 1; // the link: anything but 0
  *p++ = 1;
  *p++ = number;
  *p++ = number >> 8;
  return p;
}

// The listing's next line into l->line; 0 at its end
static uint8_t listing_line(struct listing *l) {
  uint8_t *p;
  for (;;) {
    switch (l->state) {
    case 0: {
      p = l->line;
      *p++ = 0x01; // the load address $0801
      *p++ = 0x08;
      *p++ = 1;    // the link
      *p++ = 1;
      *p++ = 0;    // line 0
      *p++ = 0;
      *p++ = 0x12; // reverse on
      *p++ = '"';
      // With a pattern the header has a drive's length, as BASIC's COPY counts on that. The way up comes only without
      // one (COPY looks for a type behind each name), and not in the root.
      const char *path = title(l->pattern[0] ? 16 : 76);
      l->up = !l->pattern[0] && path[1];
      uint8_t k = 0;
      for (; path[k]; k++)
        *p++ = shown_as(path[k]);
      for (; k < 16; k++)
        *p++ = ' ';
      memcpy(p, "\" FAT32", 7);
      p += 7;
      *p++ = 0;
      l->state = 1;
      l->length = p - l->line;
      return 1;
    }
    case 1: {
      int8_t r = fat32_dir_next(&l->dir, &entry);
      if (r != 1) {
        l->state = 2;
        if (!l->up)
          continue;
        p = line_start(l, 0); // CHDIR typed over the number: so nothing may come behind the name
        memcpy(p, "   \"..\"", 7);
        p += 7;
        *p++ = 0;
        l->length = p - l->line;
        return 1;
      }
      if (entry.name[0] == '.' && (!entry.name[1] || (entry.name[1] == '.' && !entry.name[2])))
        continue;
      if (entry.attributes & (FAT32_HIDDEN | FAT32_SYSTEM | FAT32_VOLUME))
        continue;
      uint8_t shown, type = 3;
      if (entry.attributes & FAT32_DIRECTORY)
        shown = strlen(entry.name);
      else
        type = type_of(entry.name, &shown);
      entry.name[shown] = 0;
      if (l->pattern[0] && !match(l->pattern, entry.name))
        continue;
      uint32_t blocks = type == 3 ? 0 : (entry.size + 253) / 254;
      if (blocks > 65535)
        blocks = 65535;
      p = line_start(l, blocks);
      uint8_t pad = blocks < 10 ? 3 : blocks < 100 ? 2 : blocks < 1000 ? 1 : 0;
      while (pad--)
        *p++ = ' ';
      *p++ = '"';
      for (uint8_t k = 0; k < shown; k++)
        *p++ = l->pattern[0] ? petscii(entry.name[k]) : shown_as(entry.name[k]); // COPY takes the names from here
      *p++ = '"';
      for (uint8_t k = shown; k < 17; k++)
        *p++ = ' ';
      memcpy(p, type_names[type], 3);
      p += 3;
      while (p < l->line + 31) // 32 bytes, as from a drive: BASIC's COPY counts on that
        *p++ = ' ';
      *p++ = 0;
      l->length = p - l->line;
      return 1;
    }
    case 2: {
      uint32_t kb, blocks = 0;
      if (fat32_free(&kb) == FAT32_OK)
        blocks = kb > 16000 ? 65535 : kb * 1024 / 254;
      if (blocks > 65535)
        blocks = 65535;
      p = line_start(l, blocks);
      memcpy(p, "BLOCKS FREE.", 12);
      p += 12;
      *p++ = 0;
      l->state = 3;
      l->length = p - l->line;
      return 1;
    }
    case 3:
      l->line[0] = l->line[1] = 0;
      l->length = 2;
      l->state = 4;
      return 1;
    default:
      return 0;
    }
  }
}

// Up to max bytes of the listing to to; how many
static uint16_t listing_read(struct listing *l, uint8_t *to, uint16_t max) {
  uint16_t n = 0;
  while (n < max) {
    if (l->at == l->length) {
      if (!listing_line(l))
        break;
      l->at = 0;
    }
    uint16_t k = l->length - l->at;
    if (k > max - n)
      k = max - n;
    memcpy(to + n, l->line + l->at, k);
    l->at += k;
    n += k;
  }
  return n;
}

static int8_t listing_open(struct listing *l, const char *pattern) {
  memset(l, 0, sizeof *l);
  copy_text(l->pattern, pattern, 16);
  return fat32_dir_open(&l->dir, fat32_cwd());
}

// ---------------------------------------------------------------- channels
enum { MODE_NONE, MODE_READ, MODE_WRITE, MODE_LISTING, MODE_ERROR };
static struct channel {
  uint8_t mode, buffer; // buffer 2-5 for files and listings
  struct fat32_file file;
} channels[16];
static uint8_t writing = 0xff; // the channel that has fat32's file being written

static uint8_t buffer_free(void) {
  for (uint8_t b = 2; b < U13_BUFFERS; b++) {
    uint8_t used = 0;
    for (uint8_t c = 0; c < 15; c++)
      if (channels[c].mode != MODE_NONE && channels[c].buffer == b)
        used = 1;
    if (!used)
      return b;
  }
  return 0;
}

enum { NO_BUFFER = 0xff }; // for slot_set (0 is the status buffer)
static void slot_set(uint8_t slot, uint8_t kind, uint8_t buf) {
  S[ST_KIND + slot] = kind;
  S[ST_POS + slot] = 0;
  S[ST_LEN + slot] = 0;
  S[ST_EOF + slot] = 0;
  S[ST_PAGE + slot] = buf != NO_BUFFER ? window_page(buf) : 0;
}

// Writes what the channel's buffer has
static int8_t flush(uint8_t c) {
  uint8_t n = S[ST_POS + c];
  S[ST_POS + c] = 0;
  if (!n || writing != c)
    return FAT32_OK;
  int32_t r = fat32_write(buffer(channels[c].buffer), n);
  return r < 0 ? (int8_t)r : r == n ? FAT32_OK : FAT32_ENOSPC;
}

static void fill(uint8_t c) {
  struct channel *ch = &channels[c];
  uint8_t *b = buffer(ch->buffer);
  int32_t n = 0;
  if (ch->mode == MODE_READ) {
    n = fat32_read(&ch->file, b, U13_FILL);
    if (n < 0) {
      status_error((int8_t)n);
      n = 0;
    }
    if (n < U13_FILL || ch->file.position >= ch->file.size)
      S[ST_EOF + c] = 1;
  } else if (ch->mode == MODE_LISTING) {
    n = listing_read(&listings[ch->buffer - 2], b, U13_FILL);
    if (n < U13_FILL || listings[ch->buffer - 2].state == 4 &&
                            listings[ch->buffer - 2].at == listings[ch->buffer - 2].length)
      S[ST_EOF + c] = 1;
  } else {
    S[ST_EOF + c] = 1;
  }
  S[ST_LEN + c] = n;
  S[ST_POS + c] = 0;
}

// The status line into channel 15's buffer
static void fill_status(void) {
  char *p = (char *)buffer(0);
  *p++ = '0' + status_code / 10;
  *p++ = '0' + status_code % 10;
  *p++ = ',';
  for (const char *t = status_text; *t; t++)
    *p++ = *t;
  *p++ = ',';
  *p++ = '0' + status_track / 10;
  *p++ = '0' + status_track % 10;
  memcpy(p, ",00\r", 4);
  p += 4;
  // Read once, the status is 00, OK (as a drive's)
  status_code = status_track = 0;
  status_text = " OK";
  S[ST_LEN + 15] = p - (char *)buffer(0);
  S[ST_POS + 15] = 0;
  S[ST_EOF + 15] = 1;
}

static void close_channel(uint8_t c) {
  struct channel *ch = &channels[c];
  if (c == 15) {
    slot_set(15, KIND_CLOSED, NO_BUFFER);
    slot_set(U13_COMMAND, KIND_CLOSED, NO_BUFFER);
    return;
  }
  if (ch->mode == MODE_WRITE && writing == c) {
    int8_t r = flush(c);
    if (r == FAT32_OK)
      r = fat32_commit();
    else
      fat32_abandon();
    if (r != FAT32_OK)
      status_error(r);
    writing = 0xff;
  }
  ch->mode = MODE_NONE;
  slot_set(c, KIND_CLOSED, NO_BUFFER);
}

// ---------------------------------------------------------------- commands
static void note_folder(void) { // for programs (u13.h), and for the next mount
  const uint32_t cluster = fat32_cwd();
  for (uint8_t k = 0; k < 4; k++)
    S[ST_START + k] = cluster >> 8 * k;
}

static int8_t chdir_to(const char *path) {
  int8_t r = fat32_chdir(path);
  if (r != FAT32_OK)
    return r;
  note_folder();
  return FAT32_OK;
}

static uint8_t chunk[512] __attribute__((section(".lbss.chunk"))); // for LOAD and COPY (the channels' buffers belong to open files)
static struct fat32_file file __attribute__((section(".lbss.file")));
static char shared_name[FAT32_NAME_MAX + 1] __attribute__((section(".lbss.shared_name"))); // RENAME's and TAB's
static uint8_t replace;
static int8_t create(uint8_t type);

// A name in a command, perhaps with a drive number: BASIC's RENAME sends "R0:NEW=0:OLD"
static void set_name(const char *s) {
  if (*s >= '0' && *s <= '9' && s[1] == ':')
    s += 2;
  name_length = copy_text(name, s, FAT32_NAME_MAX);
}

// The files from (separated by commas) one after the other into the new file to; it may be the first of them (CONCAT)
SMALL static int8_t copy(const char *to, char *from) {
  if (writing != 0xff)
    return FAT32_EBUSY;
  int8_t r = FAT32_OK;
  for (uint8_t first = 1; r == FAT32_OK && from; first = 0) {
    char *next = strchr(from, ',');
    if (next)
      *next++ = 0;
    set_name(from);
    from = next;
    r = find(ANY_TYPE);
    if (r == FAT32_OK && (entry.attributes & FAT32_DIRECTORY))
      r = FAT32_EISDIR;
    if (r == FAT32_OK)
      r = fat32_open(&file, &entry);
    if (r == FAT32_OK && first) {
      uint8_t shown, type = type_of(entry.name, &shown);
      uint16_t slot = entry.slot;
      set_name(to);
      replace = next && find(type) == FAT32_OK && entry.slot == slot;
      if ((r = create(type)) != FAT32_OK)
        return r;
    }
    while (r == FAT32_OK) {
      int32_t n = fat32_read(&file, chunk, sizeof chunk);
      if (n <= 0) {
        r = (int8_t)n;
        break;
      }
      int32_t w = fat32_write(chunk, n);
      if (w != n)
        r = w < 0 ? (int8_t)w : FAT32_ENOSPC;
    }
  }
  if (r == FAT32_OK)
    return fat32_commit();
  fat32_abandon();
  return r;
}

SMALL static void command(const uint8_t *text, uint8_t n) {
  while (n && (text[n - 1] == 13 || text[n - 1] == ' '))
    n--;
  if (!n)
    return;
  static char cmd[256] __attribute__((section(".lbss.cmd")));
  uint8_t k = 0;
  for (; k < n && k < 255; k++)
    cmd[k] = ascii(text[k]);
  cmd[k] = 0;
  // The command's letters in upper case (ascii() gives lower case, as for names); the names behind ':' stay
  for (char *p = cmd; *p && *p != ':'; p++)
    if (*p >= 'a' && *p <= 'z')
      *p -= 32;
  status(0, " OK");
  if (mount() != FAT32_OK)
    return;
  // The argument: behind the ':', else behind the command's letters (and a drive number)
  char *colon = strchr(cmd, ':');
  char *arg = colon ? colon + 1 : 0;
  int8_t r = FAT32_OK;
  if (cmd[0] == '/' || (cmd[0] == 'C' && cmd[1] == 'D')) {
    if (!arg) {
      arg = cmd + (cmd[0] == '/' ? 1 : 2);
      if (*arg == '0')
        arg++;
      if (!*arg || *arg == '/')
        arg = "/";
    }
    if (!strcmp(arg, "_") || !strcmp(arg, "\x5f"))
      arg = "..";
    r = chdir_to(*arg ? arg : "/");
    if (r == FAT32_ENOENT || r == FAT32_ENOTDIR)
      status(39, "DIRECTORY NOT FOUND");
    else if (r)
      status_error(r);
    return;
  }
  if (cmd[0] == 'M' && cmd[1] == 'D' && arg) {
    r = fat32_mkdir(arg);
  } else if (cmd[0] == 'R' && cmd[1] == 'D' && arg) {
    r = fat32_delete(arg);
    note_folder(); // (the current one may be gone)
  } else if (cmd[0] == 'S' && arg) {
    set_name(arg);
    uint8_t count = 0;
    while (count < 99 && find(ANY_TYPE) == FAT32_OK && !(entry.attributes & FAT32_DIRECTORY)) {
      if ((r = fat32_delete(entry.name)) != FAT32_OK)
        break;
      count++;
      if (!wild(name))
        break;
    }
    if (r == FAT32_OK) {
      status(1, " FILES SCRATCHED");
      status_track = count;
      return;
    }
  } else if (cmd[0] == 'R' && arg) {
    char *eq = strchr(arg, '=');
    if (!eq) {
      status(30, "SYNTAX ERROR");
      return;
    }
    *eq = 0;
    set_name(eq + 1);
    r = find(ANY_TYPE);
    if (r == FAT32_OK) {
      // The new name keeps the old one's extension if it has none of its own
      char *const to = shared_name;
      copy_text(to, arg, FAT32_NAME_MAX - 4);
      uint8_t shown;
      type_of(entry.name, &shown);
      if (!strchr(to, '.') && entry.name[shown])
        strcat(to, entry.name + shown);
      r = fat32_rename(entry.name, to);
    }
  } else if (cmd[0] == 'C' && arg) { // COPY: "C0:NEW=0:OLD"; CONCAT: "C0:B=0:B,0:A"
    char *eq = strchr(arg, '=');
    if (!eq) {
      status(30, "SYNTAX ERROR");
      return;
    }
    *eq = 0;
    r = copy(arg, eq + 1);
  } else if (cmd[0] == 'I') {
    fat32_forget();
  } else if (cmd[0] == 'U' && (cmd[1] == 'J' || cmd[1] == 'I' || cmd[1] == ':' || cmd[1] == ';')) {
    status(73, "M65WEDGE 0.2");
    return;
  } else {
    status(31, "SYNTAX ERROR");
    return;
  }
  if (r != FAT32_OK)
    status_error(r);
}

// ---------------------------------------------------------------- OPEN, LOAD, SAVE
// The file name: name (ASCII, without '@', drive and ",type,mode"), its type (0-2) and mode letter
static uint8_t name_type;
static char name_mode;
// Scratch space far (the compiler would put locals this large on its static stack, near)
static char raw[FAT32_NAME_MAX + 1] __attribute__((section(".lbss.raw")));
SMALL static void parse_name(void) {
  uint8_t n = KZ(K_FNLEN);
  uint32_t at = address(KZ(K_FNADR), KZ(K_FNADR + 1), KZ(K_FNBANK), KZ(K_FNBANKHI));
  uint8_t k = 0;
  for (; k < n; k++)
    raw[k] = ascii(*place(at + k));
  raw[k] = 0;
  char *p = raw;
  replace = 0;
  if (*p == '@') {
    replace = 1;
    p++;
  }
  char *colon = strchr(p, ':');
  if (colon && colon - p <= 1)
    p = colon + 1;
  name_type = 0xff;
  name_mode = 0;
  char *comma = strchr(p, ',');
  if (comma) {
    *comma = 0;
    for (char *q = comma + 1; *q; q++) {
      if (*q == ',')
        continue;
      const char *t = strchr(type_letters, *q);
      if (t && *t && name_type == 0xff && (q[1] == ',' || !q[1]))
        name_type = t - type_letters;
      else if (*q == 'R' || *q == 'W' || *q == 'A' || *q == 'M')
        name_mode = *q;
      while (q[1] && q[1] != ',')
        q++;
    }
  }
  strcpy(name, p);
  name_length = strlen(name);
}

// A new file for writing (the name as given, with the type's extension if it has no dot)
static int8_t create(uint8_t type) {
  int8_t r = find(type);
  if (r == FAT32_OK && !replace)
    return FAT32_EEXIST;
  if (r == FAT32_OK) {
    if (entry.attributes & FAT32_DIRECTORY)
      return FAT32_EISDIR;
    return fat32_create(entry.name);
  }
  if (r != FAT32_ENOENT)
    return r;
  if (wild(name))
    return FAT32_ENAME;
  if (!strchr(name, '.'))
    strcpy(name + name_length, extensions[type]);
  return fat32_create(name);
}

static void open_channel(uint8_t sa);
SMALL static void op_open(void) {
  uint8_t la = KZ(K_LA), sa = KZ(K_SA) & 15;
  if (KZ(K_FA) == 1)
    KZ(K_FA) = U13_UNIT;
  for (uint8_t i = 0; i < KZ(K_LDTND); i++)
    if (LAT[i] == la) {
      S[ST_A] = 2; // file open
      S[ST_CARRY] = 1;
      return;
    }
  if (KZ(K_LDTND) >= K_FILES) {
    S[ST_A] = 1; // too many files
    S[ST_CARRY] = 1;
    return;
  }
  uint8_t i = KZ(K_LDTND)++;
  LAT[i] = la;
  FAT[i] = U13_UNIT;
  SAT[i] = sa | 0x60;
  KZ(K_STATUS) = 0;
  open_channel(sa);
}

// The channel sa with the KERNAL's file name (FNADR, FNLEN)
static void open_channel(uint8_t sa) {
  if (channels[sa].mode != MODE_NONE || (sa == 15 && S[ST_KIND + 15]))
    close_channel(sa);
  if (sa == 15) {
    slot_set(15, KIND_READ, 0);
    slot_set(U13_COMMAND, KIND_WRITE, 1);
    if (KZ(K_FNLEN)) {
      uint8_t n = KZ(K_FNLEN);
      uint32_t at = address(KZ(K_FNADR), KZ(K_FNADR + 1), KZ(K_FNBANK), KZ(K_FNBANKHI));
      static uint8_t text[64] __attribute__((section(".lbss.text")));
      if (n > sizeof text)
        n = sizeof text;
      for (uint8_t k = 0; k < n; k++)
        text[k] = *place(at + k);
      command(text, n);
    }
    return;
  }
  struct channel *ch = &channels[sa];
  uint8_t b = buffer_free();
  if (!b) {
    status(70, "NO CHANNEL");
    ch->mode = MODE_ERROR;
    slot_set(sa, KIND_READ | KIND_WRITE, NO_BUFFER);
    S[ST_EOF + sa] = 1;
    return;
  }
  ch->buffer = b;
  int8_t r = mount();
  parse_name();
  if (r == FAT32_OK && name[0] == '$') {
    const char *pattern = name + 1;
    const char *colon = strchr(pattern, ':');
    pattern = colon ? colon + 1 : (*pattern >= '0' && *pattern <= '9' ? pattern + 1 : pattern);
    r = listing_open(&listings[b - 2], pattern);
    if (r == FAT32_OK) {
      ch->mode = MODE_LISTING;
      slot_set(sa, KIND_READ, b);
      status(0, " OK");
      return;
    }
  }
  uint8_t write = sa == 1 || name_mode == 'W' || name_mode == 'A';
  uint8_t type = name_type != 0xff ? name_type : sa < 2 ? 0 : 1;
  if (r == FAT32_OK && !write) {
    r = find(type);
    if (r == FAT32_OK && (entry.attributes & FAT32_DIRECTORY))
      r = FAT32_EISDIR;
    if (r == FAT32_OK)
      r = fat32_open(&ch->file, &entry);
    if (r == FAT32_OK) {
      ch->mode = MODE_READ;
      slot_set(sa, KIND_READ, b);
      status(0, " OK");
      return;
    }
  } else if (r == FAT32_OK) {
    if (writing != 0xff)
      r = FAT32_EBUSY;
    else {
      struct fat32_file old;
      uint8_t append = name_mode == 'A' && find(type) == FAT32_OK && !(entry.attributes & FAT32_DIRECTORY);
      if (append) {
        r = fat32_open(&old, &entry);
        replace = 1;
      }
      if (r == FAT32_OK)
        r = create(type);
      // Append: the new file starts with the old one's content
      while (r == FAT32_OK && append) {
        int32_t n = fat32_read(&old, buffer(b), 256);
        if (n <= 0) {
          r = (int8_t)n;
          break;
        }
        int32_t w = fat32_write(buffer(b), n);
        if (w != n)
          r = w < 0 ? (int8_t)w : FAT32_ENOSPC;
      }
      if (r == FAT32_OK) {
        writing = sa;
        ch->mode = MODE_WRITE;
        slot_set(sa, KIND_WRITE, b);
        status(0, " OK");
        return;
      }
      if (append)
        fat32_abandon();
    }
  }
  status_error(r);
  ch->mode = MODE_ERROR;
  slot_set(sa, KIND_READ | KIND_WRITE, NO_BUFFER);
  S[ST_EOF + sa] = 1;
}

// Removes the logical file from the KERNAL's tables
static void forget(uint8_t i) {
  uint8_t last = --KZ(K_LDTND);
  LAT[i] = LAT[last];
  FAT[i] = FAT[last];
  SAT[i] = SAT[last];
}

// As the KERNAL's CLOSE: LA, SA and FA from the tables (BASIC asks the unit in FA for DS$ next)
static void take_file(uint8_t i) {
  KZ(K_LA) = LAT[i];
  KZ(K_SA) = SAT[i];
  KZ(K_FA) = FAT[i];
}

SMALL static void op_close(void) {
  uint8_t la = S[ST_A];
  for (uint8_t i = 0; i < KZ(K_LDTND); i++)
    if (LAT[i] == la && FAT[i] == U13_UNIT) {
      // As the KERNAL: carry set closes the command channel only in the table (BASIC reads DS so, while the
      // program may have channel 15 open too)
      if (!((S[ST_P] & 1) && (SAT[i] & 15) == 15))
        close_channel(SAT[i] & 15);
      take_file(i);
      forget(i);
      break;
    }
  if (KZ(K_DFLTN) == U13_UNIT && S[ST_CUR_IN] == (S[ST_SLOT] & 15))
    KZ(K_DFLTN) = 0;
  if (KZ(K_DFLTO) == U13_UNIT)
    KZ(K_DFLTO) = 3;
}

static void op_clall(void) {
  for (uint8_t i = KZ(K_LDTND); i--;)
    if (FAT[i] == U13_UNIT) {
      close_channel(SAT[i] & 15);
      forget(i);
    }
  if (KZ(K_DFLTN) == U13_UNIT)
    KZ(K_DFLTN) = 0;
  if (KZ(K_DFLTO) == U13_UNIT)
    KZ(K_DFLTO) = 3;
}

static void kernal_error(uint8_t e) {
  S[ST_A] = e;
  S[ST_CARRY] = 1;
}

// ---------------------------------------------------------------- external drives (the SDK's posix/iec.c)
#define NEAR __attribute__((address_space(2)))
_Bool __iec_on_the_bus(uint8_t unit);
extern _Bool __iec_broken;
unsigned char __kernal_open(unsigned char lfn, unsigned char unit, const char NEAR *name, unsigned char number,
                            unsigned char length);
void __kernal_close(unsigned char lfn);
unsigned short __kernal_read(unsigned char lfn, unsigned char count, char NEAR *to);
unsigned short __kernal_write(unsigned char lfn, unsigned char count, const char NEAR *from);
enum { IEC_LFN = 1, IEC_PIECE = 128, IEC_END = 0x40, IEC_FAILED = 0x80 };

static uint8_t iec_buffer[IEC_PIECE]; // near: also the name
static uint8_t iec_status;            // the last piece's

static uint8_t iec_unit(void) {
  uint8_t unit = KZ(K_FA);
  return unit == 1 ? *(volatile uint8_t *)K_DEFAULT_DRIVE : unit;
}

// The file with the KERNAL's name; channel 0 to read, 1 to write. 0 or the KERNAL's error
static uint8_t iec_open(uint8_t lfn, uint8_t channel) {
  uint8_t n = KZ(K_FNLEN);
  if (!n)
    return 8; // missing file name
  if (n > IEC_PIECE)
    n = IEC_PIECE;
  uint32_t from = address(KZ(K_FNADR), KZ(K_FNADR + 1), KZ(K_FNBANK), KZ(K_FNBANKHI));
  for (uint8_t i = 0; i < n; i++)
    iec_buffer[i] = *place(from + i);
  __iec_broken = 0;
  iec_status = 0;
  return __kernal_open(lfn, iec_unit(), (const char NEAR *)iec_buffer, channel, n);
}

// As fat32_read: bytes, 0 at the end, less than 0 after an error
static int32_t iec_read(uint8_t *to, uint16_t max) {
  uint16_t n = 0;
  while (n < max && !iec_status) {
    uint16_t left = max - n;
    uint16_t r = __kernal_read(IEC_LFN, left < IEC_PIECE ? left : IEC_PIECE, (char NEAR *)iec_buffer);
    iec_status = r >> 8;
    memcpy(to + n, iec_buffer, r & 0xff);
    n += r & 0xff;
  }
  return n ? n : iec_status & (IEC_FAILED | 0x02) ? -1 : 0;
}

extern uint8_t u13_iec_buffers[] FAR(u13_iec_buffers);
void __iec_forget(uint8_t lfn);
void __iec_end(void);

// An open file on an external drive, by its slot less U13_IEC. The slot's number is also its number in the library.
static struct {
  uint8_t unit, channel;
  uint8_t is_buffer; // "#": a buffer of the drive
} iec_files[U13_ALL_SLOTS - U13_IEC];

static uint8_t *iec_page(uint8_t slot) { return u13_iec_buffers + ((uint16_t)(slot - U13_IEC_OUT) << 8); }

static void iec_slot(uint8_t slot, uint8_t kind) {
  slot_set(slot, kind, NO_BUFFER);
  S[ST_PAGE + slot] = (uint8_t)(((uint32_t)u13_iec_buffers - 0x4c000u) >> 8) + (slot - U13_IEC_OUT);
}

// What was read ahead isn't what the drive sends next
static void iec_drop(uint8_t slot) { S[ST_POS + slot] = S[ST_LEN + slot] = S[ST_EOF + slot] = 0; }

// A command for a drive: does it move a position in one of its files? P: a relative file; U1, B-P, M-W and so on: a buffer
static void iec_command(uint8_t unit, uint8_t first, uint8_t second) {
  first &= 0x7f;
  for (uint8_t i = 0; i < U13_ALL_SLOTS - U13_IEC; i++)
    if (S[ST_KIND + U13_IEC + i] && iec_files[i].unit == unit &&
        (first == 'P' ? iec_files[i].channel == (second & 15)
                      : iec_files[i].is_buffer && (first == 'U' || first == 'B' || first == 'M')))
      iec_drop(U13_IEC + i);
}

SMALL static void op_iec_open(void) {
  uint8_t la = KZ(K_LA), unit = iec_unit(), n = KZ(K_LDTND), slot = 0;
  // CLALL empties the KERNAL's tables, and nothing else
  for (uint8_t s = U13_IEC; s < U13_ALL_SLOTS; s++) {
    uint8_t i = 0;
    while (i < n && (LAT[i] != S[ST_LA + s] || FAT[i] != iec_files[s - U13_IEC].unit))
      i++;
    if (S[ST_KIND + s] && i == n) {
      __iec_forget(s);
      S[ST_KIND + s] = KIND_CLOSED;
    }
    if (!S[ST_KIND + s])
      slot = s;
  }
  uint8_t open = 0;
  for (uint8_t i = 0; i < n; i++)
    open |= LAT[i] == la;
  if (!slot || open || n >= K_FILES || (KZ(K_SA) & 0x80)) { // the KERNAL knows the right error
    S[ST_OP] = OP_PASS;
    return;
  }
  uint8_t sa = KZ(K_SA) | 0x60, length = KZ(K_FNLEN), e;
  LAT[n] = la;
  FAT[n] = unit;
  SAT[n] = sa;
  KZ(K_LDTND) = n + 1;
  KZ(K_FA) = unit;
  KZ(K_SA) = sa;
  KZ(K_STATUS) = 0;
  iec_buffer[0] = 0;
  if (length) {
    e = iec_open(slot, sa & 15);
    if ((sa & 15) == 15)
      iec_command(unit, iec_buffer[0], iec_buffer[1]);
  } else {
    e = __kernal_open(slot, unit, (const char NEAR *)iec_buffer, sa & 15, 0);
  }
  iec_files[slot - U13_IEC].unit = unit;
  iec_files[slot - U13_IEC].channel = sa & 15;
  iec_files[slot - U13_IEC].is_buffer = iec_buffer[0] == '#';
  S[ST_LA + slot] = la;
  iec_slot(slot, e ? KIND_ABSENT : KIND_READ | KIND_WRITE);
  iec_slot(U13_IEC_OUT, KIND_WRITE);
  // Without a name the KERNAL doesn't ask the drive here, but in CHKIN and CKOUT
  if (e && length) {
    KZ(K_STATUS) = 0x80;
    kernal_error(e);
  }
}

SMALL static void op_iec_close(void) {
  uint8_t la = S[ST_A], slot = S[ST_SLOT];
  for (uint8_t i = 0; i < KZ(K_LDTND); i++)
    if (LAT[i] == la) {
      take_file(i);
      forget(i);
      break;
    }
  if (S[ST_KIND + slot] != KIND_ABSENT) {
    if ((S[ST_P] & 1) && iec_files[slot - U13_IEC].channel == 15) // see op_close
      __iec_forget(slot);
    else
      __kernal_close(slot);
  }
  S[ST_KIND + slot] = KIND_CLOSED;
  if (S[ST_IEC_IN] && S[ST_CUR_IN] == slot) {
    S[ST_IEC_IN] = 0;
    KZ(K_DFLTN) = 0;
  }
}

static void iec_fill(uint8_t slot) {
  uint8_t *to = iec_page(slot);
  uint16_t r = __kernal_read(slot, IEC_PIECE, (char NEAR *)iec_buffer);
  uint8_t n = r, end = r >> 8;
  memcpy(to, iec_buffer, n);
  if (!n) { // nothing (more) to read: the KERNAL gives a zero byte, and the status says it (then RETURNs, see entry.S)
    KZ(K_STATUS) |= end & IEC_FAILED ? 0x80 : 0x42;
    to[n++] = 0;
    end = 0;
  }
  S[ST_LEN + slot] = n;
  S[ST_POS + slot] = 0;
  S[ST_EOF + slot] = end != 0;
}

static void iec_flush(void) {
  uint8_t slot = S[ST_IEC_OUT], n = S[ST_POS + U13_IEC_OUT];
  uint8_t *from = iec_page(U13_IEC_OUT);
  S[ST_POS + U13_IEC_OUT] = 0;
  __iec_broken = 0;
  uint8_t failed = 0;
  for (uint8_t at = 0; at < n && !failed;) {
    uint8_t k = n - at < IEC_PIECE ? n - at : IEC_PIECE;
    memcpy(iec_buffer, from + at, k);
    failed = __kernal_write(slot, k, (const char NEAR *)iec_buffer) != k;
    at += k;
  }
  __iec_end();
  if (failed || __iec_broken)
    KZ(K_STATUS) |= 0x83;
  iec_drop(slot);
  if (iec_files[slot - U13_IEC].channel == 15)
    iec_command(iec_files[slot - U13_IEC].unit, from[0], from[1]);
}

SMALL static void op_iec_save(void) {
  uint32_t from = address(KZ(K_STAL), KZ(K_STAL + 1), KZ(K_SAL + 2), KZ(K_SAL + 3));
  uint32_t end = address(KZ(K_EAL), KZ(K_EAL + 1), KZ(K_SAL + 2), KZ(K_SAL + 3));
  uint8_t failed = 0;
  KZ(K_STATUS) = 0;
  uint8_t e = iec_open(IEC_LFN, 1);
  if (e) {
    if (e == 5)
      KZ(K_STATUS) = 0x80;
    return kernal_error(e);
  }
  if (!(KZ(K_VERIFY) & 0x40)) { // not raw
    iec_buffer[0] = KZ(K_STAL);
    iec_buffer[1] = KZ(K_STAL + 1);
    failed = __kernal_write(IEC_LFN, 2, (const char NEAR *)iec_buffer) != 2;
  }
  while (!failed && from < end) {
    uint32_t left = end - from;
    uint8_t n = left < IEC_PIECE ? left : IEC_PIECE;
    for (uint8_t i = 0; i < n; i++)
      iec_buffer[i] = *place(from + i);
    failed = __kernal_write(IEC_LFN, n, (const char NEAR *)iec_buffer) != n;
    from += n;
  }
  __kernal_close(IEC_LFN);
  if (failed || __iec_broken)
    KZ(K_STATUS) |= 0x03; // the drive took no more (it tells why on its channel 15)
}

// What a LOAD reads from
enum { FROM_CARD, FROM_LISTING, FROM_DRIVE };
static void load(uint8_t source);

static void op_load(void) {
  load(FROM_CARD);
}
static void op_iec_load(void) { load(FROM_DRIVE); }

// The directories for programs that aren't in the current one, from the installer (U13PATH.TXT): strings behind each other, an
// empty one is the end. From the root, with or without a / at the start. Only for LOAD: files for reading
// and writing are always where one is.
char path_list[U13_PATH_SIZE] __attribute__((section(".lbss.path_list"), used));
static uint32_t path_found;  // the directory of the last program found so, or 0
static char path_program[32] __attribute__((section(".lbss.path_program"))); // and its name

static uint32_t found_in; // the directory of what a LOAD found
static int8_t find_in(uint32_t cluster) {
  found_in = cluster;
  fat32_set_cwd(cluster);
  int8_t r = find(0);
  return r == FAT32_OK && (entry.attributes & FAT32_DIRECTORY) ? FAT32_ENOENT : r;
}
static int8_t find_in_path(void) {
  const uint32_t cwd = fat32_cwd();
  int8_t r = FAT32_ENOENT;
  for (const char *p = path_list; *p && r != FAT32_OK; p += strlen(p) + 1) {
    fat32_set_cwd(home);
    if (fat32_chdir(p) != FAT32_OK)
      continue;
    const uint32_t cluster = fat32_cwd();
    r = find_in(cluster);
    uint8_t shown;
    if (r == FAT32_OK && (type_of(entry.name, &shown) || !entry.name[shown]))
      r = FAT32_ENOENT; // the path is only for programs
    if (r == FAT32_OK) {
      path_found = cluster;
      uint8_t n = copy_text(path_program, entry.name, sizeof path_program - 1);
      while (n && path_program[--n] != '.')
        ;
      path_program[n] = 0;
    }
  }
  fat32_set_cwd(cwd);
  return r;
}
// A large program loads its second part, NAME.BIN, itself: it comes from the same directory, even if there is another one here.
static int8_t find_second_part(void) {
  const uint8_t n = strlen(path_program);
  if (!path_found)
    return FAT32_ENOENT;
  const uint32_t cwd = fat32_cwd(), cluster = path_found;
  path_found = 0;
  if (!n || name_length != n + 4 || !match(".BIN", name + n))
    return FAT32_ENOENT;
  name[n] = 0;
  const uint8_t same = match(path_program, name);
  name[n] = '.';
  int8_t r = same ? find_in(cluster) : FAT32_ENOENT;
  fat32_set_cwd(cwd);
  return r;
}

static void load(uint8_t source) {
  uint8_t verify = S[ST_A];
  KZ(K_VERIFY) = verify;
  KZ(K_STATUS) = 0;
  if (source == FROM_DRIVE) {
    uint8_t e = iec_open(IEC_LFN, 0);
    if (e) {
      if (e == 5)
        KZ(K_STATUS) = 0x80;
      return kernal_error(e);
    }
  } else {
    if (KZ(K_FA) == 1)
      KZ(K_FA) = U13_UNIT;
    if (!KZ(K_FNLEN))
      return kernal_error(8); // missing file name
    if (mount() != FAT32_OK)
      return kernal_error(5); // device not present
    parse_name();
  }
  uint8_t raw = verify & 0x40, check = verify & 1;
  uint32_t to = address(KZ(K_MEMUSS), KZ(K_MEMUSS + 1), KZ(K_DSBANK), KZ(K_DSBANKHI));
  struct listing *l = &listings[0];
  if (source == FROM_DRIVE) {
  } else if (name[0] == '$') {
    source = FROM_LISTING;
    // The listing needs a buffer of its own: listings[0] belongs to buffer 2
    if (channels[0].mode || buffer_free() != 2) {
      status(70, "NO CHANNEL");
      return kernal_error(4);
    }
    const char *pattern = strchr(name, ':');
    if (listing_open(l, pattern ? pattern + 1 : name + 1) != FAT32_OK)
      return kernal_error(4);
  } else {
    int8_t r = find_second_part();
    if (r != FAT32_OK) {
      found_in = fat32_cwd();
      r = find(name_type != 0xff ? name_type : 0);
    }
    if (r == FAT32_OK && (entry.attributes & FAT32_DIRECTORY))
      r = FAT32_EISDIR;
    if ((r == FAT32_ENOENT || r == FAT32_EISDIR) && !check && !wild(name) && !strchr(name, '/') && find_in_path() == FAT32_OK)
      r = FAT32_OK;
    if (r == FAT32_OK)
      r = fat32_open(&file, &entry);
    if (r != FAT32_OK) {
      status_error(r);
      return kernal_error(4); // file not found
    }
    for (uint8_t i = 0; i < 4; i++)
      S[ST_PROGRAM + i] = (found_in | 0x80000000ul) >> 8 * i;
  }
  uint8_t first = !raw, start = 1;
  for (;;) {
    // After the first sector: whole ones from the card straight to their place
    if (source == FROM_CARD && !start && !check) {
      uint32_t whole = piece(to, 0x10000) & ~511ul;
      if (whole) {
        int32_t n = fat32_read(&file, place(to), whole);
        if (n < 0) {
          status_error((int8_t)n);
          KZ(K_STATUS) |= 0x02;
        }
        if (n <= 0)
          break;
        to += n;
        continue;
      }
    }
    int32_t n = source == FROM_DRIVE     ? iec_read(chunk, 256)
                : source == FROM_LISTING ? listing_read(l, chunk, 256)
                                         : fat32_read(&file, chunk, 512);
    if (source == FROM_DRIVE && first && n < 2) { // a drive has no byte to send: no such file
      __kernal_close(IEC_LFN);
      KZ(K_STATUS) |= 0x42;
      return kernal_error(4);
    }
    if (n < 0) {
      if (source != FROM_DRIVE)
        status_error((int8_t)n);
      KZ(K_STATUS) |= 0x02;
      break;
    }
    if (!n)
      break;
    uint8_t *from = chunk;
    if (first) {
      if (n < 2) {
        KZ(K_STATUS) |= 0x02;
        return kernal_error(4);
      }
      if (KZ(K_SA))
        to = address(chunk[0], chunk[1], KZ(K_DSBANK), KZ(K_DSBANKHI));
      from += 2;
      n -= 2;
    }
    if (start) { // BLOAD's message shows it
      first = start = 0;
      for (uint8_t i = 0; i < 4; i++)
        KZ(K_SAL + i) = to >> 8 * i;
    }
    while (n) {
      uint32_t k = piece(to, n);
      if (!k) {
        status(72, "WOULD OVERWRITE m65wedge");
        KZ(K_STATUS) |= 0x02;
        n = 0;
        break;
      }
      uint8_t *at = place(to);
      if (check) {
        uint32_t same = 0;
        while (same < k && at[same] == from[same])
          same++;
        if (same < k) { // the end address tells where the first difference is
          KZ(K_STATUS) |= 0x10;
          to += same;
          break;
        }
      } else {
        memcpy(at, from, k);
      }
      to += k;
      from += k;
      n -= k;
    }
    if (KZ(K_STATUS) & 0x12)
      break;
  }
  if (source == FROM_DRIVE)
    __kernal_close(IEC_LFN);
  KZ(K_STATUS) |= 0x40;
  KZ(K_EAL) = to;
  KZ(K_EAL + 1) = to >> 8;
  KZ(K_EAL + 2) = to >> 16;
  KZ(K_EAL + 3) = to >> 24;
  S[ST_X] = to;
  S[ST_Y] = to >> 8;
  if (source != FROM_DRIVE && status_code == 0)
    status(0, " OK");
}

SMALL static void op_save(void) {
  KZ(K_STATUS) = 0;
  if (KZ(K_FA) == 1)
    KZ(K_FA) = U13_UNIT;
  if (!KZ(K_FNLEN))
    return kernal_error(8);
  if (mount() != FAT32_OK)
    return kernal_error(5);
  if (writing != 0xff) {
    status(70, "NO CHANNEL");
    return;
  }
  parse_name();
  uint8_t raw = KZ(K_VERIFY) & 0x40;
  uint32_t from = address(KZ(K_STAL), KZ(K_STAL + 1), KZ(K_SAL + 2), KZ(K_SAL + 3));
  uint32_t end = address(KZ(K_EAL), KZ(K_EAL + 1), KZ(K_SAL + 2), KZ(K_SAL + 3));
  int8_t r = create(name_type != 0xff ? name_type : 0);
  if (r == FAT32_OK && !raw) {
    uint8_t start[2] = {KZ(K_STAL), KZ(K_STAL + 1)};
    if (fat32_write(start, 2) != 2)
      r = FAT32_ENOSPC;
  }
  while (r == FAT32_OK && from < end) {
    uint32_t k = piece(from, end - from);
    if (!k)
      k = end - from < 0x1f00 - from ? end - from : 0x1f00 - from; // the stub: its bytes as they are
    int32_t w = fat32_write(place(from), k);
    if (w != (int32_t)k)
      r = w < 0 ? (int8_t)w : FAT32_ENOSPC;
    from += k;
  }
  if (r == FAT32_OK)
    r = fat32_commit();
  else
    fat32_abandon();
  if (r != FAT32_OK)
    status_error(r);
  else
    status(0, " OK");
}

// ---------------------------------------------------------------- the bus calls (TALK, LISTEN ...) with unit 13
static void op_bus_talk(void) {
  uint8_t sa = S[ST_SLOT] & 15;
  if (sa == 15 && !S[ST_KIND + 15])
    slot_set(15, KIND_READ, 0);
  S[ST_CUR_IN] = sa;
}

static void op_bus_listen(void) {
  uint8_t what = S[ST_SLOT] & 0xf0, sa = S[ST_SLOT] & 15, slot = sa;
  S[ST_BUS_MODE] = BUS_NOTHING;
  if (what == 0xe0) {
    if (sa != 15)
      close_channel(sa);
    else
      for (uint8_t c = 0; c < 15; c++) // as a drive
        close_channel(c);
    return;
  }
  if (what == 0xf0 || sa == 15) {
    slot = U13_COMMAND;
    slot_set(slot, KIND_WRITE, 1);
  }
  if (!(S[ST_KIND + slot] & KIND_WRITE))
    return;
  S[ST_CUR_OUT] = slot;
  S[ST_BUS_SA] = sa;
  S[ST_BUS_MODE] = what == 0xf0 ? BUS_NAME : BUS_DATA;
}

static void op_flush(void);
SMALL static void op_bus_end(void) {
  uint8_t n = S[ST_POS + U13_COMMAND];
  if (S[ST_CUR_OUT] != U13_COMMAND || !n)
    return;
  if (S[ST_BUS_MODE] == BUS_DATA || S[ST_BUS_SA] == 15) {
    S[ST_SLOT] = U13_COMMAND;
    return op_flush();
  }
  // The name in the command's buffer, as if the KERNAL had it
  static uint8_t saved[K_FNBANKHI - K_FNLEN + 1];
  memcpy(saved, (const uint8_t *)K_FNLEN, sizeof saved);
  uint32_t at = (uint32_t)buffer(1);
  S[ST_POS + U13_COMMAND] = 0;
  KZ(K_FNLEN) = n;
  KZ(K_FNADR) = at;
  KZ(K_FNADR + 1) = at >> 8;
  KZ(K_FNBANK) = at >> 16;
  KZ(K_FNBANKHI) = at >> 24;
  open_channel(S[ST_BUS_SA]);
  memcpy((uint8_t *)K_FNLEN, saved, sizeof saved);
}

// ---------------------------------------------------------------- TAB
// Completes the name in front of the cursor: the program after !, the files after it, and a name behind an open " if unit 13 is the
// default drive. The editor gets the missing characters as if they were typed; if there are none and several names fit, a list of
// them and the line once more.
extern uint8_t u13_feed[U13_FEED_SIZE] FAR(u13_feed);
static struct {
  char *prefix;    // what the names must begin with
  uint8_t length;  // its length
  uint8_t count, more; // names that fit; there are more than in the list
  uint16_t end;    // of the list: strings in chunk
  uint16_t typed;  // characters in u13_feed
} tab __attribute__((section(".lbss.tab")));
#define COMMON shared_name // what all of the names begin with

SMALL static void type(uint8_t c) {
  if (tab.typed < U13_FEED_SIZE - 1)
    u13_feed[tab.typed++] = c;
}
SMALL static void feed(void) { // from now on the editor gets what was typed
  u13_feed[tab.typed] = 0;
  S[ST_FEED] = 0;
  S[ST_FEED + 1] = (uint8_t)(((uint32_t)u13_feed - 0x4c000u) >> 8);
}
SMALL static void type_name(const char *s) {
  while (*s)
    type(shown_as(*s++));
}
SMALL static void type_new_row(void) { // clears the rest of this one
  type(0x1b);
  type('Q');
  type(0x8d);
}

// How many characters two names have in common
SMALL static uint8_t same(const char *a, const char *b) {
  uint8_t n = 0;
  while (a[n] && petscii(a[n]) == petscii(b[n]))
    n++;
  return n;
}
SMALL static void fits(const char *s) {
  if (same(tab.prefix, s) < tab.length)
    return;
  for (uint16_t i = 0; i < tab.end; i += strlen((char *)chunk + i) + 1) {
    const char *other = (char *)chunk + i;
    if (!s[same(s, other)] && !other[same(s, other)])
      return; // the same name in another directory
  }
  const uint8_t n = strlen(s);
  if (tab.end + n < sizeof chunk) {
    copy_text((char *)chunk + tab.end, s, n);
    tab.end += n + 1;
  } else {
    tab.more = 1;
  }
  if (tab.count)
    COMMON[same(COMMON, s)] = 0;
  else
    copy_text(COMMON, s, n);
  if (tab.count < 2)
    tab.count++;
}
// What the names are for
enum { ANY_FILE, COMMAND, PROGRAM, FOLDER_ONLY, IMAGE };
static const char wants[7][9] __attribute__((section(".lrodata.wants"))) = { // the digit: what
    "2DLOAD*", "2LOAD*", "2RUN*", "2DSAVE*", "2DVERIFY*", "3CHDIR*", "4MOUNT*"};

SMALL static void look(uint8_t wanted) {
  if (fat32_dir_open(&dir, fat32_cwd()) != FAT32_OK)
    return;
  while (fat32_dir_next(&dir, &entry) == 1) {
    uint8_t n = strlen(entry.name), shown;
    if (entry.name[0] == '.' && *tab.prefix != '.')
      continue;
    if (entry.attributes & FAT32_DIRECTORY) {
      if (wanted == COMMAND || wanted == IMAGE || n >= FAT32_NAME_MAX) // (MOUNT takes no path)
        continue;
      entry.name[n] = '/';
      entry.name[n + 1] = 0;
    } else if (wanted == FOLDER_ONLY) {
      continue;
    } else if (wanted == IMAGE) {
      if (n < 4 || (!match(".D81", entry.name + n - 4) && !match(".D64", entry.name + n - 4) && !match(".D71", entry.name + n - 4)))
        continue;
    } else if (wanted) {
      // NAME for NAME.PRG, and for BASIC a file without an extension is a program, too
      if (type_of(entry.name, &shown) || (shown == n && (wanted == COMMAND || strchr(entry.name, '.'))) ||
          (wanted == COMMAND && strchr(entry.name, ' ')))
        continue;
      entry.name[shown] = 0;
    }
    fits(entry.name);
  }
}

// The words a program knows as arguments (mega65/info.h), from the start of its file: into entry.name, each with its 0, and an empty
// one at the end. program: its name in the line. Whether it takes names of files, too: also if it doesn't say anything.
SMALL static uint8_t read_usage(const char *program) {
  uint8_t files = 1, n = 0, *to = (uint8_t *)entry.name;
  for (; program[n] && program[n] != ' '; n++)
    name[n] = ascii(program[n]);
  name[n] = 0;
  name_length = n;
  const uint32_t cwd = fat32_cwd();
  int8_t r = find_in(cwd);
  if (r != FAT32_OK)
    r = find_in_path();
  path_found = 0; // that's for a LOAD
  int32_t size = 0;
  if (r == FAT32_OK && fat32_open(&file, &entry) == FAT32_OK)
    size = fat32_read(&file, chunk, sizeof chunk);
  *to = 0;
  for (uint16_t i = 0; i + 12 < (uint16_t)size; i++) {
    if (chunk[i] != 1 || memcmp(chunk + i + 1, "M65:USAGE=", 10))
      continue;
    files = 0;
    for (i += 11; i < (uint16_t)size && chunk[i] && to < (uint8_t *)entry.name + 200; i++) {
      const uint8_t c = chunk[i];
      if (c == '*')
        files = 1;
      else if (c == ' ')
        *to++ = 0;
      else
        *to++ = c >= 'A' && c <= 'Z' ? c | 0x80 : c; // typed with SHIFT: -R isn't -r
    }
    *to++ = 0;
    *to = 0;
    break;
  }
  return files;
}

// The line from its first row to the cursor, in PETSCII as the editor gives it to BASIC, into raw; its length
SMALL static uint8_t read_line(void) {
  uint8_t row = KZ(K_TBLX), rows = 0;
  while (rows < 3 && row && ((volatile uint8_t *)K_BITABL)[row >> 3] & 0x80 >> (row & 7)) {
    row--;
    rows++;
  }
  const uint8_t *from = (const uint8_t *)address(KZ(K_LINE), KZ(K_LINE + 1), KZ(K_LINE + 2), KZ(K_LINE + 3));
  from -= (uint16_t)rows * (KZ(K_COLUMNS) + 1);
  uint8_t n = 0;
  for (;; rows--) {
    const uint8_t to = rows ? KZ(K_SCRT) + 1 : KZ(K_PNTR);
    for (uint8_t x = KZ(K_SCLF); x < to && n < 200; x++) {
      const uint8_t c = from[x];
      raw[n++] = (c & 0x3f) | (c & 0x40) << 1 | (c & 0x20 ? 0 : 0x40);
    }
    if (!rows)
      break;
    from += KZ(K_COLUMNS) + 1;
  }
  raw[n] = 0;
  return n;
}

SMALL static void op_complete(void) {
  S[ST_OP] = OP_PASS;
  const uint8_t n = read_line();
  // The word at the cursor
  uint8_t i = 0, word = 0, quoted = 0, arguments = 0, statement = 0;
  while (raw[i] == ' ')
    i++;
  const uint8_t bang = raw[i] == '!', cd = match("!CD *", raw + i);
  if (bang)
    word = ++i;
  const uint8_t bang_at = i;
  for (; i < n; i++) {
    if (raw[i] == '"') {
      quoted ^= 1;
      word = i + 1;
    } else if (raw[i] == ' ' && !quoted) {
      word = i + 1;
      arguments = 1;
    } else if (raw[i] == ':' && !quoted) {
      statement = i + 1;
    }
  }
  const uint8_t programs = bang && !arguments;
  // SET DEF says where files are, also for a program's arguments; only ! itself is always for unit 13
  uint8_t files = 1;
  if (bang && arguments && !cd && !quoted && raw[bang_at] != '"' && mount() == FAT32_OK)
    files = read_usage(raw + bang_at);
  else
    entry.name[0] = 0;
  const uint8_t away = arguments && !(cd && raw[word] == '/') && *(volatile uint8_t *)K_DEFAULT_DRIVE != U13_UNIT && !match("12:*", raw + word) && !match("13:*", raw + word);
  if (away && !entry.name[0]) {
    S[ST_OP] = OP_COMPLETE;
    return;
  }
  if (bang ? programs && quoted : !quoted || *(volatile uint8_t *)K_DEFAULT_DRIVE != U13_UNIT)
    return;
  uint8_t wanted = programs ? COMMAND : cd ? FOLDER_ONLY : ANY_FILE;
  if (!bang) {
    while (raw[statement] == ' ' || (raw[statement] >= '0' && raw[statement] <= '9')) // also in a program's line
      statement++;
    for (i = 0; i < 7; i++)
      if (match(wants[i] + 1, raw + statement))
        wanted = wants[i][0] - '0';
  }
  if (mount() != FAT32_OK)
    return;
  const uint8_t length = n - word;
  uint8_t start = 0; // of the last name in it
  for (i = 0; i < length; i++) {
    name[i] = ascii(raw[word + i]);
    if (name[i] == '/' || name[i] == ':')
      start = i + 1;
  }
  name[length] = 0;
  tab.prefix = name + start;
  tab.length = length - start;
  tab.count = tab.more = tab.end = tab.typed = 0;
  if (!start)
    for (const char *w = entry.name; *w; w += strlen(w) + 1)
      fits(w);
  const uint32_t cwd = fat32_cwd();
  int8_t r = FAT32_OK;
  if (start && !programs) {
    const char *path = match("12:*", name) || match("13:*", name) ? name + 3 : name;
    if (path != tab.prefix) {
      const char first = *tab.prefix; // the path with its / at the end
      *tab.prefix = 0;
      if (path + 1 != tab.prefix)
        tab.prefix[-1] = 0;
      r = fat32_chdir(path);
      tab.prefix[-1] = '/';
      *tab.prefix = first;
    }
  }
  if (r == FAT32_OK && files && !away && !(bang && *tab.prefix == '-'))
    look(wanted);
  if (programs) {
    for (const char *p = path_list; *p; p += strlen(p) + 1) {
      fat32_set_cwd(home);
      if (fat32_chdir(p) == FAT32_OK)
        look(COMMAND);
    }
  }
  fat32_set_cwd(cwd);
  if (!tab.count) {
    if (bang || wanted)
      S[ST_OP] = OP_COMPLETE; // no name fits: nothing happens
    return;
  }
  S[ST_OP] = OP_COMPLETE;
  const uint8_t whole = strlen(COMMON);
  if (tab.count > 1 && whole == tab.length) {
    uint8_t x = 0;
    const uint16_t room = U13_FEED_SIZE - 16 - n; // for the names: the line comes again behind them
    type_new_row();
    for (uint16_t k = 0; k < tab.end; k += strlen((char *)chunk + k) + 1) {
      const uint8_t w = strlen((char *)chunk + k);
      if (tab.typed + w + 5 > room) {
        tab.more = 1;
        break;
      }
      if (x && x + w + 2 > KZ(K_SCRT) - KZ(K_SCLF)) {
        type_new_row();
        x = 0;
      }
      if (x) {
        type(' ');
        type(' ');
      }
      type_name((char *)chunk + k);
      x += w + 2;
    }
    if (tab.more)
      type_name(" ...");
    type_new_row();
    for (i = 0; i < n; i++)
      type(raw[i]);
  } else {
    const char *rest = COMMON + tab.length;
    if (bang && !quoted && strchr(COMMON, ' ')) { // a name with spaces needs quotes
      for (i = 0; i < length; i++)
        type(0x14);
      type('"');
      for (i = 0; i < start; i++)
        type(raw[word + i]);
      rest = COMMON;
      quoted = 1;
    }
    type_name(rest);
    if (tab.count == 1 && COMMON[whole - 1] != '/') {
      if (quoted)
        type('"');
      if (bang)
        type(' ');
    }
  }
  feed();
}

// ---------------------------------------------------------------- the lines typed last
// One after the other with their 0, the newest first; zeros behind the oldest. The installer puts the saved ones there.
#define history ((uint8_t *)U13_HISTORY_ADDR)
static uint8_t history_at; // the line that's shown: 1 the newest, 0 none
static uint8_t history_typed; // so many characters of it were typed: the search

// !CD FOLDER is BASIC's CHDIR, and SET DEF if a unit is named: a program's folder would end with the program.
// !CD: the card's root; !CD /X: the card also if another unit is the default; !CD 8: unit 8 (Linux has cd in the shell, too)
SMALL static void change_folder(char *line) {
  char *p = line + 3;
  while (*p == ' ')
    p++;
  uint8_t n = strlen(p), unit = 0, i = 0, root = 0;
  while (n && p[n - 1] == ' ')
    n--;
  if (n > 1 && p[0] == '\'' && p[n - 1] == '\'') {
    p++;
    n -= 2;
  }
  if (n > 100)
    return;
  while (i < n && p[i] >= '0' && p[i] <= '9')
    unit = 10 * unit + p[i++] - '0';
  if (i && i < n && p[i] == ':') {
    p += i + 1;
    n -= i + 1;
  } else {
    root = !n;
    unit = root || p[0] == '/' ? U13_UNIT : 0;
  }
  if (unit == 12)
    unit = U13_UNIT;
  uint8_t o = 0;
  const char *s;
  if (n || root) {
    for (s = "CHDIR\""; *s;)
      raw[o++] = *s++;
    for (i = 0; i < n; i++)
      raw[o++] = p[i];
    if (root)
      raw[o++] = '/';
    raw[o++] = '"';
  }
  if (unit) {
    const char digits[3] = {'0' + unit / 10, '0' + unit % 10, 0};
    if (o) {
      raw[o++] = ',';
      raw[o++] = 'U';
      raw[o++] = digits[0];
      raw[o++] = digits[1];
      raw[o++] = ':';
    }
    for (s = "SET DEF "; *s;)
      raw[o++] = *s++;
    raw[o++] = digits[0];
    raw[o++] = digits[1];
  }
  raw[o] = 0;
  memcpy(line, raw, o + 1);
}

SMALL static void remember(void) {
  const char *line = (const char *)0x200 + u13_zp[K_TEXT];
  history_at = 0;
  for (uint8_t i = u13_zp[K_TEXT]; i--;)
    if (((const char *)0x200)[i] != ' ') // a line's number: that's in the program
      return;
  if (!*line || !strcmp((char *)history, line))
    return;
  const uint8_t size = strlen(line) + 1;
  memmove(history + size, history, U13_HISTORY - size);
  memcpy(history, line, size);
  for (uint8_t *p = history + U13_HISTORY - 1; *p; p--) // the oldest lost its end
    *p = 0;
}

// At most 40 characters a line
static const char cd_help[] = "!CD 8:       TO DRIVE 8: FILES WITHOUT A\n"
                              "             UNIT COME FROM THERE NOW\n"
                              "!CD 8:/      ALSO TO ITS ROOT;  8:FOLDER\n"
                              "!CD /        BACK TO THE SD CARD, ALSO !CD\n"
                              "!CD /FOLDER  FROM THE CARD'S ROOT\n"
                              "!CD FOLDER   IN THIS FOLDER;  !CD ..  UP\n"
                              "TAB ADDS THE REST OF A FOLDER'S NAME.\n";

SMALL static void op_remember(void) {
  remember();
  char *line = (char *)0x200 + u13_zp[K_TEXT];
  if (match("!CD --HELP", line)) {
    *line = 0; // BASIC does nothing, and then the editor gets this text
    tab.typed = 0;
    for (const char *t = cd_help; *t; t++)
      if (*t == '\n')
        type_new_row();
      else
        type(*t);
    feed();
  } else if (match("!CD", line) || match("!CD *", line))
    change_folder(line);
}

// Up: the next older line that begins with what is left of the cursor, down: the next newer one, at the end what was typed. (That is
// the beginning of the line that's shown.) Without anything typed: all lines.
SMALL static void op_history(void) {
  S[ST_OP] = OP_COMPLETE;
  // The up key itself (entry.S: it has no character with ALT), or the down key, with SHIFT for up
  const uint8_t up = S[ST_A] == 0xff || S[ST_A] == 0x91 || S[ST_Y] & 3;
  read_line();
  const char *line = raw;
  while (*line == ' ')
    line++;
  const char *p = (const char *)history, *const end = p + U13_HISTORY;
  for (uint8_t i = 1; i < history_at; i++)
    p += strlen(p) + 1;
  if (!history_at || strcmp(p, line)) { // it was changed, or the cursor moved: a new search
    history_at = 0;
    history_typed = strlen(line);
  }
  if (!up && !history_at)
    return;
  const char *found = 0;
  uint8_t at = 0;
  p = (const char *)history;
  for (uint8_t i = 1; p < end && *p && (up || i < history_at); i++, p += strlen(p) + 1)
    if ((!up || i > history_at) && !memcmp(p, line, history_typed) && strcmp(p, line)) {
      found = p;
      at = i;
      if (up)
        break;
    }
  if (up && !found)
    return; // that was the oldest
  history_at = at;
  tab.typed = 0;
  type(0x1b); // to the line's start, and clear it
  type('J');
  type(0x1b);
  type('Q');
  if (found)
    while (*found)
      type(*found++);
  else
    for (uint8_t i = 0; i < history_typed; i++)
      type(line[i]);
  feed();
}

static void op_flush(void) {
  uint8_t slot = S[ST_SLOT];
  if (slot == U13_IEC_OUT)
    return iec_flush();
  if (slot == U13_COMMAND) {
    uint8_t n = S[ST_POS + slot];
    S[ST_POS + slot] = 0;
    command(buffer(1), n);
    return;
  }
  int8_t r = flush(slot);
  if (r != FAT32_OK) {
    status_error(r);
    fat32_abandon();
    writing = 0xff;
    channels[slot].mode = MODE_ERROR;
    S[ST_KIND + slot] = KIND_READ | KIND_WRITE;
    S[ST_PAGE + slot] = 0;
    KZ(K_STATUS) |= 0x03;
  }
}

// Far (lld places it by the name; LTO would keep a function that assembly calls near)
// The KERNAL's vectors to our stub, where they lead to the ROM. (Others stay: who hooked in after us goes on to us, and we must not
// go back to them.)
SMALL static void hook_vectors(void) {
  static const uint8_t slots[U13_ENTRIES] __attribute__((section(".lrodata.slots"))) = U13_VECTOR_SLOTS;
  for (uint8_t k = 0; k < U13_ENTRIES; k++) {
    volatile uint16_t *const vector = (volatile uint16_t *)0x031a + slots[k];
    const uint16_t v = *vector;
    if (v < 0xc000)
      continue;
    S[ST_OLD + 2 * k] = v - 1;
    S[ST_OLD + 2 * k + 1] = (uint16_t)(v - 1) >> 8;
    volatile uint8_t *const aside = (volatile uint8_t *)(0x53900 + ST_ASIDE) + 3 * k;
    aside[1] = v;
    aside[2] = v >> 8;
    *vector = U13_STUB + 3 * k;
  }
  S[ST_BUS_ON] = 0;
}

__attribute__((section(".ltext.u13_c"))) void u13_c(void) {
  S[ST_CARRY] = 0;
  switch (S[ST_OP]) {
  case OP_OPEN:
    op_open();
    break;
  case OP_CLOSE:
    op_close();
    break;
  case OP_CLALL:
    op_clall();
    break;
  case OP_FILL:
    if (S[ST_SLOT] == 15)
      fill_status();
    else if (S[ST_SLOT] >= U13_IEC)
      iec_fill(S[ST_SLOT]);
    else
      fill(S[ST_SLOT]);
    break;
  case OP_FLUSH:
    op_flush();
    break;
  case OP_LOAD:
    op_load();
    break;
  case OP_SAVE:
    op_save();
    break;
  case OP_BUS_TALK:
    op_bus_talk();
    break;
  case OP_BUS_LISTEN:
    op_bus_listen();
    break;
  case OP_RESTART:
    hook_vectors();
    *(volatile uint8_t *)0xffd3018 |= 2; // upper and lower case, as after the start (the ROM has switched to graphics characters)
    break;
  case OP_REMEMBER:
    op_remember();
    break;
  case OP_HISTORY:
    op_history();
    break;
  case OP_COMPLETE:
    op_complete();
    break;
  case OP_BUS_END:
    op_bus_end();
    break;
  case OP_IEC_CLOSE:
    op_iec_close();
    break;
  case OP_IEC_OPEN:
  case OP_IEC_LOAD:
  case OP_IEC_SAVE:
    if (iec_unit() < 8 || iec_unit() == 12 || !__iec_on_the_bus(iec_unit()))
      S[ST_OP] = OP_PASS;
    else if (S[ST_OP] == OP_IEC_OPEN)
      op_iec_open();
    else if (S[ST_OP] == OP_IEC_LOAD)
      op_iec_load();
    else
      op_iec_save();
    break;
  }
  __iec_end(); // between two calls the bus is free, also for the ROM
}
