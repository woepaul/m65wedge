// Our FAT32, reading and writing (docs/fat32-design.md). Ported from m65fs (BootSector, Partition, DirectoryParser, the reading
// part of Fat32Volume). Every value from the card is checked before it is used: a damaged card gives an error, never
// a hang or a read outside the volume.
#include <mega65/block.h>
#include <mega65/fat32.h>
#include <stdbool.h>
#include <string.h>

#define NONE 0xffffffffu
#define END_OF_CHAIN 1        // next_cluster: the chain ends here
#define MAX_SLOTS 65536ul     // entries of a directory, at most (FAT's limit)
#define MAX_CLUSTERS 0x0ffffff5ul

static uint8_t mounted;
static uint32_t fat_lba, data_lba, max_cluster, root_cluster, cwd;
static uint8_t cluster_shift; // sectors per cluster = 1 << cluster_shift
// For writing: the FATs, the end of the data area, the FSInfo sector (0: none, or not usable)
static uint8_t fats, write_ready;
static uint32_t fat_size, data_end, fsinfo_lba;
static uint8_t fat_dirty; // fat_cache has changes that are not on the card yet
static uint8_t writing;   // a file is being written (fat32_create .. fat32_commit)
static uint8_t changing;  // an operation has begun to change the volume (begin .. finish)

// Sector caches: the FAT, directories, and file data that isn't a whole sector
static uint8_t fat_cache[SECTOR_SIZE], dir_cache[SECTOR_SIZE], data_cache[SECTOR_SIZE];
static uint32_t fat_cached = NONE, dir_cached = NONE, data_cached = NONE;

// Little-endian values; the MEGA65 (and the PC) is little-endian and loads them at any address.
// On the MEGA65 what runs once per operation (mount, path lookup, create, commit, rename, ...) goes to the slow attic
// RAM (COLD); the loops over entries, clusters and sectors (WARM, and the read path) are placed like the program's
// other code.
// FAT32_NO_ATTIC: everything in fast memory (tests/fat32/r6/wspeed.c compares)
#if defined(__mos__) && !defined(FAT32_NO_ATTIC) // __mos__: also in the SDK library, built without __MEGA65__
#include <mega65/attic.h>
#define COLD __attic_code __attribute__((minsize))
#define COLD_DATA(name) __attic_bss(name) // only the writing part's: it waits on the card anyway
#else
#define COLD
#ifdef __mos__
#define COLD_DATA(name) __attribute__((section(".lbss." #name))) // (small objects would go to bank 0)
#else
#define COLD_DATA(name)
#endif
#endif
// What runs for each directory entry, FAT entry, sector or write call (tests/fat32/r6/wspeed.c: in the attic RAM,
// making a small file took 4 times as long): not forced into the attic; the program's layout decides. Not
// inlined, as before.
#define WARM __attribute__((noinline))

static uint16_t get16(const uint8_t *p) {
  uint16_t v;
  memcpy(&v, p, 2);
  return v;
}
static uint32_t get32(const uint8_t *p) {
  uint32_t v;
  memcpy(&v, p, 4);
  return v;
}

// (Every writing operation ends with the FAT written, so nothing is lost here.)
static void forget(void) {
  fat_cached = dir_cached = data_cached = NONE;
  fat_dirty = 0;
}

void fat32_forget(void) { forget(); }

// After a device error nothing is trusted any more: mount again.
static int8_t failed(void) {
  mounted = 0;
  forget();
  return FAT32_EIO;
}

static int8_t load(uint8_t *cache, uint32_t *cached, uint32_t lba) {
  if (*cached == lba)
    return FAT32_OK;
  *cached = NONE;
  if (block_read(lba, cache))
    return failed();
  *cached = lba;
  return FAT32_OK;
}

// A FAT32 boot sector, as far as the first sector tells: 512 bytes per sector, sectors per cluster a power of two,
// no FAT16 root directory, a FAT32 FAT size.
COLD static uint8_t is_fat32(const uint8_t *b) {
  return b[510] == 0x55 && b[511] == 0xaa && get16(b + 11) == SECTOR_SIZE && b[13] && !(b[13] & (b[13] - 1)) &&
         get16(b + 17) == 0 && get16(b + 22) == 0 && get32(b + 36) != 0;
}

COLD int8_t fat32_mount(void) {
  mounted = write_ready = writing = changing = 0; // also a failed mount ends a file being written
  forget();
  uint8_t *const b = data_cache;
  const uint32_t device = block_count();
  if (block_read(0, b))
    return FAT32_EIO;
  uint32_t start = 0, room = device; // the volume's first sector and the sectors it may have (0: not known)
  if (!is_fat32(b)) {
    // The MBR: the first FAT32 partition (the MEGA65's card has its system partition, type $41, too)
    if (b[510] != 0x55 || b[511] != 0xaa)
      return FAT32_ENOFS;
    uint8_t i = 0;
    for (; i < 4; i++) {
      const uint8_t *e = b + 0x1be + i * 16;
      if ((e[4] == 0x0b || e[4] == 0x0c) && get32(e + 12)) {
        start = get32(e + 8);
        room = get32(e + 12);
        break;
      }
    }
    if (i == 4 || !start || (device && (start >= device || room > device - start)) || room > NONE - start)
      return FAT32_ENOFS;
    if (block_read(start, b))
      return FAT32_EIO;
    if (!is_fat32(b))
      return FAT32_ENOFS;
  }
  const uint32_t total = get16(b + 19) ? get16(b + 19) : get32(b + 32);
  const uint16_t reserved = get16(b + 14);
  const uint8_t fats_ = b[16];
  const uint32_t fat_size_ = get32(b + 36);
  if (!reserved || fats_ < 1 || fats_ > 2 || !total || (room && total > room) || total > NONE - start)
    return FAT32_ENOFS;
  if (fat_size_ >= total / fats_)
    return FAT32_ENOFS;
  const uint32_t meta = reserved + fats_ * fat_size_; // sectors before the data
  if (meta >= total)
    return FAT32_ENOFS;
  uint8_t shift = 0;
  while ((1u << shift) != b[13])
    shift++;
  uint32_t clusters = (total - meta) >> shift;
  if (!clusters)
    return FAT32_ENOFS;
  if (clusters > MAX_CLUSTERS - 1)
    clusters = MAX_CLUSTERS - 1;
  if (fat_size_ < (clusters + 2 + 127) >> 7) // the FAT must have an entry for every cluster
    return FAT32_ENOFS;
  const uint32_t root = get32(b + 44) & 0x0fffffff;
  if (root < 2 || root > clusters + 1)
    return FAT32_ENOFS;
  cluster_shift = shift;
  fat_lba = start + reserved;
  data_lba = start + meta;
  max_cluster = clusters + 1;
  root_cluster = cwd = root;
  fats = fats_;
  fat_size = fat_size_;
  data_end = data_lba + (clusters << shift);
  // FSInfo: in the reserved sectors, not the boot sector or its copy (its content is checked before writing)
  const uint16_t info = get16(b + 48);
  fsinfo_lba = info && info < reserved && info != get16(b + 50) ? start + info : 0;
  forget(); // data_cache held the boot sector
  mounted = 1;
  return FAT32_OK;
}

