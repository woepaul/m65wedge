// Our FAT32 (docs/fat32-design.md): one volume, the first FAT32 partition of the device (or a volume without a
// partition table). Ported from m65fs's fat32 package. No heap; all numbers 32-bit.
#ifndef FAT32_H
#define FAT32_H

#include <stdint.h>

enum {
  FAT32_OK = 0,
  FAT32_EIO = -1,      // the device failed: the volume refuses everything until fat32_mount
  FAT32_ENOFS = -2,    // no FAT32 volume, or one whose boot sector doesn't pass the checks
  FAT32_ECORRUPT = -3, // a damaged structure (a cluster out of range, a chain too short or too long)
  FAT32_ENOENT = -4,   // no such file or directory
  FAT32_ENOTDIR = -5,  // a part of the path is a file
  FAT32_EISDIR = -6,   // a directory where a file is needed
  FAT32_ENAME = -7,    // an empty or too long name
  FAT32_ENOTMOUNTED = -8,
  FAT32_EEXIST = -9,    // the name exists already
  FAT32_ENOSPC = -10,   // no free cluster (or: a file that must be contiguous, or one in more than 16 pieces)
  FAT32_ENOTEMPTY = -11,
  FAT32_EBUSY = -12,    // a file is being written: no second one, and no directory may be deleted or moved meanwhile
  FAT32_EINVAL = -13,   // the root, "." or ".." where a name is needed, a directory into itself, no file being written
};

#define FAT32_NAME_MAX 255

// Attributes
#define FAT32_READ_ONLY 0x01
#define FAT32_HIDDEN 0x02
#define FAT32_SYSTEM 0x04
#define FAT32_VOLUME 0x08
#define FAT32_DIRECTORY 0x10
#define FAT32_ARCHIVE 0x20

struct fat32_entry {
  char name[FAT32_NAME_MAX + 1]; // the long name, or the short one (lowercase flags applied); not ASCII: '?'
  char short_name[13];           // "NAME.EXT" as stored
  uint8_t attributes;
  uint32_t cluster; // the first one; 0 for an empty file (and for ".." pointing to the root)
  uint32_t size;
  uint16_t date, time; // last change, as FAT has them
  // Where it is: the directory's first cluster, the slot of its first long-name entry, how many slots
  uint32_t dir_cluster;
  uint16_t slot;
  uint8_t slots;
};

struct fat32_dir {
  uint32_t first, cluster; // the directory's first and current cluster
  uint32_t slot;           // the next slot (32 bytes each) from the start
};

struct fat32_file {
  uint32_t first, size, position;
  uint32_t cluster, index; // a cluster of the file and its number in the chain (0: the first), 0/0: none yet
};

int8_t fat32_mount(void);
void fat32_unmount(void);
// Drops the cached sectors (the volume stays mounted): when something else (HYPPO, the PC) may have changed it.
void fat32_forget(void);

// A directory: 0 is the root. fat32_dir_next gives 1 and the next entry (volume names left out, "." and ".."
// included), 0 at the end, or an error.
int8_t fat32_dir_open(struct fat32_dir *dir, uint32_t cluster);
int8_t fat32_dir_next(struct fat32_dir *dir, struct fat32_entry *entry);

// A path with '/' between names, from the root if it starts with '/', else from the current directory; ".."
// and "." work. Names match their long or their short form, case-insensitively (ASCII).
int8_t fat32_find(const char *path, struct fat32_entry *entry);
int8_t fat32_chdir(const char *path);
uint32_t fat32_cwd(void); // the current directory's first cluster
// The path of the directory that starts there, at the end of the buffer: "/LABS/NATIVE", "/" for the root. If it
// doesn't fit (or can't be read), its last parts without the '/' in front. *e is only for the work.
char *fat32_path(uint32_t cluster, char *buffer, uint32_t size, struct fat32_entry *e);
int8_t fat32_set_cwd(uint32_t cluster); // the directory that starts there (0: the root), as HYPPO's getcwd gives it

int8_t fat32_open(struct fat32_file *file, const struct fat32_entry *entry);
// Where a file lies, if it is contiguous: its first sector on the device and its sectors (the size rounded up);
// FAT32_ENOSPC if it is in pieces (HYPPO mounts only contiguous disk images).
int8_t fat32_extent(const struct fat32_entry *entry, uint32_t *lba, uint32_t *sectors);
// Up to n bytes from the position; the number read (0 at the end) or an error.
int32_t fat32_read(struct fat32_file *file, void *buffer, uint32_t n);
void fat32_seek(struct fat32_file *file, uint32_t position);

// Writing (docs/fat32-design.md, "Write order"): every operation is complete on the card when it returns, and an
// interruption at any point loses no existing data (at worst clusters that nobody references).
//
// One file at a time: fat32_create names it (a new file, or one whose content is replaced), fat32_write appends,
// fat32_commit puts it on the card. Until then only free clusters were written: fat32_abandon (or a crash) leaves
// the card as it was. Names: ASCII 32-126 without "*/:<>?\| and not ending in a space or dot.
int8_t fat32_create(const char *path);
int32_t fat32_write(const void *buffer, uint32_t n); // n (fewer only before an error, given next time), or an error
int8_t fat32_commit(void);
void fat32_abandon(void);

int8_t fat32_mkdir(const char *path);
int8_t fat32_delete(const char *path); // a file, or an empty directory
// Renames or moves a file or directory; the new name must not exist (except as the same entry: case changes).
int8_t fat32_rename(const char *from, const char *to);

// The free space in KB, from FSInfo (checked like fat32_create does; FAT32_ENOENT: the volume has no usable count).
int8_t fat32_free(uint32_t *kilobytes);
// All space for files in KB, of the mounted volume
uint32_t fat32_size(void);

// The time for new and changed entries: (date << 16) | time, as FAT has them. The default (weak) is 1980-01-01.
uint32_t fat32_clock(void);

#endif
