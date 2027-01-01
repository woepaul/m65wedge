// The sector device under our FAT32 code (docs/fat32-design.md). On the MEGA65 sd.c drives the SD controller;
// on the PC tests/fat32/host_block.c works on an image file. 512-byte sectors, numbered from 0.
#ifndef FAT32_BLOCK_H
#define FAT32_BLOCK_H

#include <stdint.h>

#define SECTOR_SIZE 512

// 0 if it worked, else not 0. The buffer may be anywhere in memory.
int8_t block_read(uint32_t lba, uint8_t *buffer);

// Writes only while block_armed is BLOCK_ARMED, and clears it: fat32.c arms right before each write it means
// (after its own checks), so runaway code that jumps here writes nothing.
int8_t block_write(uint32_t lba, const uint8_t *buffer);
#define BLOCK_ARMED 0x5ac3
extern volatile uint16_t block_armed;

// The device's size in sectors, 0 if not known (the SD card).
uint32_t block_count(void);

// Whether block_write can write at all (the SD card: not before the writing part has passed its gates on the
// machine, docs/fat32-design.md). Unit 12 answers EROFS to every writing call while it is 0.
uint8_t block_writable(void);

// The SD card (sd.c): from now on, sector n is the card's sector start + n, and only `count` sectors exist; reads
// and writes outside are refused. Writing works only inside such a window (gate 10: a test image file on the
// card). block_window(0, 0): the whole card again.
void block_window(uint32_t start, uint32_t count);

#endif