COLD void fat32_unmount(void) {
  mounted = writing = 0;
  forget();
}

static uint32_t cluster_lba(uint32_t cluster) { return data_lba + ((cluster - 2) << cluster_shift); }

// Not a cluster of the data area: 0, 1 (free, reserved) or behind the last one. (As one unsigned comparison,
// c - 2 > max_cluster - 2, the code was bigger: max_cluster is loaded again after each call.)
static bool bad_cluster(uint32_t c) { return c < 2 || c > max_cluster; }

// The sector of a directory slot (32 bytes, 16 a sector) in the cluster that has it
static uint32_t slot_sector(uint32_t cluster, uint32_t slot) {
  return cluster_lba(cluster) + ((slot >> 4) & ((1u << cluster_shift) - 1));
}

// The first cluster of a directory entry (high and low 16 bits)
static uint32_t entry_cluster(const uint8_t *s) { return ((uint32_t)get16(s + 20) << 16 | get16(s + 26)) & 0x0fffffff; }

// The cluster after *cluster in its chain: FAT32_OK and the next one (checked to be a data cluster), END_OF_CHAIN,
// or an error (a free or bad cluster in a chain is damage).
static int8_t next_cluster(uint32_t *cluster) {
  const uint32_t c = *cluster;
  if (bad_cluster(c))
    return FAT32_ECORRUPT;
  const uint32_t lba = fat_lba + (c >> 7);
  // The writing part writes a changed FAT sector before it reads chains: anything else would be a bug
  if (fat_dirty && fat_cached != lba)
    return failed();
  const int8_t r = load(fat_cache, &fat_cached, lba);
  if (r)
    return r;
  const uint32_t next = get32(fat_cache + ((uint16_t)(c & 127) << 2)) & 0x0fffffff;
  if (next >= 0x0ffffff8)
    return END_OF_CHAIN;
  if (bad_cluster(next))
    return FAT32_ECORRUPT;
  *cluster = next;
  return FAT32_OK;
}

COLD int8_t fat32_dir_open(struct fat32_dir *dir, uint32_t cluster) {
  if (!mounted)
    return FAT32_ENOTMOUNTED;
  if (!cluster)
    cluster = root_cluster;
  if (bad_cluster(cluster))
    return FAT32_ECORRUPT;
  dir->first = dir->cluster = cluster;
  dir->slot = 0;
  return FAT32_OK;
}

// The next slot; at the end of a cluster the next cluster. dir->cluster 0: the directory has ended.
WARM static int8_t step(struct fat32_dir *dir) {
  if (++dir->slot >= MAX_SLOTS) {
    dir->cluster = 0;
    return FAT32_OK;
  }
  if (dir->slot & ((16ul << cluster_shift) - 1))
    return FAT32_OK;
  const int8_t r = next_cluster(&dir->cluster);
  if (r == END_OF_CHAIN)
    dir->cluster = 0;
  else if (r)
    return r;
  return FAT32_OK;
}

static uint8_t checksum(const uint8_t *name11) {
  uint8_t sum = 0;
  for (uint8_t i = 0; i < 11; i++)
    sum = (uint8_t)(((sum & 1) << 7) | (sum >> 1)) + name11[i];
  return sum;
}

static char ascii(uint16_t c) { return c >= 0x20 && c < 0x7f ? (char)c : '?'; }

// "NAME.EXT" from the 11 bytes; with lower set, the lowercase flags of byte 12 are applied.
WARM static void short_name(char *out, const uint8_t *s, uint8_t lower) {
  uint8_t n = 0;
  for (uint8_t i = 0; i < 11; i++) {
    uint8_t c = s[i];
    if (i == 0 && c == 0x05)
      c = 0xe5; // $05 stands for a real $E5
    if (i == 8) {
      // trailing spaces of the base are gone; a dot only if there is an extension
      while (n && out[n - 1] == ' ')
        n--;
      if (s[8] == ' ' && s[9] == ' ' && s[10] == ' ')
        break;
      out[n++] = '.';
    }
    char a = ascii(c);
    if (a >= 'A' && a <= 'Z' && (lower & (i < 8 ? 0x08 : 0x10)))
      a += 'a' - 'A';
    out[n++] = a;
  }
  while (n && out[n - 1] == ' ')
    n--;
  out[n] = 0;
}

// Where each of the 13 characters of a long-name slot is
static const uint8_t lfn_offsets[13] = {1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30};

WARM int8_t fat32_dir_next(struct fat32_dir *dir, struct fat32_entry *e) {
  if (!mounted)
    return FAT32_ENOTMOUNTED;
  uint8_t expect = 0, complete = 0, sum = 0; // the long name being collected: the next ordinal, done, checksum
  uint16_t lfn_slot = 0;
  int8_t r;
  for (;;) {
    if (!dir->cluster)
      return 0;
    r = load(dir_cache, &dir_cached, slot_sector(dir->cluster, dir->slot));
    if (r)
      return r;
    const uint8_t *s = dir_cache + ((uint16_t)(dir->slot & 15) << 5);
    const uint16_t slot = (uint16_t)dir->slot;
    const uint8_t first = s[0], attributes = s[11];
    if (!first) {
      dir->cluster = 0; // the end mark
      return 0;
    }
    if (first == 0xe5) {
      expect = complete = 0;
    } else if ((attributes & 0x3f) == 0x0f) {
      // A long-name slot: they come from the last part to the first; ordinals count down to 1
      const uint8_t ordinal = first & 0x1f;
      if (first & 0x40) {
        expect = ordinal;
        sum = s[13];
        lfn_slot = slot;
        const uint16_t end = (uint16_t)ordinal * 13;
        e->name[end < FAT32_NAME_MAX ? end : FAT32_NAME_MAX] = 0;
      }
      complete = 0;
      if (!expect || ordinal != expect || s[13] != sum) {
        expect = 0; // orphaned or inconsistent
      } else {
        for (uint8_t k = 0; k < 13; k++) {
          const uint16_t at = (uint16_t)(ordinal - 1) * 13 + k;
          const uint16_t c = get16(s + lfn_offsets[k]);
          if (at < FAT32_NAME_MAX)
            e->name[at] = c == 0 || c == 0xffff ? 0 : ascii(c);
        }
        if (!--expect)
          complete = 1;
      }
    } else if (attributes & FAT32_VOLUME) {
      expect = complete = 0;
    } else {
      // The short entry
      short_name(e->short_name, s, 0);
      if (!complete || checksum(s) != sum || !e->name[0]) {
        short_name(e->name, s, s[12]);
        lfn_slot = slot;
      }
      e->attributes = attributes;
      e->cluster = entry_cluster(s);
      e->size = get32(s + 28);
      e->time = get16(s + 22);
      e->date = get16(s + 24);
      e->dir_cluster = dir->first;
      e->slot = lfn_slot;
      e->slots = (uint8_t)(slot - lfn_slot + 1);
      r = step(dir);
      return r ? r : 1;
    }
    r = step(dir);
    if (r)
      return r;
  }
}

