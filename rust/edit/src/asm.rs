// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! The parts of a line of assembler: 6502 to 45GS02, as ACME, Kick Assembler, ca65, 64tass and our clang write it

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Instruction,
    Directive,
    Label,
    Number,
    Text,
    Remark,
}

// In groups of three letters, and what can follow them. With the 6502's undocumented ones and our assembler's long branches (LBNE).
const WORDS: &str = "adcq alr anc and andq ane arr asl aslq asr asrq asw aug bcc bcs beq bit bitq bmi bne bpl bra brk bsr bvc bvs clc cld cle cli clv cmp cmpq cpx cpy cpz \
dcp dea dec deq dew dex dey dez eom eor eorq ina inc inq inw inx iny inz isc jmp jmpf jsr jsrf las lax lbcc lbcs lbeq lbmi lbne lbpl lbra lbvc lbvs lda ldq ldx ldy ldz lsr lsrq map neg nop \
ora orq pha php phw phwf phx phy phz pla plp plx ply plz rla rol rolq ror rorq row rra rti rtn rts rtsf sax sbc sbcq sbx sec sed see sei sha shx shy slo sre sta stq stx sty stz \
tab tas tax tay taz tba trb tsb tsx tsy txa txs tya tys tza adc";

fn is_instruction(word: &[u8]) -> bool {
    // BBR0 to SMB7
    if let [a, b, c, rest @ ..] = word
        && [b"bbr", b"bbs", b"rmb", b"smb"].iter().any(|w| w.eq_ignore_ascii_case(&[*a, *b, *c]))
    {
        return matches!(rest, [] | [b'0'..=b'7']);
    }
    (3..=4).contains(&word.len()) && WORDS.split(' ').any(|w| w.as_bytes().eq_ignore_ascii_case(word))
}

fn in_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'@'
}

/// Calls `found` with each part: from, to. `inside`: the line starts in a comment /* */. Returns whether the next one does.
#[inline(never)] // once in the program, 5 KB
pub fn parts(line: &[u8], mut inside: bool, found: &mut dyn FnMut(usize, usize, Part)) -> bool {
    let run = |from: usize, is: &dyn Fn(u8) -> bool| from + line[from..].iter().take_while(|c| is(**c)).count();
    let mut i = 0;
    let mut first = true; // nothing but spaces before
    let mut done = false; // this statement has its instruction: what follows are names, also one like MAP
    while i < line.len() {
        let from = i;
        let next = line.get(i + 1).copied().unwrap_or(0);
        if inside || line[i..].starts_with(b"/*") {
            let start = if inside { i } else { i + 2 };
            let end = line[start..].windows(2).position(|w| w == b"*/");
            i = end.map_or(line.len(), |n| start + n + 2);
            inside = end.is_none();
            found(from, i, Part::Remark);
            continue;
        }
        match line[i] {
            b' ' | b'\t' => {
                i += 1;
                continue;
            }
            b';' => {
                found(i, line.len(), Part::Remark);
                return false;
            }
            b'/' if next == b'/' => {
                found(i, line.len(), Part::Remark);
                return false;
            }
            b'"' => {
                i += 1;
                while i < line.len() && line[i] != b'"' {
                    // \" doesn't end it, but only if another one does: "\" is a whole string for some assemblers
                    i += if line[i..].starts_with(b"\\\"") && line[i + 2..].contains(&b'"') { 2 } else { 1 };
                }
                i = (i + 1).min(line.len());
                found(from, i, Part::Text);
            }
            b'\'' if next != 0 => {
                i += if line.get(i + 2) == Some(&b'\'') { 3 } else { 2 };
                found(from, i, Part::Text);
            }
            b'$' if next.is_ascii_hexdigit() => {
                i = run(i + 1, &|c| c.is_ascii_hexdigit());
                found(from, i, Part::Number);
            }
            b'%' if matches!(next, b'0' | b'1') => {
                i = run(i + 1, &|c| matches!(c, b'0' | b'1'));
                found(from, i, Part::Number);
            }
            b'0'..=b'9' => {
                i = run(i, &|c| c.is_ascii_alphanumeric()); // also 0x1f and 1b
                found(from, i, Part::Number);
            }
            c @ (b'.' | b'!' | b'#') if next.is_ascii_alphabetic() || next == b'_' => {
                i = run(i + 1, &in_word);
                // #IMPORT at the start; LDA #NAME is a value. .LOOP: is a label, ACME's
                if line.get(i) == Some(&b':') {
                    found(from, i, Part::Label);
                } else if c != b'#' || first {
                    found(from, i, Part::Directive);
                    done = true;
                }
            }
            c if in_word(c) => {
                i = run(i, &in_word);
                let colon = line.get(i) == Some(&b':');
                if !done && !colon && is_instruction(&line[from..i]) {
                    found(from, i, Part::Instruction);
                    done = true;
                } else if first && (from == 0 || colon) {
                    found(from, i, Part::Label);
                }
            }
            c => {
                done &= !matches!(c, b':' | b'{' | b'}'); // a new statement
                i += 1;
                if c == b':' {
                    continue; // behind a label
                }
            }
        }
        first = false;
    }
    inside
}
