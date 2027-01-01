; SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
; SPDX-License-Identifier: GPL-3.0-only
; m65wedge's assembly part.
;
; The stub (bank 0, $1EA5): the KERNAL's vectors point to its entries. Each is a JSR to common, so the return
; address says which vector it was; common jumps to far_entry in the window page (bank 5, $50000, which the far
; jump maps to $4000-$7FFF). The window page answers what it can (the fast paths), calls C for the rest, or goes on
; to the vector that was there before; the way back is the stub's u13_exit in any case.
#include "u13.h"

; An address in the window page as the CPU sees it there ($50000-$53FFF at $4000-$7FFF); the lower 16 bits of a far
; data address in bank 5 (for the DMA). For code mos16() gives the window address, so the DMA lists' own addresses
; (in .ltext) come from u13.ld (u13_lists_in_d, u13_lists_out_d).
#define W(x) mos16((x) - 0x4c000)
#define D(x) mos16((x) - 0x50000)

; ---------------------------------------------------------------- the stub
.section .stub,"ax",@progbits
.global u13_stub
u13_stub:
.rept U13_ENTRIES + U13_BUS_ENTRIES
        jsr common
.endr
.global u13_common
u13_common:                     ; (programs of our SDK know this address: unmap-basic.S)
common:
        php
        sei
        jmpf far_entry