static char lower(char c) { return c >= 'A' && c <= 'Z' ? c + ('a' - 'A') : c; }

static uint8_t same(const char *name, const char *part, uint16_t length) {
  for (uint16_t i = 0; i < length; i++)
    if (!name[i] || lower(name[i]) != lower(part[i]))
      return 0;
  return !name[length];
}

// An entry for a directory that has none of its own (the root, or where a path ends in ".")
COLD static void directory(struct fat32_entry *e, uint32_t cluster) {
  memset(e, 0, sizeof *e);
  e->attributes = FAT32_DIRECTORY;
  e->cluster = cluster;
}

// The entry of a name (its long or short form) in the directory starting at cluster `here`
WARM static int8_t find_in(uint32_t here, const char *name, uint16_t length, struct fat32_entry *e) {
  struct fat32_dir d;
  int8_t r = fat32_dir_open(&d, here);
  if (r)
    return r;
  do {
    r = fat32_dir_next(&d, e);
    if (r < 0)
      return r;
    if (!r)
      return FAT32_ENOENT;
  } while (!same(e->name, name, length) && !same(e->short_name, name, length));
  if ((e->attributes & FAT32_DIRECTORY) && !e->cluster && e->name[0] == '.')
    e->cluster = root_cluster; // ".." of a directory in the root
  return FAT32_OK;
}

// fat32_find for the path from `path` to `stop`
COLD static int8_t find_range(const char *path, const char *stop, struct fat32_entry *e) {
  if (!mounted)
    return FAT32_ENOTMOUNTED;
  uint32_t here = path < stop && *path == '/' ? root_cluster : cwd;
  directory(e, here);
  while (path < stop) {
    while (path < stop && *path == '/')
      path++;
    if (path == stop)
      break;
    const char *end = path;
    while (end < stop && *end != '/')
      end++;
    if (end - path > FAT32_NAME_MAX)
      return FAT32_ENAME;
    const uint16_t length = (uint16_t)(end - path);
    if (!(e->attributes & FAT32_DIRECTORY))
      return FAT32_ENOTDIR;
    if (length == 1 && path[0] == '.') {
      directory(e, here);
    } else if (length == 2 && path[0] == '.' && path[1] == '.' && here == root_cluster) {
      directory(e, here); // the root has no ".."
    } else {
      const int8_t r = find_in(here, path, length, e);
      if (r)
        return r;
      if (e->attributes & FAT32_DIRECTORY)
        here = e->cluster;
    }
    path = end;
  }
  return FAT32_OK;
}

COLD int8_t fat32_find(const char *path, struct fat32_entry *e) { return find_range(path, path + strlen(path), e); }

COLD int8_t fat32_chdir(const char *path) {
  struct fat32_entry e;
  const int8_t r = fat32_find(path, &e);
  if (r)
    return r;
  if (!(e.attributes & FAT32_DIRECTORY))
    return FAT32_ENOTDIR;
  if (bad_cluster(e.cluster))
    return FAT32_ECORRUPT;
  cwd = e.cluster;
  return FAT32_OK;
}

uint32_t fat32_cwd(void) { return cwd; }

// The way up by "..", and in each parent the name of where we came from
COLD __attribute__((noinline)) char *fat32_path(uint32_t cluster, char *buffer, uint32_t size, struct fat32_entry *e) {
  char *start = buffer + size - 1;
  struct fat32_dir d;
  *start = 0;
  if (!cluster || cluster == root_cluster) {
    *--start = '/';
    return start;
  }
  do {
    if (fat32_dir_open(&d, cluster))
      break;
    do
      if (fat32_dir_next(&d, e) != 1)
        goto part;
    while (strcmp(e->name, ".."));
    const uint32_t parent = e->cluster ? e->cluster : root_cluster;
    if (fat32_dir_open(&d, parent))
      break;
    do
      if (fat32_dir_next(&d, e) != 1)
        goto part;
    while (!(e->attributes & FAT32_DIRECTORY) || e->cluster != cluster || e->name[0] == '.');
    const uint32_t n = strlen(e->name);
    if ((uint32_t)(start - buffer) <= n)
      break;
    start -= n;
    memcpy(start, e->name, n);
    *--start = '/';
    cluster = parent;
  } while (cluster != root_cluster);
  if (cluster == root_cluster)
    return start;
part:
  return *start ? start + 1 : start;
}

int8_t fat32_set_cwd(uint32_t cluster) {
  if (!cluster)
    cluster = root_cluster;
  if (bad_cluster(cluster))
    return FAT32_ECORRUPT;
  cwd = cluster;
  return FAT32_OK;
}

COLD int8_t fat32_open(struct fat32_file *f, const struct fat32_entry *e) {
  if (!mounted)
    return FAT32_ENOTMOUNTED;
  if (e->attributes & FAT32_DIRECTORY)
    return FAT32_EISDIR;
  // More clusters than the volume has: damage (a chain that loops would be read in circles)
  if (e->size && (e->size - 1) >> (cluster_shift + 9) >= max_cluster - 1)
    return FAT32_ECORRUPT;
  f->first = e->cluster;
  f->size = e->size;
  f->position = 0;
  f->cluster = f->index = 0;
  return FAT32_OK;
}

void fat32_seek(struct fat32_file *f, uint32_t position) { f->position = position; }

COLD int8_t fat32_extent(const struct fat32_entry *e, uint32_t *lba, uint32_t *sectors) {
  struct fat32_file f;
  int8_t r = fat32_open(&f, e);
  if (r)
    return r;
  uint32_t c = e->cluster;
  const uint32_t clusters = (e->size + (SECTOR_SIZE << cluster_shift) - 1) >> (cluster_shift + 9);
  for (uint32_t i = 1; c && i < clusters; i++) {
    const uint32_t before = c;
    r = next_cluster(&c);
    if (r)
      return r == END_OF_CHAIN ? FAT32_ECORRUPT : r;
    if (c != before + 1)
      return FAT32_ENOSPC;
  }
  *lba = e->cluster ? cluster_lba(e->cluster) : 0;
  *sectors = (e->size + SECTOR_SIZE - 1) >> 9;
  return FAT32_OK;
}

