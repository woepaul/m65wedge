; SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
; SPDX-License-Identifier: GPL-3.0-only
; The SDK's __save_N and __restore_N (crt/save-45gs02.S) in their small form: all sizes share the code. About 40 cycles
; slower for a pair, but 700 bytes smaller, and the driver's bank is full. It mostly waits for the card anyway.

.include "imag.inc"

.section .text.__save_45gs02,"ax",@progbits
.irp n, 1, 2, 3, 4, 5, 6, 7
.globl __save0_\n\()_45gs02, __save_\n\()_45gs02
__save0_\n\()_45gs02:
  ldy #0
__save_\n\()_45gs02:
  pha
  lda #4 * \n
  .if \n < 7
  bra .Lsave
  .endif
.endr

.Lsave:
  php
  sei
  sta .Lsave_count
  eor #$ff
  sec
  adc __rc0
  sta __rc0
  sta .Lsave_to
  lda __rc1
  adc #$ff
  sta __rc1
  sta .Lsave_to + 1
  sta __dma_inline
  .byte $0a, 0                  ; F018A list format, no other options
  .byte 0                       ; copy
.Lsave_count:
  .short 0
  .short __rc20
  .byte 0
.Lsave_to:
  .short 0
  .byte 0
  .short 0
  tya
  beq 1f
  eor #$ff
  sec
  adc __rc0
  sta __rc0
  bcs 1f
  dec __rc1                     ; with interrupts off: the stack pointer was 256 too high
1:
  plp
  pla
  ldz #0
  rts

.section .text.__restore_45gs02,"ax",@progbits
.irp n, 1, 2, 3, 4, 5, 6, 7
.globl __restore0_\n\()_45gs02, __restore_\n\()_45gs02
__restore0_\n\()_45gs02:
  ldy #0
__restore_\n\()_45gs02:
  pha
  lda #4 * \n
  .if \n < 7
  bra .Lrestore
  .endif
.endr

.Lrestore:
  php
  sei
  sta .Lrestore_count
  tya
  clc
  adc __rc0
  sta .Lrestore_from
  ldy __rc1
  bcc 1f
  iny
1:
  sty .Lrestore_from + 1
  sta __dma_inline
  .byte $0a, 0
  .byte 0
.Lrestore_count:
  .short 0
.Lrestore_from:
  .short 0
  .byte 0
  .short __rc20
  .byte 0
  .short 0
  clc
  adc .Lrestore_count
  bcc 1f
  iny
1:
  sta __rc0
  sty __rc1
  plp
  pla
  ldz #0
  rts
