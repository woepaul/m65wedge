; SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
; SPDX-License-Identifier: GPL-3.0-only
; memcmp in 50 bytes instead of the SDK's 260: the near memory is short here, and nothing waits for it. At most 64 KB - 1.
.include "imag.inc"
.global memcmp
.section .text.memcmp,"ax",@progbits
memcmp:                        ; __rc2-5, __rc6-9, the size in __rc10-13; the result in __rc2-5
  ldz #0
.Lnext:
  lda __rc10
  ora __rc11
  beq .Lresult                 ; the same: A is 0, and the carry is set below
  lda __rc10
  bne .Lcount
  dec __rc11
.Lcount:
  dec __rc10
  lda [__rc2],z
  sec
  sbc [__rc6],z
  bne .Ldiffer
  inz
  bne .Lnext
  inc __rc3
  bne .Lsecond
  inw __rc4
.Lsecond:
  inc __rc7
  bne .Lnext
  inw __rc8
  bra .Lnext
.Lresult:
  sec
.Ldiffer:                      ; A is the difference, the carry clear if it's negative
  sta __rc2
  lda #0
  sbc #0
  sta __rc3
  sta __rc4
  sta __rc5
  ldz #0
  rts