int32_t fat32_read(struct fat32_file *f, void *buffer, uint32_t n) {
  if (!mounted)
    return FAT32_ENOTMOUNTED;
  if (f->position >= f->size)
    return 0;
  if (n > f->size - f->position)
    n = f->size - f->position;
  if (n > 0x7fffffff)
    n = 0x7fffffff;
  uint8_t *out = buffer;
  uint32_t done = 0;
  // One sector at a time: a whole one straight to the buffer, else through the cache
  while (done < n) {
    // The cluster of the position: on from the one we know, or from the start
    const uint32_t want = f->position >> (cluster_shift + 9);
    if (!f->cluster || want < f->index) {
      f->cluster = f->first;
      f->index = 0;
    }
    while (f->index < want) {
      const int8_t r = next_cluster(&f->cluster);
      if (r) {
        f->cluster = 0;
        return r == END_OF_CHAIN ? FAT32_ECORRUPT : r; // the chain is shorter than the file
      }
      f->index++;
    }
    if (bad_cluster(f->cluster)) {
      f->cluster = 0;
      return FAT32_ECORRUPT;
    }
    const uint32_t lba = cluster_lba(f->cluster) + ((f->position >> 9) & ((1u << cluster_shift) - 1));
    const uint16_t offset = f->position & (SECTOR_SIZE - 1);
    uint16_t part = SECTOR_SIZE - offset;
    if (part > n - done)
      part = (uint16_t)(n - done);
    if (part == SECTOR_SIZE) {
      if (block_read(lba, out + done))
        return failed();
    } else {
      const int8_t r = load(data_cache, &data_cached, lba);
      if (r)
        return r;
      memcpy(out + done, data_cache + offset, part);
    }
    done += part;
    f->position += part;
  }
  return (int32_t)done;
}

// ---------------------------------------------------------------------------------------------------------------
// Writing (docs/fat32-design.md, "Write order"; ported from m65fs's Fat32Volume, ShortNames, DirEntryCodec).
// Programs that don't write don't get any of it (LTO). All of it waits on the card: in the attic on the MEGA65.

#define EOC 0x0fffffffu
#define CLEAN_BIT 0x08000000u // FAT entry 1: the volume was left in order
#define FREE_RUNS 16          // pieces of a file being written

static uint8_t manage_clean;           // the volume was clean when we began: we mark it dirty during each change
static uint32_t free_count, next_free; // FSInfo's numbers (free_count NONE: not known)

// The file being written: data only in clusters nobody references, reserved in memory until fat32_commit
COLD_DATA(fat32_w) static struct {
  uint8_t contiguous, runs;
  int8_t error; // an error after a partial write, for the next call
  uint16_t length;
  uint32_t dir, size;
  uint32_t start[FREE_RUNS], count[FREE_RUNS];
  char name[FAT32_NAME_MAX + 1];
  uint8_t buffer[SECTOR_SIZE];
} w;

// Scratch entry for the operations (the MEGA65's stack is small)
static struct fat32_entry found;

#ifdef __mos__ // also in the SDK library, which is built without __MEGA65__
// The real time clock (as posix/time.c): BCD; the hour with bit 7 for 24 hours, else bit 5 for PM. Weak: a test
// gives its own fixed time.
static uint8_t from_bcd(uint8_t b) { return (b >> 4) * 10 + (b & 15); }
__attribute__((weak)) COLD uint32_t fat32_clock(void) {
  const volatile uint8_t *rtc = (const volatile uint8_t *)0xffd7110;
  uint8_t r[6], same;
  memset(r, 0xff, sizeof r); // no BCD: at least two reads
  do {
    same = 1;
    for (uint8_t i = 0; i < 6; i++) {
      const uint8_t b = rtc[i];
      same &= r[i] == b;
      r[i] = b;
    }
  } while (!same);
  const uint8_t hour = r[2] & 0x80 ? from_bcd(r[2] & 0x3f) : from_bcd(r[2] & 0x1f) % 12 + (r[2] & 0x20 ? 12 : 0);
  const uint16_t date = (uint16_t)((from_bcd(r[5]) + 20) << 9 | from_bcd(r[4]) << 5 | from_bcd(r[3]));
  const uint16_t time = (uint16_t)(hour << 11 | from_bcd(r[1]) << 5 | from_bcd(r[0]) >> 1);
  return (uint32_t)date << 16 | time;
}
#else
__attribute__((weak)) uint32_t fat32_clock(void) { return (uint32_t)((0 << 9) | (1 << 5) | 1) << 16; }
#endif

// The only way to the card's write function. Allowed: the FATs, the data area, FSInfo; never the MBR, the boot
// sector or other reserved sectors. A refused write is a bug: the volume stops.
WARM static int8_t put(uint32_t lba, const uint8_t *b) {
  if (!mounted)
    return FAT32_ENOTMOUNTED;
  if ((lba < fat_lba || lba >= data_end) && (!fsinfo_lba || lba != fsinfo_lba))
    return failed();
  if (b != dir_cache && lba == dir_cached)
    dir_cached = NONE;
  if (b != data_cache && lba == data_cached)
    data_cached = NONE;
  block_armed = BLOCK_ARMED;
  if (block_write(lba, b)) {
    block_armed = 0;
    return failed();
  }
  return FAT32_OK;
}

// The changed FAT sector into both FATs
COLD static int8_t fat_flush(void) {
  if (!fat_dirty)
    return FAT32_OK;
  fat_dirty = 0;
  int8_t r = put(fat_cached, fat_cache);
  if (!r && fats == 2)
    r = put(fat_cached + fat_size, fat_cache);
  return r;
}

// The FAT sector (of the first FAT) into fat_cache; a changed one is written first.
WARM static int8_t fat_load(uint32_t lba) {
  if (fat_cached == lba)
    return FAT32_OK;
  if (fat_dirty) {
    const int8_t r = fat_flush();
    if (r)
      return r;
  }
  return load(fat_cache, &fat_cached, lba);
}

WARM static int8_t fat_get(uint32_t c, uint32_t *value) {
  const int8_t r = fat_load(fat_lba + (c >> 7));
  if (!r)
    *value = get32(fat_cache + ((uint16_t)(c & 127) << 2)) & 0x0fffffff;
  return r;
}

// Sets the low 28 bits of an entry (the top 4 stay, as FAT32 wants)
WARM static int8_t fat_put(uint32_t c, uint32_t value) {
  const int8_t r = fat_load(fat_lba + (c >> 7));
  if (r)
    return r;
  uint8_t *p = fat_cache + ((uint16_t)(c & 127) << 2);
  const uint32_t v = (get32(p) & 0xf0000000) | (value & 0x0fffffff);
  memcpy(p, &v, 4);
  fat_dirty = 1;
  return FAT32_OK;
}

// Once after each mount: the clean bit and FSInfo (checked, never trusted blindly)
COLD static int8_t prepare(void) {
  if (!mounted)
    return FAT32_ENOTMOUNTED;
  if (write_ready)
    return FAT32_OK;
  uint32_t v;
  int8_t r = fat_get(1, &v);
  if (r)
    return r;
  manage_clean = (v & CLEAN_BIT) != 0; // a volume that was left dirty stays marked so
  free_count = NONE;
  next_free = 2;
  if (fsinfo_lba) {
    r = load(data_cache, &data_cached, fsinfo_lba);
    if (r)
      return r;
    if (get32(data_cache) == 0x41615252 && get32(data_cache + 484) == 0x61417272 &&
        get32(data_cache + 508) == 0xaa550000) {
      const uint32_t count = get32(data_cache + 488), hint = get32(data_cache + 492);
      if (count <= max_cluster - 1)
        free_count = count;
      if (hint >= 2 && hint <= max_cluster)
        next_free = hint;
    } else {
      fsinfo_lba = 0; // not an FSInfo sector: never written
    }
  }
  write_ready = 1;
  return FAT32_OK;
}

