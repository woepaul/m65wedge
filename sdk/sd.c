// The block device of our FAT32 on the MEGA65 (block.h): sectors of the SD card through the SD controller at $D680.
//
// HYPPO set the card up (SDHC: sector numbers, not byte addresses) and owns it: no reset here. It and the F011
// emulation (mounted disk images) use the same controller, but only when the program asks them to, so a
// command of theirs is never in flight here; the wait at the start covers one anyway.
//
// Writing (docs/fat32-design.md, gates 10 and 11): only while fat32.c has armed the write (its own guard allows
// only the FATs, FSInfo and the data area), inside the window if one is set, and never sector 0. The controller's own gates help: a write needs $57 right before $03 (the gate closes by itself after
// about 1 ms, then $03 reports an error), and sector 0 needs another gate ($4D) that this code never opens. A
// hypervisor trap in between (m65fs's frame loop) restores the sector number and buffer, or makes the write fail;
// every written sector is read back and compared.
#include <mega65/block.h>
#include <string.h>

#define SD_STATUS (*(volatile uint8_t *)0xffd3680) // write: command; read: bits 0-1 busy, 6 error
#define SD_SECTOR ((volatile uint8_t *)0xffd3681)  // 4 bytes, the lowest first
#define SD_SWITCH (*(volatile uint8_t *)0xffd3689) // bit 7: the sector buffer shows the SD card's (not the F011's)
#define SD_BUFFER ((uint8_t *)0xffd6e00)
#define SD_READ 0x02
#define SD_WRITE 0x03
#define SD_OPEN_GATE 0x57

volatile uint16_t block_armed;
static uint32_t window_start, window_count; // count 0: the whole card

void block_window(uint32_t start, uint32_t count) {
  window_start = start;
  window_count = count;
}

// Waits until the controller isn't busy: 0, or not 0 for an error (or no end in about a second).
static uint8_t wait(void) {
  for (uint32_t tries = 400000; tries; tries--) {
    const uint8_t status = SD_STATUS;
    if (status & 0x40)
      return 1;
    if (!(status & 3))
      return 0;
  }
  return 1;
}

static void set_sector(uint32_t lba) {
  SD_SECTOR[0] = lba;
  SD_SECTOR[1] = lba >> 8;
  SD_SECTOR[2] = lba >> 16;
  SD_SECTOR[3] = lba >> 24;
}

// The card's sector into the controller's buffer: 0 if it worked
static uint8_t fetch(uint32_t lba) {
  if (wait())
    return 1;
  set_sector(lba);
  SD_STATUS = SD_READ;
  // The controller can report the end before the card has delivered: status 1 alone then means a failed read
  return wait() || SD_STATUS & 0x67;
}

int8_t block_read(uint32_t lba, uint8_t *buffer) {
  if (window_count) {
    if (lba >= window_count)
      return -1;
    lba += window_start;
  }
  for (uint8_t attempt = 0; attempt < 3; attempt++) {
    if (fetch(lba))
      continue;
    const uint8_t old = SD_SWITCH;
    SD_SWITCH = old | 0x80;
    memcpy(buffer, SD_BUFFER, SECTOR_SIZE);
    SD_SWITCH = old;
    return 0;
  }
  return -1;
}

int8_t block_write(uint32_t lba, const uint8_t *buffer) {
  const uint8_t armed = block_armed == BLOCK_ARMED;
  block_armed = 0;
  if (!armed)
    return -1;
  if (window_count) {
    if (lba >= window_count)
      return -1;
    lba += window_start;
  }
  if (!lba)
    return -1; // never the MBR
  const uint8_t old = SD_SWITCH;
  int8_t result = -1;
  for (uint8_t attempt = 0; attempt < 3 && result; attempt++) {
    if (wait())
      continue;
    SD_SWITCH = old | 0x80;
    memcpy(SD_BUFFER, buffer, SECTOR_SIZE);
    set_sector(lba);
    SD_STATUS = SD_OPEN_GATE;
    SD_STATUS = SD_WRITE;
    if (wait() || SD_STATUS & 0x67)
      continue;
    // Read back and compare
    if (!fetch(lba) && !memcmp(SD_BUFFER, buffer, SECTOR_SIZE))
      result = 0;
  }
  SD_SWITCH = old;
  return result;
}

uint32_t block_count(void) { return window_count; }

// Unit 12 writes (gate 11, agreed by the user 2026-12-23)
uint8_t block_writable(void) { return 1; }