; The stack: the caller's return address (or that of the vector before, minus 1), P, A, X, Y, Z.
; The far jump changed only the lower half of the memory map. The caller's is the KERNAL's current_map ($011C:
; BASIC's map, or the one SYS gave a program, which the ROM keeps there); Z = $0F leaves the upper half as it is.
.global u13_exit
u13_exit:
        lda $011c
        ldx $011d
        ldy #0
        ldz #$0f
        map
        eom
        plz
        ply
        plx
        pla
        plp
        rts
.global u13_crunch
u13_crunch:                     ; two more entries, behind the others, as nothing here may move
        jsr common
.global u13_key
u13_key:
        jsr common

; RUN/STOP and RESTORE: the ROM sets the KERNAL's vectors again and goes through $1100 to BASIC's warm start. Installed for good,
; in what m65fs's printer and mirror leave free of $1E00-$1EA4 (their base page).
.section .restart,"ax",@progbits
.global u13_parked, u13_restart
u13_parked:                     ; $1E18: our stub is parked, a program had bank 5 and BASIC's zero page (unmap-basic.S): all new
        lda #0
        sta $02af               ; SYSTEM_ALLOC5: bank 5 is free
        jmp $2000               ; BASIC's cold start
        .fill 4
u13_restart:                    ; $1E24
        lda u13_stub
        cmp #$20
        bne u13_parked
        jsr common              ; the return address says who it was, as with the others

; ---------------------------------------------------------------- the window page
; Far code by its name (lld: far calls only from .ltext), first in .ltext (entry.S comes first), so in page 0
.section .ltext.0u13win,"ax",@progbits
far_entry:
        sta W(u13_state + ST_A) ; (a store comes first here, no JMP, JSR or RTS)
        stx W(u13_state + ST_X)
        sty W(u13_state + ST_Y)
        stz W(u13_state + ST_Z)
        pla
        sta W(u13_state + ST_P)
        pla                     ; the stub's return address: the entry's last byte
        sec
        sbc #mos16lo(u13_stub + 2)
        tax                     ; 3 * the entry's number
        pla
        jmp (W(dispatch), x)

dispatch:
        .short W(h_open)
        .byte 0
        .short W(h_close)
        .byte 0
        .short W(h_chkin)
        .byte 0
        .short W(h_ckout)
        .byte 0
        .short W(h_clrch)
        .byte 0
        .short W(h_basin)
        .byte 0
        .short W(h_bsout)
        .byte 0
        .short W(h_getin)
        .byte 0
        .short W(h_clall)
        .byte 0
        .short W(h_load)
        .byte 0
        .short W(h_save)
        .byte 0
        .short W(h_talk)
        .byte 0
        .short W(h_listen)
        .byte 0
        .short W(h_talksa)
        .byte 0
        .short W(h_second)
        .byte 0
        .short W(h_acptr)
        .byte 0
        .short W(h_ciout)
        .byte 0
        .short W(h_untalk)
        .byte 0
        .short W(h_unlisten)
        .fill dispatch + 3 * U13_CRUNCH_ENTRY - ., 1, 0
        .short W(h_crunch)
        .byte 0
        .short W(h_key)
        .fill dispatch + U13_RESTART_ENTRY - ., 1, 0
        .short W(h_restart)

; Back to the caller with the registers in u13_state, carry from ST_CARRY, N and Z from A.
ok:
        lda #0
        sta W(u13_state + ST_CARRY)
ret:
        lda W(u13_state + ST_A)
        php
        pla
        and #$82                ; N and Z of A
        sta W(u13_state + ST_TMP)
        lda W(u13_state + ST_P)
        and #$7c                ; the caller's V, D, I
        ora W(u13_state + ST_TMP)
        ora W(u13_state + ST_CARRY)
        pha
        bra push_registers
; An error: A its number
error:
        sta W(u13_state + ST_A)
        lda #1
        sta W(u13_state + ST_CARRY)
        bra ret

; On to the vector that was there before, with everything as it came. Y: 2 * the entry's number.
pass:
        lda W(u13_state + ST_OLD + 1), y
        pha
        lda W(u13_state + ST_OLD), y
        pha
        lda W(u13_state + ST_P)
        pha
push_registers:
        lda W(u13_state + ST_A)
        pha
        lda W(u13_state + ST_X)
        pha
        lda W(u13_state + ST_Y)
        pha
        lda W(u13_state + ST_Z)
        pha
        jmp u13_exit

; RUN/STOP and RESTORE: our vectors again, then BASIC's warm start
h_restart:
        lda #0xd8               ; the ROM's look for more memory has left a 1 at $40000 and $50000: C comes back through it (far returns)
        sta W(__far_start)
        lda #OP_RESTART
        sta W(u13_state + ST_OP)
        jsr call_c
        lda #0x20               ; $2003 - 1
        pha
        lda #0x02
        pha
        lda W(u13_state + ST_P)
        pha
        bra push_registers

; ---------------------------------------------------------------- !NAME ARGUMENTS
; A line in direct mode that begins with ! starts a program (for BASIC alone that is always a syntax error): it gets RUN"NAME",U13:REM ARGUMENTS
; instead, in its input buffer, before it makes tokens. The arguments are where every program finds them after RUN.
BUFFER = $0200
TEXT = $3b                      ; BASIC's pointer: at the first character that isn't a space
h_crunch:
        jsr key_off
        lda TEXT+1
        cmp #mos16hi(BUFFER)
        bne 9f
        ldx $02c7               ; ER, for the program: RUN, which ! becomes, clears it
        lda $02c9               ; EL, high byte: $FF if no program had an error
        cmp #0xff
        bne 1f
        tax
1:      stx W(u13_state + ST_ERROR)
        lda #OP_REMEMBER
        sta W(u13_state + ST_OP)
        jsr call_c
        ldx TEXT
        lda BUFFER, x
        cmp #0x21               ; !
        bne 9f
1:      dex                     ; a line number before it: a line of a program
        bmi 2f
        lda BUFFER, x
        cmp #0x20
        beq 1b
        bra 9f
2:      ldx TEXT
        lda BUFFER+1, x
        beq 9f                  ; no name
        cmp #0x20
        beq 9f
3:      inx                     ; the end of the name
        lda BUFFER, x
        beq 6f
        cmp #0x22               ; "
        beq 9f
        cmp #0x20
        bne 3b
        stx W(u13_state + ST_TMP)
        txa
        tay
4:      iny                     ; the end of the line
        lda BUFFER, y
        bne 4b
        cpy #161 - 12           ; no room
        bcs 9f
5:      lda BUFFER, y           ; the arguments, with their space and the 0
        sta BUFFER+12, y
        cpy W(u13_state + ST_TMP)
        beq 51f
        dey
        bra 5b
51:     ldy #0
52:     lda W(run_arguments), y
        sta BUFFER+3, x
        inx
        iny
        cpy #9
        bne 52b
        bra 7f
6:      cpx #161 - 8
        bcs 9f
        stx W(u13_state + ST_TMP)
        ldy #0
61:     lda W(run_end), y
        sta BUFFER+3, x
        inx
        iny
        cpy #6
        bne 61b
7:      ldx W(u13_state + ST_TMP) ; the name
71:     dex
        cpx TEXT
        beq 8f
        lda BUFFER, x
        sta BUFFER+3, x
        bra 71b
8:      ldy #0
81:     lda W(run_start), y
        sta BUFFER, x
        inx
        iny
        cpy #4
        bne 81b
9:      ldy #2 * U13_ENTRIES    ; ST_CRUNCH_OLD
        jmp pass
run_start:
        .byte 0x52, 0x55, 0x4e, 0x22                         ; RUN"
run_arguments:
        .byte 0x22, 0x2c, 0x55, 0x31, 0x33, 0x3a, 0x52, 0x45, 0x4d ; ",U13:REM
run_end:
        .byte 0x22, 0x2c, 0x55, 0x31, 0x33, 0                ; ",U13

; ---------------------------------------------------------------- TAB
; The editor asks this vector again and again while it waits. TAB (and ALT with cursor up and down: the lines typed before) lets C make the characters that would complete the name; they
; come from here then as if they were typed, so the editor does the rest.
KEY = u13_stub + 3 * U13_KEY_ENTRY
h_key:
        lda W(u13_state + ST_FEED + 1)
        beq 2f
        sta W(1f + 2)
        lda W(u13_state + ST_P) ; carry: from a function key's text
        and #1
        bne 4f
        ldy W(u13_state + ST_FEED)
1:      lda $4000, y            ; (the page, set above)
        bne 5f
        sta W(u13_state + ST_FEED + 1)
2:      lda W(u13_state + ST_A)
        cmp #0xff
        beq 8f
        lda W(u13_state + ST_HELD) ; a key that had to wait: with its SHIFT, CTRL, ALT
        ora W(u13_state + ST_Y)
        sta W(u13_state + ST_Y)
        lda #0
        sta W(u13_state + ST_HELD)
        lda W(u13_state + ST_A)
        ldx #OP_COMPLETE
        cmp #9
        beq 6f
        cmp #0x91               ; cursor up and down with ALT (bit 4)
        beq 7f
        cmp #0x11
        bne 4f
7:      ldx #OP_HISTORY
        lda W(u13_state + ST_Y)
        and #0x10
        beq 4f
        lda $d60f               ; the real cursor-up key: below
        and #2
        bne 8f
6:      lda W(u13_state + ST_P) ; carry: from a function key's text
        and #1
        bne 4f
        txa
        sta W(u13_state + ST_OP)
        jsr call_c
        lda W(u13_state + ST_OP)
        cmp #OP_PASS
        beq 4f
        lda #0xff
        bra 3f
5:      inc W(u13_state + ST_FEED)
        bne 1f
        inc W(u13_state + ST_FEED + 1)
; A key pressed meanwhile: the ROM has taken it from the queue already. Back to the front of the KERNAL's buffer, until all of ours is out
1:      ldy W(u13_state + ST_A)
        cpy #0xff
        beq 3f
        pha
        ldx K_NDX
        beq 2f
1:      lda K_KEYD - 1, x
        sta K_KEYD, x
        dex
        bne 1b
2:      sty K_KEYD
        inc K_NDX
        lda W(u13_state + ST_Y)
        ora W(u13_state + ST_HELD)
        sta W(u13_state + ST_HELD)
        pla
3:      sta W(u13_state + ST_A)
        lda W(u13_state + ST_P) ; carry: not a key that could have a text
        ora #1
        sta W(u13_state + ST_P)
4:      ldy #ST_KEY_OLD - ST_OLD
        jmp pass
; The real cursor-up key with ALT makes no character in PETSCII, and the ROM drops it before it comes here: so we look at the key itself.
8:      lda #0xff               ; (for op_history and pass: no character)
        sta W(u13_state + ST_A)
        lda $d60f
        and #2
        beq 9f
        lda $d611               ; ALT is held
        and #0x10
        beq 9f
        lda W(u13_state + ST_UP)
        bne 4b
        inc W(u13_state + ST_UP)
        ldx #OP_HISTORY
        bra 6b
9:      lda #0
        sta W(u13_state + ST_UP)
        bra 4b

key_ours:                       ; Z: the vector is ours
        lda V_KEY
        cmp #mos16lo(KEY)
        bne 1f
        lda V_KEY+1
        cmp #mos16hi(KEY)
1:      rts
key_on:
        jsr key_ours
        beq 1b
        sec
        lda V_KEY
        sbc #1
        sta W(u13_state + ST_KEY_OLD)
        lda V_KEY+1
        sbc #0
        sta W(u13_state + ST_KEY_OLD + 1)
        lda #mos16lo(KEY)
        sta V_KEY
        lda #mos16hi(KEY)
        sta V_KEY+1
        rts
key_off:
        lda #0
        sta W(u13_state + ST_FEED + 1)
        sta W(u13_state + ST_HELD)
        jsr key_ours
        bne 1b
        clc
        lda W(u13_state + ST_KEY_OLD)
        adc #1
        sta V_KEY
        lda W(u13_state + ST_KEY_OLD + 1)
        adc #0
        sta V_KEY+1
        rts

; C: is the device ours? (fa 13, or 1 with 13 as the default drive)
ours:
        lda K_FA
        cmp #1
        bne 1f
        lda K_DEFAULT_DRIVE
1:      cmp #U13_UNIT
        beq 2f
        clc
        rts
2:      sec
        rts

; A: a logical file number. C and X: its entry in the KERNAL's tables, if it has one.
find_la:
        ldx K_LDTND
1:      dex
        bmi 2f
        cmp K_LAT, x
        bne 1b
        sec
        rts
2:      clc
        rts

; C: does the logical file A belong to us? X: its slot then.
our_file:
        jsr find_la
        bcc 1f
        lda K_FAT, x
        cmp #U13_UNIT
        bne 2f
        lda K_SAT, x
        and #$0f
        tax
        sec
        rts
2:      clc
1:      rts

; C: is the logical file A one of ours on an external drive? X: its slot, Y: its entry in the KERNAL's tables
iec_file:
        jsr find_la
        bcc 3f
        lda K_FAT, x
        cmp #8
        bcc 3f
        txa
        tay
        ldx #U13_ALL_SLOTS - 1
1:      lda W(u13_state + ST_KIND), x
        beq 2f
        lda W(u13_state + ST_LA), x
        cmp K_LAT, y
        beq 4f
2:      dex
        cpx #U13_IEC - 1
        bne 1b
        clc
3:      rts
4:      sec
        rts

; What the KERNAL does with a file's entry Y before it is used: status 0, and LA, FA and SA from the tables. A: FA
iec_use:
        lda #0
        sta K_STATUS
        lda K_LAT, y
        sta K_LA
        lda K_SAT, y
        sta K_SA
        lda K_FAT, y
        sta K_FA
        rts

; Sends what was written to an external drive: a drive takes it, and executes a command, when the output ends
out_end:
        lda W(u13_state + ST_IEC_OUT)
        beq 2f
        lda W(u13_state + ST_POS + U13_IEC_OUT)
        beq 1f
        lda #U13_IEC_OUT
        sta W(u13_state + ST_SLOT)
        lda #OP_FLUSH
        sta W(u13_state + ST_OP)
        jsr call_c
1:      lda #0
        sta W(u13_state + ST_IEC_OUT)
        lda #3
        sta K_DFLTO
2:      rts

slow:                           ; A: the operation
        sta W(u13_state + ST_OP)
        jsr call_c
        jmp ret

h_open:
        jsr out_end
        jsr ours
        bcs 1f
        ldx #OP_IEC_OPEN
        ldy #2 * 0
        jmp maybe_iec
1:      lda #OP_OPEN
        bra slow

h_close:
        jsr out_end
        lda W(u13_state + ST_A)
        jsr our_file
        bcs 1f
        lda W(u13_state + ST_A)
        jsr iec_file
        bcs 2f
        ldy #2 * 1
        jmp pass
2:      stx W(u13_state + ST_SLOT)
        lda #OP_IEC_CLOSE
        jmp slow
1:      stx W(u13_state + ST_SLOT)
        lda #OP_CLOSE
        bra slow

h_chkin:
        lda W(u13_state + ST_X)
        jsr our_file
        bcs 1f
        lda #0
        sta W(u13_state + ST_IEC_IN)
        lda W(u13_state + ST_X)
        jsr iec_file
        bcs 3f
        ldy #2 * 2
        jmp pass
3:      jsr iec_use
        lda W(u13_state + ST_KIND), x
        cmp #KIND_ABSENT
        beq 4f
        lda K_FA
        sta K_DFLTN
        stx W(u13_state + ST_CUR_IN)
        inc W(u13_state + ST_IEC_IN)
        jmp ok
4:      lda #5                  ; device not present
        jmp error
1:      lda W(u13_state + ST_KIND), x
        and #KIND_READ
        bne 2f
        lda #6                  ; not input file
        jmp error
2:      stx W(u13_state + ST_CUR_IN)
        lda #U13_UNIT
        sta K_DFLTN
        jmp ok

h_ckout:
        jsr out_end
        lda W(u13_state + ST_X)
        jsr our_file
        bcs 1f
        lda W(u13_state + ST_X)
        jsr iec_file
        bcs 5f
        ldy #2 * 3
        jmp pass
5:      jsr iec_use
        lda W(u13_state + ST_KIND), x
        cmp #KIND_ABSENT
        beq 6f
        stx W(u13_state + ST_IEC_OUT)
        lda #U13_IEC_OUT
        sta W(u13_state + ST_CUR_OUT)
        lda K_FA
        sta K_DFLTO
        jmp ok
6:      lda #5                  ; device not present
        jmp error
1:      cpx #15
        bne 3f
        ldx #U13_COMMAND
3:      lda W(u13_state + ST_KIND), x
        and #KIND_WRITE
        bne 2f
        lda #7                  ; not output file
        jmp error
2:      stx W(u13_state + ST_CUR_OUT)
        lda #U13_UNIT
        sta K_DFLTO
        jmp ok

h_clrch:
        jsr out_end
        lda W(u13_state + ST_IEC_IN)
        beq 3f
        lda #0
        sta W(u13_state + ST_IEC_IN)
        sta K_DFLTN
3:      lda K_DFLTN
        cmp #U13_UNIT
        bne 1f
        lda #0
        sta K_DFLTN
1:      lda K_DFLTO
        cmp #U13_UNIT
        bne 2f
        lda #3
        sta K_DFLTO
        lda W(u13_state + ST_CUR_OUT)
        cmp #U13_COMMAND
        bne 2f
        jsr command_end
2:      ldy #2 * 4
        jmp pass

h_getin:
        lda K_DFLTN
        cmp #U13_UNIT
        beq read
        ldy #2 * 7
        bra maybe_iec_read

h_basin:
        lda K_DFLTN
        cmp #U13_UNIT
        beq read
        cmp #0                  ; the keyboard, in direct mode: TAB completes names
        bne 2f
        bit K_RUNMOD
        bmi 2f
        jsr key_on
2:      ldy #2 * 5
maybe_iec_read:
        lda W(u13_state + ST_IEC_IN)
        bne 1f
        jmp pass
1:      lda K_STATUS            ; as the KERNAL: after an end or an error only RETURNs
        beq read
        lda #13
        sta W(u13_state + ST_A)
        jmp ok
read:
        ldx W(u13_state + ST_CUR_IN)
1:      lda W(u13_state + ST_POS), x
        cmp W(u13_state + ST_LEN), x
        bcs 3f
        tay
        lda W(u13_state + ST_PAGE), x
        sta W(2f + 2)
2:      lda $4000, y            ; (the buffer's page, set above)
        sta W(u13_state + ST_A)
        iny
        tya
        sta W(u13_state + ST_POS), x
        cmp W(u13_state + ST_LEN), x
        bcc 5f
        lda W(u13_state + ST_EOF), x
        beq 5f
        lda K_STATUS
        ora #$40                ; the last byte: EOI
        sta K_STATUS
5:      jmp ok
3:      cpx #15                 ; the status channel: read again (the new status, or 00, OK)
        beq 6f
        cpx #U13_IEC            ; an external drive: it knows if there is more
        bcs 6f
        lda W(u13_state + ST_EOF), x
        bne 4f
6:
        stx W(u13_state + ST_SLOT)
        lda #OP_FILL
        sta W(u13_state + ST_OP)
        jsr call_c
        ldx W(u13_state + ST_SLOT)
        bra 1b
4:      ldy #0                  ; behind the end: EOI and time-out, and a zero byte, then RETURNs, as the KERNAL with a drive
        lda K_STATUS
        beq 7f
        ldy #13
7:      ora #$42
        sta K_STATUS
        tya
        sta W(u13_state + ST_A)
        jmp ok

h_bsout:
        lda K_DFLTO
        cmp #U13_UNIT
        beq 1f
        lda W(u13_state + ST_IEC_OUT)
        bne 1f
        ldy #2 * 6
        jmp pass
1:
write:
        ldx W(u13_state + ST_CUR_OUT)
        lda W(u13_state + ST_PAGE), x
        beq 4f
        sta W(2f + 2)
        ldy W(u13_state + ST_POS), x
        lda W(u13_state + ST_A)
2:      sta $4000, y            ; (the buffer's page, set above)
        iny
        tya
        sta W(u13_state + ST_POS), x
        cpx #U13_COMMAND
        bne 3f
        lda W(u13_state + ST_A)
        cmp #13
        beq 5f
3:      cpy #U13_FILL
        bcc 4f
5:      stx W(u13_state + ST_SLOT)
        lda #OP_FLUSH
        sta W(u13_state + ST_OP)
        jsr call_c
4:      jmp ok

h_clall:
        jsr out_end
        lda W(u13_state + ST_IEC_IN)
        beq 3f
        lda #0
        sta W(u13_state + ST_IEC_IN)
        sta K_DFLTN
3:      ldx K_LDTND
1:      dex
        bmi 2f
        lda K_FAT, x
        cmp #U13_UNIT
        bne 1b
        lda #OP_CLALL
        sta W(u13_state + ST_OP)
        jsr call_c
2:      ldy #2 * 8
        jmp pass

h_load:
        jsr out_end
        jsr ours
        bcs 1f
        ldx #OP_IEC_LOAD
        ldy #2 * 9
        bra maybe_iec
1:      lda #OP_LOAD
        jmp slow

h_save:
        jsr out_end
        jsr ours
        bcs 1f
        ldx #OP_IEC_SAVE
        ldy #2 * 10
        bra maybe_iec
1:      lda #OP_SAVE
        jmp slow

; A command without a RETURN: a drive executes it when the output ends
command_end:
        lda W(u13_state + ST_POS + U13_COMMAND)
        beq 1f
        lda #U13_COMMAND
        sta W(u13_state + ST_SLOT)
        lda #OP_FLUSH
        sta W(u13_state + ST_OP)
        jsr call_c
1:      rts

; ---------------------------------------------------------------- the bus calls with unit 13
; TALK, LISTEN (A: the unit). For another unit they go on, and the other six vectors aren't ours.
h_talk:
        ldy #2 * 11
        bra 1f
h_listen:
        ldy #2 * 12
1:      lda W(u13_state + ST_A)
        cmp #U13_UNIT
        beq 2f
        phy
        jsr bus_off
        ply
        jmp pass
2:      lda #BUS_NOTHING
        sta W(u13_state + ST_BUS_MODE)
        lda W(u13_state + ST_BUS_ON)
        bne 4f
        inc W(u13_state + ST_BUS_ON)
        ldx #2 * U13_BUS_ENTRIES - 1
3:      lda V_BUS, x
        sta W(u13_state + ST_BUS_OLD), x
        lda W(bus_vectors), x
        sta V_BUS, x
        dex
        bpl 3b
4:      jmp ok

bus_off:
        lda W(u13_state + ST_BUS_ON)
        beq 2f
        lda #0
        sta W(u13_state + ST_BUS_ON)
        ldx #2 * U13_BUS_ENTRIES - 1
1:      lda W(u13_state + ST_BUS_OLD), x
        sta V_BUS, x
        dex
        bpl 1b
2:      rts

bus_vectors:
.irp n, 13, 14, 15, 16, 17, 18
        .short mos16(u13_stub + 3 * \n)
.endr

h_talksa:
        lda #OP_BUS_TALK
        bra 1f
h_second:
        lda #OP_BUS_LISTEN
1:      ldx W(u13_state + ST_A)
        stx W(u13_state + ST_SLOT)
        sta W(u13_state + ST_OP)
        jsr call_c
        jmp ok

h_acptr:
        jmp read

h_ciout:
        lda W(u13_state + ST_BUS_MODE)
        beq 1f
        jmp write
1:      jmp ok

h_unlisten:
        lda W(u13_state + ST_BUS_MODE)
        beq h_untalk
        lda #OP_BUS_END
        sta W(u13_state + ST_OP)
        jsr call_c
        lda #BUS_NOTHING
        sta W(u13_state + ST_BUS_MODE)
h_untalk:
        jsr bus_off
        jmp ok

; Another unit's OPEN, LOAD or SAVE. X: the operation for C; Y: 2 * the entry's number, for pass
maybe_iec:
        lda K_FA
        cmp #8                  ; (1 is the default drive)
        bcs 1f
        cmp #1
        bne 2f
1:      stx W(u13_state + ST_OP)
        phy
        jsr call_c
        ply
        lda W(u13_state + ST_OP)
        cmp #OP_PASS
        beq 2f
        jmp ret
2:      jmp pass

; ---------------------------------------------------------------- C
; With the DMA: the zero page and $1600-$1EA4 to bank 5, the near part to $1600; afterwards the near data back
; into its image, the zero page and $1600-$1EA4 back.
.macro dma list:req
        lda #5
        sta $d702
        lda #0
        sta $d704
        lda #mos16hi(\list)
        sta $d701
        lda #mos16lo(\list)
        sta $d705
.endm

call_c:
        dma u13_lists_in_d
        lda V_NMI               ; RESTORE has to wait: BASIC's memory isn't in its place
        pha
        lda V_NMI+1
        pha
        lda #mos16lo(ignore_nmi)
        sta V_NMI
        lda #mos16hi(ignore_nmi)
        sta V_NMI+1
        lda #mos16lo(__stack)
        sta __rc0
        lda #mos16hi(__stack)
        sta __rc1
        jsr 1f
        pla
        sta V_NMI+1
        pla
        sta V_NMI
        dma u13_lists_out_d
        rts
1:      phwf __far_returns
        jmpf u13_c

.section .text.ignore_nmi,"ax",@progbits
ignore_nmi:                     ; what the KERNAL has put on the stack
        pla
        tab
        plz
        ply
        plx
        pla
        rti
.section .ltext.0u13win,"ax",@progbits

; A copy job (F018B), chained to the next one if chain is 4. Far addresses are in the window page, bank 5.
.macro job chain:req, size:req, from:req, from_bank:req, to:req, to_bank:req
        .byte $0b, $80, 0, $81, 0, 0
        .byte \chain
        .short \size, \from
        .byte \from_bank
        .short \to
        .byte \to_bank, 0
        .short 0
.endm
.global lists_in, lists_out
lists_in:
        job 4, U13_KERNAL_ZP - 2, 2, 0, D(u13_zp + 2), 5
        job 4, U13_NEAR_SIZE, U13_NEAR, 0, D(u13_save_s), 5
        job 4, u13_near_used, D(u13_near_image), 5, U13_NEAR, 0
        job 0, ST_SIZE, D(u13_state), 5, u13_s, 0
lists_out:
        job 4, u13_wb_size, u13_wb_start, 0, u13_wb_to, 5
        job 4, U13_KERNAL_ZP - 2, D(u13_zp + 2), 5, 2, 0
        job 4, ST_SIZE, u13_s, 0, D(u13_state), 5
        job 0, U13_NEAR_SIZE, D(u13_save_s), 5, U13_NEAR, 0

; ---------------------------------------------------------------- data
; In the window page: u13_state and u13_buffers are at its end, which u13.ld reserves.

; Anywhere far, for the DMA and C
.section .lbss.u13,"aw",@nobits
.global u13_zp, u13_save_s
u13_zp:
        .zero U13_KERNAL_ZP
u13_save_s:
        .zero U13_NEAR_SIZE

; The far-return table of the driver's four pages ($50000-$5FFFF), as far-code.inc makes it
.section .text.__far_returns,"axR",@progbits
.global __far_returns
.type __far_returns, @object
__far_returns:
        jmpf __far_start
        jmpf __far_start + 0x4000
        jmpf __far_start + 0x8000
        jmpf __far_start + 0xc000
.size __far_returns, . - __far_returns    ; lld counts the pages by it