COLD int8_t fat32_free(uint32_t *kilobytes) {
  int8_t r = prepare();
  if (r)
    return r;
  if (free_count == NONE)
    return FAT32_ENOENT;
  *kilobytes = cluster_shift ? free_count << (cluster_shift - 1) : free_count >> 1;
  return FAT32_OK;
}

COLD uint32_t fat32_size(void) { return (data_end - data_lba) >> 1; }

COLD static int8_t set_clean(uint8_t clean) {
  if (!manage_clean)
    return FAT32_OK;
  uint32_t v;
  int8_t r = fat_get(1, &v);
  if (r)
    return r;
  const uint32_t want = clean ? v | CLEAN_BIT : v & ~CLEAN_BIT;
  if (want != v && (r = fat_put(1, want)) == FAT32_OK)
    r = fat_flush();
  return r;
}

// Before the first change of an operation
COLD static int8_t begin(void) {
  changing = 1;
  return set_clean(0);
}

// The end of every operation that called begin, also a failed one: the FAT, the clean bit, FSInfo.
COLD static int8_t finish(int8_t r) {
  if (!changing || !mounted)
    return r;
  changing = 0;
  int8_t f = fat_flush();
  if (!f)
    f = set_clean(1);
  if (!f && fsinfo_lba && (f = load(data_cache, &data_cached, fsinfo_lba)) == FAT32_OK) {
    memcpy(data_cache + 488, &free_count, 4);
    memcpy(data_cache + 492, &next_free, 4);
    f = put(fsinfo_lba, data_cache);
  }
  return r ? r : f;
}

// A cluster of the file being written (not in the FAT yet)
WARM static uint8_t reserved(uint32_t c) {
  if (writing)
    for (uint8_t i = 0; i < w.runs; i++)
      if (c - w.start[i] < w.count[i])
        return 1;
  return 0;
}

WARM static int8_t is_free(uint32_t c, uint8_t *yes) {
  uint32_t v;
  const int8_t r = fat_get(c, &v);
  *yes = !r && !v && !reserved(c);
  return r;
}

// The first free cluster from `from` on (around the end to 2)
WARM static int8_t find_free(uint32_t from, uint32_t *out) {
  if (bad_cluster(from))
    from = 2;
  uint32_t c = from;
  for (uint32_t n = max_cluster - 1; n; n--) {
    uint8_t yes;
    const int8_t r = is_free(c, &yes);
    if (r)
      return r;
    if (yes) {
      *out = c;
      return FAT32_OK;
    }
    if (++c > max_cluster)
      c = 2;
  }
  return FAT32_ENOSPC;
}

// A cluster now in use: FSInfo's numbers
WARM static void take(uint32_t c) {
  if (free_count != NONE && free_count)
    free_count--;
  next_free = c + 1 > max_cluster ? 2 : c + 1;
}

// Frees a chain (0: none). A damaged chain stops with an error: then some clusters stay lost, nothing worse.
COLD static int8_t free_chain(uint32_t c) {
  for (uint32_t n = max_cluster; c && n; n--) {
    if (bad_cluster(c))
      return FAT32_ECORRUPT;
    uint32_t next;
    int8_t r = fat_get(c, &next);
    if (r)
      return r;
    if (!next)
      return FAT32_ECORRUPT;
    if ((r = fat_put(c, 0)))
      return r;
    if (free_count != NONE)
      free_count++;
    if (next >= 0x0ffffff8)
      return FAT32_OK;
    c = next;
  }
  return c ? FAT32_ECORRUPT : FAT32_OK;
}

// A new cluster of a directory: data_cache (made by the caller, data_cached NONE) as its first sector, zeros after
WARM static int8_t write_cluster(uint32_t c) {
  const uint32_t lba = cluster_lba(c);
  for (uint8_t i = 0; i < (uint8_t)(1u << cluster_shift); i++) {
    if (i == 1)
      memset(data_cache, 0, SECTOR_SIZE);
    const int8_t r = put(lba + i, data_cache);
    if (r)
      return r;
  }
  return FAT32_OK;
}

// --- Directory slots

// The sector of a slot of the directory that starts at `first`
COLD static int8_t slot_lba(uint32_t first, uint32_t slot, uint32_t *lba) {
  uint32_t c = first;
  for (uint32_t index = slot >> (4 + cluster_shift); index; index--) {
    const int8_t r = next_cluster(&c);
    if (r)
      return r == END_OF_CHAIN ? FAT32_ECORRUPT : r;
  }
  *lba = slot_sector(c, slot);
  return FAT32_OK;
}

COLD static int8_t read_slot(uint32_t first, uint32_t slot, uint8_t *out) {
  uint32_t lba;
  int8_t r = slot_lba(first, slot, &lba);
  if (!r && !(r = load(dir_cache, &dir_cached, lba)))
    memcpy(out, dir_cache + ((uint16_t)(slot & 15) << 5), 32);
  return r;
}

// What edit_slots writes: deleted marks, or a new entry (long-name slots, then `short_slot`)
COLD_DATA(fat32_edit) static struct {
  uint8_t deleting, sum;
  const char *name;
  uint16_t length;
  uint8_t short_slot[32];
} edit;

COLD static void fill_slot(uint8_t *s, uint8_t i, uint8_t count) {
  if (edit.deleting) {
    s[0] = 0xe5;
    return;
  }
  if (i == count - 1) {
    memcpy(s, edit.short_slot, 32);
    return;
  }
  const uint8_t ordinal = count - 1 - i; // the last part of the name first
  memset(s, 0, 32);
  s[0] = ordinal | (i ? 0 : 0x40);
  s[11] = 0x0f;
  s[13] = edit.sum;
  for (uint8_t k = 0; k < 13; k++) {
    const uint16_t at = (uint16_t)(ordinal - 1) * 13 + k;
    const uint16_t c = at < edit.length ? (uint8_t)edit.name[at] : at == edit.length ? 0 : 0xffff;
    memcpy(s + lfn_offsets[k], &c, 2);
  }
}

// Writes `count` slots from `slot` on; each sector once, in order (the short entry, the last slot, last)
COLD static int8_t edit_slots(uint32_t first, uint32_t slot, uint8_t count) {
  uint32_t lba = NONE;
  for (uint8_t i = 0; i < count; i++) {
    uint32_t l;
    int8_t r = slot_lba(first, slot + i, &l);
    if (r)
      return r;
    if (l != lba) {
      if (lba != NONE && (r = put(lba, dir_cache)))
        return r;
      if ((r = load(dir_cache, &dir_cached, l)))
        return r;
      lba = l;
    }
    fill_slot(dir_cache + ((uint16_t)((slot + i) & 15) << 5), i, count);
  }
  return lba == NONE ? FAT32_OK : put(lba, dir_cache);
}

