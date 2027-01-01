#!/bin/bash
# SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
# SPDX-License-Identifier: GPL-3.0-only
# build.sh [OUT.prg]: M65WEDGE.PRG. Without OUT: build/apps/m65wedge/m65wedge.prg.
# First the driver (driver.elf: entry.S, driver.c, fat32.c, sd.c with u13.ld, everything far), then its pieces as
# blobs in the installer (install.c), a normal program.
# LLVM: the toolchain (build/llvm32). Profile files (scripts/pgo/flags.sh): m65wedge.prof, order*.txt here.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); root=$here/../..
LLVM=${LLVM:-$root/build/llvm32}; out=${1:-$root/build/apps/m65wedge/m65wedge.prg}
build=$(dirname "$(realpath -m "$out")")/m65wedge-parts; mkdir -p "$build"
sdk=$root/llvm-mos-sdk/mos-platform/mega65
# -mos-library-call-registers=0: 188 bytes smaller, and each byte counts here (listing_read; all other programs are smaller with it)
# -mos-ipra-limit=0: callers know which registers change, but each function saves its own: 336 bytes smaller than without, else 1,100 larger
source "$root/scripts/pgo/flags.sh"; pgo_flags "$here" m65wedge

"$LLVM/bin/mos32-mega65-clang" -Os "${pgo_cflags[@]}" -DFAT32_NO_ATTIC -DIEC_NO_ROM -I"$sdk" -I"$here" -nostartfiles -T "$here/u13.ld" \
  "${pgo_ldflags[@]}" -Wl,--defsym=__copy_cross=__copy_bytes -Wl,-mllvm,-mos-near-size=0 -Wl,-mllvm,-mos-near-code=0 -Wl,-mllvm,-mos-zp-globals=0 -Wl,-mllvm,-mos-outline-near=128 -Wl,-mllvm,-mos-library-call-registers=0 -Wl,-mllvm,-mos-ipra-limit=0 \
  -I"$root/llvm-mos-sdk/mos-platform/common/asminc" "$here/entry.S" "$here/small.S" "$here/save-small.S" "$here/driver.c" "$sdk/fat32.c" "$sdk/sd.c" "$sdk/posix/iec.c" -o "$build/driver.elf"

elf=$build/driver.elf
sym() { "$LLVM/bin/llvm-nm" "$elf" | awk -v s="$1" '$3 == s { print "0x" $1 }'; }
copy="$LLVM/bin/llvm-objcopy"
$copy -O binary --only-section=.stub "$elf" "$build/stub.bin"
$copy -O binary --only-section=.restart "$elf" "$build/restart.bin"
$copy -O binary --only-section=.text --only-section=.rodata --only-section=.data "$elf" "$build/near.bin"
$copy -O binary --only-section=.ltext --only-section=.ldata "$elf" "$build/far.bin"
# The near part must start at $1200 and the far part at $50000, as the binaries do
[ "$(sym u13_stub)" = 0x00001ea5 ] || { echo "the stub isn't at \$1EA5"; exit 1; }
section() { "$LLVM/bin/llvm-objdump" -h "$elf" | awk -v s="$1" '$2 == s { print $4 }'; }
near_start=$(section .text)
[ "$near_start" = 00001200 ] || { echo "the near part starts at $near_start, not \$1200"; exit 1; }
[ "$(sym __far_start)" = 0x00050000 ] && [ "$(section .ltext)" = 00050000 ] ||
  { echo "the far part doesn't start at \$50000"; exit 1; }

"$root/scripts/lzpack.py" "$build/far.bin" "$build/far.lz"
cat > "$build/blobs.S" <<EOF
.section .rodata.blobs,"a",@progbits
.global stub_bin, stub_end, restart_bin, restart_end, near_bin, near_end, far_bin, far_end
stub_bin: .incbin "$build/stub.bin"
stub_end:
restart_bin: .incbin "$build/restart.bin"
restart_end:
near_bin: .incbin "$build/near.bin"
near_end:
far_bin: .incbin "$build/far.lz"
far_end:
EOF
# -mos-near-code, and main's section in install.c: no far code in the installer, else the window for it cuts its memory in two and the pieces don't fit
"$LLVM/bin/mos32-mega65-clang" -Os -I"$here" -DU13_STUB_ADDR="$(sym u13_stub)" -DU13_STATE_ADDR="$(sym u13_state)" \
  -DU13_IMAGE_ADDR="$(sym u13_near_image)" -DU13_FAR_ADDR=0x50000 -DU13_BSS_ADDR="$(sym __u13bss_start)" \
  -DU13_BSS_SIZE="$(sym __u13bss_size)" -DU13_LBSS_ADDR="$(sym __lbss_start)" -DU13_LBSS_SIZE="$(sym __lbss_size)" \
  -DU13_ALLOC5=0xff -DU13_PATH_ADDR="$(sym path_list)" \
  -Wl,-mllvm,-mos-near-code=30000 -Wl,--defsym=__min_stack_size=512 "$here/install.c" "$build/blobs.S" -o "$out"
printf "stub %d, near %d (of %d), far %d bytes, far data to \$%s\n" "$(stat -c %s "$build/stub.bin")" \
  "$(stat -c %s "$build/near.bin")" $((0xca5)) "$(stat -c %s "$build/far.bin")" "$(sym __far_end | sed 's/0x0*//')"
# The short way to it, for the card's root: goes to /MEGA65/BIN, makes 13 the default unit, starts the installer (which goes back to the root)
petcat -w65 -o "$(dirname "$out")/use13.prg" -- "$here/use13.bas"
# The same on F14: HYPPO attaches MEGA65.D81 from the card's root, BASIC starts its AUTOBOOT.C65, which defines the key (needs m65fs)
parts=$(dirname "$out"); petcat -w65 -o "$parts/autoboot.prg" -- "$here/autoboot.bas"
if command -v m65.touch > /dev/null; then
  rm -f "$parts/mega65.d81"; m65.touch -n m65wedge -i u1 "$parts/mega65.d81"
  m65.cp "$parts/autoboot.prg" "$parts/mega65.d81:/autoboot.c65_p"
fi
ls -l "$out"