// `k` free slots in a row (deleted, or after the end mark); the directory grows by zeroed clusters if needed.
COLD static int8_t free_slots(uint32_t first, uint8_t k, uint32_t *out) {
  uint32_t c = first, last = first, slot = 0, run = 0, start = 0;
  uint8_t past_end = 0;
  for (;; slot++) {
    if (slot && !(slot & ((16ul << cluster_shift) - 1))) {
      last = c;
      const int8_t r = next_cluster(&c);
      if (r == END_OF_CHAIN)
        break;
      if (r)
        return r;
    }
    if (slot >= MAX_SLOTS)
      return FAT32_ENOSPC;
    const int8_t r = load(dir_cache, &dir_cached, slot_sector(c, slot));
    if (r)
      return r;
    const uint8_t b = dir_cache[(uint16_t)(slot & 15) << 5];
    past_end |= !b;
    if (past_end || b == 0xe5) {
      if (!run++)
        start = slot;
      if (run == k) {
        *out = start;
        return FAT32_OK;
      }
    } else {
      run = 0;
    }
  }
  // The free run at the end goes on in new clusters
  if (!run)
    start = slot;
  while (slot < start + k) {
    if (slot >= MAX_SLOTS)
      return FAT32_ENOSPC;
    uint32_t n;
    int8_t r = find_free(next_free, &n);
    memset(data_cache, 0, SECTOR_SIZE);
    data_cached = NONE;
    if (!r)
      r = write_cluster(n);
    if (!r)
      r = fat_put(n, EOC);
    if (!r)
      r = fat_put(last, n);
    if (!r)
      r = fat_flush();
    if (r)
      return r;
    take(n);
    last = n;
    slot += 16ul << cluster_shift;
  }
  *out = start;
  return FAT32_OK;
}

// --- Names

static uint8_t short_char(char c) {
  return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') ||
         (c && strchr("$%'-_@~`!(){}^#&", c));
}

static char upper(char c) { return c >= 'a' && c <= 'z' ? c - ('a' - 'A') : c; }

COLD static int8_t check_name(const char *name, uint16_t length) {
  if (!length || length > FAT32_NAME_MAX || (name[0] == '.' && (length == 1 || (length == 2 && name[1] == '.'))))
    return FAT32_ENAME;
  for (uint16_t i = 0; i < length; i++)
    if (name[i] < 0x20 || name[i] > 0x7e || strchr("\"*/:<>?\\|", name[i]))
      return FAT32_ENAME;
  return name[length - 1] == ' ' || name[length - 1] == '.' ? FAT32_ENAME : FAT32_OK;
}

static void pack(uint8_t *out, const char *base, uint8_t base_length, const char *ext, uint8_t ext_length) {
  memset(out, ' ', 11);
  memcpy(out, base, base_length);
  memcpy(out + 8, ext, ext_length);
}

// The 11 bytes if the name is a valid 8.3 name in capitals (then it needs no long-name slots)
COLD static uint8_t exact(const char *name, uint16_t length, uint8_t *out) {
  uint16_t dot = length;
  while (dot && name[dot - 1] != '.')
    dot--;
  const uint16_t base = dot ? dot - 1 : length, ext = dot ? length - dot : 0;
  if (!base || base > 8 || ext > 3 || (dot && !ext))
    return 0;
  for (uint16_t i = 0; i < length; i++)
    if (i != base && (!short_char(name[i]) || (name[i] >= 'a' && name[i] <= 'z')))
      return 0;
  pack(out, name, (uint8_t)base, name + length - ext, (uint8_t)ext);
  return 1;
}

// Whether a short name is in the directory (the entry at slot `except` doesn't count)
WARM static int8_t taken(uint32_t first, const uint8_t *name11, uint32_t except, uint8_t *yes) {
  struct fat32_dir d;
  int8_t r = fat32_dir_open(&d, first);
  *yes = 0;
  while (!r && d.cluster) {
    const uint32_t slot = d.slot;
    if ((r = load(dir_cache, &dir_cached, slot_sector(d.cluster, slot))))
      break;
    const uint8_t *s = dir_cache + ((uint16_t)(slot & 15) << 5);
    if (!s[0])
      break;
    if (s[0] != 0xe5 && (s[11] & 0x3f) != 0x0f && slot != except && !memcmp(s, name11, 11)) {
      *yes = 1;
      break;
    }
    r = step(&d);
  }
  return r;
}

// An 8.3 alias for a long name: capitals, '_' for other characters, "~N" until it is unique (as Windows, Linux)
COLD static int8_t alias(uint32_t dir, const char *name, uint16_t length, uint32_t except, uint8_t *out) {
  char base[8], ext[3];
  uint8_t base_length = 0, ext_length = 0, lossy = 0;
  // The last dot (after spaces and leading dots are gone) starts the extension
  uint16_t dot = length, lead = 0;
  while (lead < length && (name[lead] == '.' || name[lead] == ' '))
    lead++;
  for (uint16_t i = lead; i < length; i++)
    if (name[i] == '.')
      dot = i;
  for (uint16_t i = 0; i < length; i++) {
    const char c = upper(name[i]);
    if (i == dot)
      continue; // the dot before the extension
    if (c == ' ' || i < lead || c == '.') {
      lossy = 1; // spaces, leading dots and other dots are left out
      continue;
    }
    const char s = short_char(c) ? c : '_';
    lossy |= s != c;
    if (i < dot) {
      if (base_length < 8)
        base[base_length++] = s;
      else
        lossy = 1;
    } else if (ext_length < 3) {
      ext[ext_length++] = s;
    } else {
      lossy = 1;
    }
  }
  // (The base is never empty: leading dots and spaces are left out, so a name has a character before its last dot.)
  uint8_t yes;
  int8_t r;
  if (!lossy) {
    pack(out, base, base_length, ext, ext_length);
    if ((r = taken(dir, out, except, &yes)) || !yes)
      return r;
  }
  for (uint32_t n = 1; n < 1000000; n++) {
    char tail[8];
    uint8_t t = sizeof tail;
    for (uint32_t v = n; v; v /= 10)
      tail[--t] = '0' + v % 10;
    tail[--t] = '~';
    const uint8_t tail_length = sizeof tail - t;
    const uint8_t keep = base_length + tail_length > 8 ? 8 - tail_length : base_length;
    char b[8];
    memcpy(b, base, keep);
    memcpy(b + keep, tail + t, tail_length);
    pack(out, b, keep + tail_length, ext, ext_length);
    if ((r = taken(dir, out, except, &yes)) || !yes)
      return r;
  }
  return FAT32_ENOSPC;
}

static void set_cluster(uint8_t *s, uint32_t c) {
  const uint16_t high = (uint16_t)(c >> 16), low = (uint16_t)c;
  memcpy(s + 20, &high, 2);
  memcpy(s + 26, &low, 2);
}

// Last change (and access date) now
static void touch(uint8_t *s) {
  const uint32_t now = fat32_clock();
  const uint16_t date = (uint16_t)(now >> 16), time = (uint16_t)now;
  memcpy(s + 18, &date, 2);
  memcpy(s + 22, &time, 2);
  memcpy(s + 24, &date, 2);
}

// A new entry in the directory `dir`: from `copy` (an old short slot: rename) or new with these fields.
// `except`: a slot whose short name doesn't count (the entry being renamed).
COLD static int8_t add_entry(uint32_t dir, const char *name, uint16_t length, uint8_t attributes, uint32_t cluster,
                             uint32_t size, const uint8_t *copy, uint32_t except) {
  uint8_t *s = edit.short_slot;
  int8_t r = FAT32_OK;
  const uint8_t long_slots = exact(name, length, s) ? 0 : (uint8_t)((length + 12) / 13);
  if (long_slots && (r = alias(dir, name, length, except, s)))
    return r;
  if (copy) {
    memcpy(s + 11, copy + 11, 21);
    s[12] = 0; // the lowercase flags were the old short name's
  } else {
    memset(s + 11, 0, 21);
    s[11] = attributes;
    touch(s);
    memcpy(s + 14, s + 22, 4); // created = changed
    set_cluster(s, cluster);
    memcpy(s + 28, &size, 4);
  }
  edit.deleting = 0;
  edit.sum = checksum(s);
  edit.name = name;
  edit.length = length;
  uint32_t slot;
  if (!(r = free_slots(dir, long_slots + 1, &slot)))
    r = edit_slots(dir, slot, long_slots + 1);
  return r;
}

// The directory of a path's last name, and the name ("a/b/c": the directory a/b and "c")
COLD static int8_t split(const char *path, uint32_t *dir, const char **name, uint16_t *length) {
  const char *end = path + strlen(path), *n = end;
  while (n > path && n[-1] != '/')
    n--;
  const int8_t r = find_range(path, n, &found);
  if (r)
    return r;
  if (!(found.attributes & FAT32_DIRECTORY))
    return FAT32_ENOTDIR;
  if (bad_cluster(found.cluster))
    return FAT32_ECORRUPT;
  *dir = found.cluster;
  *name = n;
  *length = end - n > FAT32_NAME_MAX ? FAT32_NAME_MAX + 1 : (uint16_t)(end - n);
  return check_name(n, *length);
}

// An entry that a path names, but not the root, "." or ".."
COLD static int8_t find_entry(const char *path) {
  int8_t r = prepare();
  if (!r)
    r = fat32_find(path, &found);
  if (!r && (!found.slots || !strcmp(found.name, ".") || !strcmp(found.name, "..")))
    r = FAT32_EINVAL;
  return r;
}

// --- Files

COLD int8_t fat32_create(const char *path) {
  if (writing)
    return FAT32_EBUSY;
  int8_t r = prepare();
  const char *name;
  uint16_t length;
  uint32_t dir;
  if (r || (r = split(path, &dir, &name, &length)))
    return r;
  r = find_in(dir, name, length, &found);
  if (!r && (found.attributes & FAT32_DIRECTORY))
    return FAT32_EISDIR;
  if (r && r != FAT32_ENOENT)
    return r;
  memcpy(w.name, name, length);
  w.name[length] = 0;
  w.length = length;
  w.dir = dir;
  w.size = 0;
  w.runs = 0;
  w.error = 0;
  // Disk images must be contiguous: HYPPO mounts only those
  const char *e = name + length - 4;
  w.contiguous = length > 4 && e[0] == '.' && lower(e[1]) == 'd' &&
                 (!memcmp(e + 2, "81", 2) || !memcmp(e + 2, "64", 2) || !memcmp(e + 2, "71", 2));
  writing = 1;
  return FAT32_OK;
}

// The next cluster for the file: after its last one if that is free, else the next free run
WARM static int8_t grow(void) {
  uint32_t c;
  int8_t r;
  if (w.runs) {
    c = w.start[w.runs - 1] + w.count[w.runs - 1];
    uint8_t yes = 0;
    if (c <= max_cluster && (r = is_free(c, &yes)))
      return r;
    if (yes) {
      w.count[w.runs - 1]++;
      return FAT32_OK;
    }
    if (w.contiguous || w.runs == FREE_RUNS)
      return FAT32_ENOSPC;
  } else {
    c = next_free;
  }
  if ((r = find_free(c, &c)))
    return r;
  w.start[w.runs] = c;
  w.count[w.runs++] = 1;
  return FAT32_OK;
}

WARM static uint32_t last_lba(void) {
  return cluster_lba(w.start[w.runs - 1] + w.count[w.runs - 1] - 1) +
         (((w.size - 1) >> 9) & ((1u << cluster_shift) - 1));
}

// Appends; the number of bytes written (fewer only before an error, which the next call gives), or an error.
WARM int32_t fat32_write(const void *buffer, uint32_t n) {
  if (!writing)
    return FAT32_EINVAL;
  if (w.error) {
    const int8_t r = w.error;
    w.error = 0;
    return r;
  }
  if (!mounted)
    return FAT32_ENOTMOUNTED;
  if (n > 0xffffffffu - w.size)
    n = 0xffffffffu - w.size;
  if (n > 0x7fffffff)
    n = 0x7fffffff;
  const uint8_t *in = buffer;
  uint32_t done = 0;
  while (done < n) {
    const uint16_t offset = w.size & (SECTOR_SIZE - 1);
    int8_t r;
    // An error after some bytes: those bytes (they are in the file), the error on the next call
    if (!(w.size & ((SECTOR_SIZE << cluster_shift) - 1)) && (r = grow()))
      return done ? (w.error = r, (int32_t)done) : r;
    uint16_t part = SECTOR_SIZE - offset;
    if (part > n - done)
      part = (uint16_t)(n - done);
    w.size += part;
    if (part == SECTOR_SIZE) {
      r = put(last_lba(), in + done);
    } else {
      memcpy(w.buffer + offset, in + done, part);
      r = offset + part == SECTOR_SIZE ? put(last_lba(), w.buffer) : FAT32_OK;
    }
    if (r) {
      w.size -= part;
      return done ? (w.error = r, (int32_t)done) : r;
    }
    done += part;
  }
  return (int32_t)done;
}

COLD void fat32_abandon(void) { writing = 0; }

COLD int8_t fat32_commit(void) {
  if (!writing)
    return FAT32_EINVAL;
  // After a device error the volume has stopped: that error. "No space" after a partial write: what is written counts.
  int8_t r = mounted ? FAT32_OK : w.error ? w.error : FAT32_ENOTMOUNTED;
  if (r)
    writing = 0;
  const uint16_t rest = w.size & (SECTOR_SIZE - 1);
  if (!r && rest) {
    memset(w.buffer + rest, 0, SECTOR_SIZE - rest);
    r = put(last_lba(), w.buffer);
  }
  // 1. the data is there; 2. the chain in both FATs
  if (!r)
    r = begin();
  for (uint8_t i = 0; !r && i < w.runs; i++)
    for (uint32_t c = w.start[i], end = c + w.count[i]; !r && c < end; c++) {
      r = fat_put(c, c + 1 < end ? c + 1 : i + 1 < w.runs ? w.start[i + 1] : EOC);
      take(c);
    }
  if (!r)
    r = fat_flush();
  const uint32_t first = w.runs ? w.start[0] : 0;
  uint8_t referenced = 0; // an entry points to the new chain
  writing = 0;
  // 3. the entry: a new one, or the old one switched to the new chain; 4. the old chain freed
  if (!r) {
    r = find_in(w.dir, w.name, w.length, &found);
    if (r == FAT32_ENOENT) {
      r = add_entry(w.dir, w.name, w.length, FAT32_ARCHIVE, first, w.size, NULL, NONE);
      referenced = !r;
    } else if (!r && (found.attributes & FAT32_DIRECTORY)) {
      r = FAT32_EISDIR;
    } else if (!r) {
      const uint32_t slot = found.slot + found.slots - 1, old = found.cluster;
      uint8_t *s = edit.short_slot;
      if (!(r = read_slot(found.dir_cluster, slot, s))) {
        set_cluster(s, first);
        memcpy(s + 28, &w.size, 4);
        s[11] |= FAT32_ARCHIVE;
        touch(s);
        edit.deleting = 0;
        if (!(r = edit_slots(found.dir_cluster, slot, 1))) {
          referenced = 1;
          r = free_chain(old);
        }
      }
    }
    if (r && !referenced && mounted && first)
      free_chain(first); // no entry for it after all (a full directory): give the clusters back
  }
  return finish(r);
}

// --- Directories, delete, rename

COLD int8_t fat32_mkdir(const char *path) {
  int8_t r = prepare();
  const char *name;
  uint16_t length;
  uint32_t dir, c;
  if (r || (r = split(path, &dir, &name, &length)))
    return r;
  r = find_in(dir, name, length, &found);
  if (r != FAT32_ENOENT)
    return r ? r : FAT32_EEXIST;
  if ((r = find_free(next_free, &c)))
    return r;
  // 1. the new cluster with "." and ".."; 2. its end of chain; 3. the entry in the parent
  if ((r = begin()))
    return finish(r);
  uint8_t *const dots = data_cache;
  data_cached = NONE;
  memset(dots, 0, SECTOR_SIZE);
  for (uint8_t i = 0; i < 2; i++) {
    uint8_t *s = dots + i * 32;
    memset(s, ' ', 11);
    memset(s, '.', i + 1);
    s[11] = FAT32_DIRECTORY;
    touch(s);
    memcpy(s + 14, s + 22, 4);
    set_cluster(s, i ? (dir == root_cluster ? 0 : dir) : c);
  }
  if (!(r = write_cluster(c)) && !(r = fat_put(c, EOC)) && !(r = fat_flush())) {
    take(c);
    r = add_entry(dir, name, length, FAT32_DIRECTORY, c, 0, NULL, NONE);
    if (r && r != FAT32_EIO && mounted && !fat_put(c, 0) && free_count != NONE)
      free_count++;
  }
  return finish(r);
}

COLD int8_t fat32_delete(const char *path) {
  int8_t r = find_entry(path);
  if (r)
    return r;
  const uint32_t dir = found.dir_cluster, slot = found.slot, cluster = found.cluster;
  const uint8_t slots = found.slots;
  if (found.attributes & FAT32_DIRECTORY) {
    if (writing)
      return FAT32_EBUSY;
    if (bad_cluster(cluster))
      return FAT32_ECORRUPT;
    struct fat32_dir d;
    if ((r = fat32_dir_open(&d, cluster)))
      return r;
    while ((r = fat32_dir_next(&d, &found)) == 1)
      if (strcmp(found.name, ".") && strcmp(found.name, ".."))
        return FAT32_ENOTEMPTY;
    if (r)
      return r;
  }
  // 1. the entry and its long-name slots deleted; 2. the chain freed
  edit.deleting = 1;
  if (!(r = begin()) && !(r = edit_slots(dir, slot, slots)))
    r = free_chain(cluster);
  if (cwd == cluster)
    cwd = root_cluster;
  return finish(r);
}

COLD int8_t fat32_rename(const char *from, const char *to) {
  int8_t r = find_entry(from);
  if (r)
    return r;
  const uint32_t from_dir = found.dir_cluster, from_slot = found.slot, cluster = found.cluster;
  const uint8_t slots = found.slots, is_dir = (found.attributes & FAT32_DIRECTORY) != 0;
  if (is_dir && writing)
    return FAT32_EBUSY;
  const char *name;
  uint16_t length;
  uint32_t dir;
  if ((r = split(to, &dir, &name, &length)))
    return r;
  r = find_in(dir, name, length, &found);
  if (!r && (found.dir_cluster != from_dir || found.slot != from_slot))
    return FAT32_EEXIST;
  if (r && r != FAT32_ENOENT)
    return r;
  // A directory can't go into itself: from the target up to the root, by ".."
  uint8_t s[32];
  if (is_dir && dir != from_dir)
    for (uint32_t p = dir, n = 0;; n++) {
      if (p == cluster)
        return FAT32_EINVAL;
      if (p == root_cluster)
        break;
      if (n > 65536 || (r = read_slot(p, 1, s)))
        return r ? r : FAT32_ECORRUPT;
      if (memcmp(s, "..         ", 11))
        return FAT32_ECORRUPT;
      p = entry_cluster(s);
      if (!p)
        p = root_cluster;
      else if (bad_cluster(p))
        return FAT32_ECORRUPT;
    }
  // 1. the new entry (with the old one's fields); 2. the old one deleted; 3. ".." of a moved directory
  if ((r = read_slot(from_dir, from_slot + slots - 1, s)))
    return r;
  if (!(r = begin()) &&
      !(r = add_entry(dir, name, length, 0, 0, 0, s, dir == from_dir ? from_slot + slots - 1 : NONE))) {
    edit.deleting = 1;
    r = edit_slots(from_dir, from_slot, slots);
    if (!r && is_dir && dir != from_dir && !(r = read_slot(cluster, 1, edit.short_slot))) {
      if (memcmp(edit.short_slot, "..         ", 11)) {
        r = FAT32_ECORRUPT;
      } else {
        set_cluster(edit.short_slot, dir == root_cluster ? 0 : dir);
        edit.deleting = 0;
        r = edit_slots(cluster, 1, 1);
      }
    }
  }
  return finish(r);
}
