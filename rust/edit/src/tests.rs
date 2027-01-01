// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
use crate::asm::{Part, parts};
use crate::basic::{BASIC_65, BASIC_2, Class, Words, error_name, list, statement_at};
use crate::code::{Language, language, parts as code_parts};
use crate::file::{Listing, change_kind, kind_of_name, load, run_line, save};
use crate::petscii::{Kind, convert, look, typed};
use crate::session::{Reader, Writer};
use crate::text::Text;

fn lines(t: &str) -> Vec<Vec<u8>> {
    t.split('\n').map(|l| l.into()).collect()
}

#[test]
fn basic_there_and_back() {
    let words = Words::new(BASIC_65);
    let text = "10 print \"{clr}Hello {rvon}{$01}\";log10(5):rem Total {clr}\n20 data for,\"a:b\":gotox\n30 foreground 3:if a<>1 then dir\n40 print~*2,a$+\"_\"";
    let file = words.tokenize(&lines(text)).unwrap();
    let (back, _, rest) = list(&file).unwrap();
    assert_eq!((back, rest), (lines(text), 0));
    // FOREGROUND is one word, not FOR; DATA's FOR stays text
    assert!(file.windows(2).any(|w| w == [0xfe, 0x39]) && file.windows(3).any(|w| w == b"FOR"));
    // ? is PRINT
    assert_eq!(words.tokenize(&lines("10 ?a")).unwrap(), words.tokenize(&lines("10 PRINTA")).unwrap());
}

#[test]
fn every_byte_in_a_string() {
    for address in [BASIC_65, BASIC_2] {
        let mut file = Vec::from(address.to_le_bytes());
        let code: Vec<u8> = [b'"'].into_iter().chain((1..=255).filter(|&b| b != b'"')).collect();
        let next = address as usize + 4 + code.len() + 1;
        file.extend([next as u8, (next >> 8) as u8, 10, 0]);
        file.extend(&code);
        file.extend([0, 0, 0]);
        let (text, words, _) = list(&file).unwrap();
        assert_eq!(words.tokenize(&text).unwrap(), file);
    }
}

#[test]
fn every_token() {
    // Without a string: tokens, prefixes and what isn't one
    for (address, codes) in [(BASIC_65, 0x80u8..=0xfd), (BASIC_2, 0x80..=0xca)] {
        for b in codes.filter(|b| *b != 0xce || address == BASIC_2) {
            let next = address as usize + 6;
            let file = [&address.to_le_bytes()[..], &[next as u8, (next >> 8) as u8, 10, 0, b, 0, 0, 0]].concat();
            let (text, words, _) = list(&file).unwrap();
            assert_eq!(words.tokenize(&text).unwrap(), file, "{b:x} {:?}", String::from_utf8_lossy(&text[0]));
        }
    }
}

#[test]
fn basic_errors() {
    let words = Words::new(BASIC_65);
    let e = |t: &str| words.tokenize(&lines(t)).unwrap_err();
    assert_eq!(e("10 print\n\nprint").0, 2);
    assert_eq!(e("10 print\n10 print").1, "10 comes after 10");
    assert_eq!(e("64000 end").0, 0);
    assert_eq!(e("10 print \"{nix}\"").1, "{nix} isn't a control code");
    assert!(list(b"\x01\x20\x05").is_err() && list(b"MZ").is_err());
    assert_eq!(list(b"\x01\x20\0\0code").unwrap().2, 4);
}

#[test]
fn colors() {
    let words = Words::new(BASIC_65);
    let mut all = vec![];
    let line = b"10 print\"a\"+$d020:rem print 5";
    words.parts(line, |from, to, class| {
        if class != Class::Plain {
            all.push((String::from_utf8_lossy(&line[from..to]).into_owned(), class));
        }
    });
    let expected = [("10", Class::Number), ("print", Class::Word), ("\"a\"", Class::Text), ("$d020", Class::Number), ("rem print 5", Class::Remark)];
    assert_eq!(all, expected.map(|(t, c)| (t.to_string(), c)));
    words.parts(b"10 print\"open", |from, to, _| assert!(from <= to));
}

#[test]
fn files_stay_as_they_are() {
    let words = Words::new(BASIC_65);
    for (name, file, kind) in [
        ("a.txt", &b"one\ntwo\n"[..], Kind::Ascii),
        ("a.txt", b"one\r\ntwo\r\n\tthree\r\n", Kind::Ascii),
        ("a.txt", b"one\r\ntwo\nthree \xc3\xa4\r", Kind::Ascii),
        ("a.seq", b"ONE\rTWO\r\x93\x05\xc1\xff\r", Kind::Petscii),
        ("a", b"ONE\r", Kind::Petscii),
        ("a.txt", b"", Kind::Ascii),
        ("a.seq", b"", Kind::Petscii),
    ] {
        let l = load(file, name).unwrap();
        assert_eq!(l.kind, kind);
        assert_eq!(save(&l.lines, l.kind, l.crlf, &words, Listing::No).unwrap(), file);
    }
}

#[test]
fn characters() {
    assert_eq!(look(0x41, Kind::Petscii, false), (b'a', false));
    assert_eq!(look(0x41, Kind::Petscii, true), (b'A', false));
    assert_eq!(look(0xc1, Kind::Petscii, true), (0xc1, false));
    assert_eq!(look(0x93, Kind::Petscii, false), (b'S', true));
    // What is typed looks like the key, in all kinds
    for kind in [Kind::Ascii, Kind::Petscii, Kind::Basic] {
        for c in (0x20..0x7f).filter(|c| !b"_|~{}`".contains(c)) {
            assert_eq!(look(typed(c, kind).unwrap(), kind, false), (c, false));
        }
    }
    for b in 0..=255 {
        assert!(look(b, Kind::Petscii, true).0 >= 0x20 || b == b'_' || b == 0x7f + 0x60);
    }
    let text = lines("Hello_World | x");
    assert_eq!(change_kind(&change_kind(&text, Kind::Ascii, Kind::Petscii), Kind::Petscii, Kind::Ascii), text);
    assert_eq!(convert(b'\t', Kind::Ascii, Kind::Basic), b' ');
}

#[test]
fn undo_and_redo() {
    let mut t = Text::new(lines("one\ntwo\nthree"), b'\n');
    assert!(!t.is_changed());
    let mut at = (1, 3);
    for c in b"ab" {
        at = t.replace(at, at, &[*c], at);
    }
    assert_eq!(t.lines[1], b"twoab");
    assert_eq!(t.replace((0, 1), (2, 2), b"X\nY", (2, 2)), (1, 1));
    assert_eq!(t.lines, lines("oX\nYree"));
    assert_eq!(t.undo(), Some((2, 2)));
    assert_eq!(t.undo(), Some((1, 3))); // both letters
    assert_eq!((t.lines.clone(), t.is_changed()), (lines("one\ntwo\nthree"), false));
    assert_eq!((t.undo(), t.redo(), t.redo()), (None, Some((1, 5)), Some((1, 1))));
    assert_eq!(t.lines, lines("oX\nYree"));
    t.begin();
    t.replace((0, 0), (0, 1), b"", (0, 0));
    t.replace((1, 0), (1, 1), b"", (0, 0));
    t.finish();
    t.undo();
    assert_eq!(t.lines, lines("oX\nYree"));
}

#[test]
fn random_changes() {
    let mut x = 1u32;
    let mut random = |n: usize| {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        (x >> 8) as usize % n
    };
    let start = lines("one\n\ntwo three\nfour");
    let mut t = Text::new(start.clone(), b'\n');
    let mut states = vec![start];
    for _ in 0..300 {
        let mut p = [(); 2].map(|_| t.limit((random(t.lines.len()), random(12))));
        p.sort();
        let new = [&b""[..], b"xy", b"\n", b"a\n\nb"][random(4)];
        if p[0] == p[1] && new.is_empty() {
            continue;
        }
        let part = t.copy(p[0], p[1]);
        let end = t.replace(p[0], p[1], new, p[0]);
        assert_eq!(t.copy(p[0], end), new);
        assert!(part.len() < 9999);
        states.push(t.lines.clone());
    }
    for s in states.iter().rev().skip(1) {
        t.undo().unwrap();
        assert_eq!(&t.lines, s);
    }
    for s in states.iter().skip(1) {
        t.redo().unwrap();
        assert_eq!(&t.lines, s);
    }
}

#[test]
fn search() {
    let t = Text::new(lines("One two\nthree one"), b'\n');
    assert_eq!(t.find(b"one", (0, 0), true, Kind::Ascii), Some((0, 0)));
    assert_eq!(t.find(b"one", (0, 1), true, Kind::Ascii), Some((1, 6)));
    assert_eq!(t.find(b"one", (0, 0), false, Kind::Ascii), Some((1, 6)));
    assert_eq!(t.find(b"One", (1, 7), false, Kind::Ascii), Some((0, 0)));
    assert_eq!(t.find(b"four", (0, 0), true, Kind::Ascii), None);
}

#[test]
fn renumber() {
    let words = Words::new(BASIC_65);
    let text = lines("5 goto 7:rem goto 5\n\n7 on x gosub 5, 7 ,100:print\"goto 5\":data goto 5,\"a:goto 5\":go to 5\n100 if a=5 then 7:else 100\n\
101 trap 5:restore 7:resume 100:run 5:run\"5\",8:trap\n102 collision (1,(5)),100:a=5:gotox=7:collision 1:b=c,7");
    let new = lines("1000 goto 1005:rem goto 5\n\n1005 on x gosub 1000, 1005 ,1010:print\"goto 5\":data goto 5,\"a:goto 5\":go to 1000\n1010 if a=5 then 1005:else 1010\n\
1015 trap 1000:restore 1005:resume 1010:run 1000:run\"5\",8:trap\n1020 collision (1,(5)),1010:a=5:gotox=7:collision 1:b=c,7");
    assert_eq!(words.renumber(&text, 0, text.len(), 1000, 5).unwrap(), new);
    assert_eq!(words.renumber(&new, 0, new.len(), 1000, 5).unwrap(), new);
    // Some lines, and the jumps to them everywhere
    let part = lines("10 goto 30\n20 goto 20\n30 goto 20\n40 goto 40");
    assert_eq!(words.renumber(&part, 1, 3, 15, 3).unwrap(), lines("10 goto 18\n15 goto 15\n18 goto 15\n40 goto 40"));
    for (from, to, first, step, n) in [(1, 3, 30, 10, 3), (1, 3, 10, 1, 1), (0, 4, 63980, 10, 2), (3, 4, 30, 1, 3)] {
        assert_eq!(words.renumber(&part, from, to, first, step).unwrap_err().0, n);
    }
    assert_eq!(words.renumber(&lines("10 goto 15\n20 end"), 0, 2, 10, 10).unwrap_err(), (0, "There is no line 15".into()));
    assert_eq!(words.renumber(&lines("20 end\n10 end"), 0, 2, 10, 10).unwrap_err().0, 1);
}

/// EDIT_FILES="A.PRG B.PRG" cargo test real -- --ignored --nocapture: prints their text; saved again they are the same
#[test]
#[ignore]
fn real_programs() {
    for name in std::env::var("EDIT_FILES").unwrap_or_default().split(' ') {
        let file = std::fs::read(name).unwrap();
        let l = match load(&file, name) {
            Ok(l) => l,
            Err(e) => {
                println!("== {name}: {e}");
                continue;
            }
        };
        let words = l.words.unwrap();
        let same = match words.tokenize(&l.lines) {
            Ok(new) if file.starts_with(&new) => "the same".to_string(),
            // The links in a file can be old ones: BASIC makes them again
            Ok(new) => format!("{} bytes differ of {}", new.iter().zip(&file).filter(|(a, b)| a != b).count() + new.len().abs_diff(file.len()), file.len()),
            Err((n, e)) => format!("line {n}: {e}"),
        };
        println!("== {name}: {same}, and {} bytes behind it", l.rest);
        std::fs::write(format!("{}.edit", std::path::Path::new(name).file_name().unwrap().display()), l.lines.join(&b"\n"[..])).unwrap();
    }
}

fn asm_parts(line: &str, inside: bool) -> (String, bool) {
    let (s, next) = shown_parts(Language::Asm, line, inside as u8);
    assert_eq!(parts(line.as_bytes(), inside, &mut |_, _, _| {}), next != 0);
    (s, next != 0)
}

fn shown_parts(language: Language, line: &str, state: u8) -> (String, u8) {
    let mut out = vec![b' '; line.len()];
    let next = code_parts(language, line.as_bytes(), state, &mut |from, to, p| {
        out[from..to].fill(match p {
            Part::Instruction => b'i',
            Part::Directive => b'd',
            Part::Label => b'l',
            Part::Number => b'n',
            Part::Text => b't',
            Part::Remark => b'r',
        })
    });
    (String::from_utf8(out).unwrap().trim_end().into(), next)
}

#[test]
fn assembler() {
    for (line, want) in [
        ("start:  lda #%00000001 ; a", "lllll   iii  nnnnnnnnn rrr"),
        ("loop ADCQ ($fb),z // b", "llll iiii  nnn    rrrr"),
        ("        bbr7 $12, start", "        iiii nnn"),
        ("        jsr map", "        iii"),
        ("  lda #inc", "  iii"),
        ("  lda #1: sta $d020", "  iii  n  iii nnnnn"),
        ("name:   .byte \"A;\\\"B\", 0, 'x'", "llll    ddddd ttttttt  n  ttt"),
        ("  !text \"\\\", 255", "  ddddd ttt  nnn"),
        (".loop:  dex", "lllll   iii"),
        ("#import \"a.asm\"", "ddddddd ttttttt"),
        ("  * = $1000", "      nnnnn"),
        ("a /* lda */ = 0x1f", "l rrrrrrrrr   nnnn"),
        ("'", ""),
    ] {
        assert_eq!(asm_parts(line, false), (want.into(), false), "{line}");
    }
    assert_eq!(asm_parts(" rts /* a", false), (" iii rrrr".into(), true));
    assert_eq!(asm_parts("lda", true), ("rrr".into(), true));
    assert_eq!(asm_parts("b */ rts", true), ("rrrr iii".into(), false));
    for (name, is) in [("8:GAME.ASM,S", Language::Asm), ("a.s", Language::Asm), ("a.txt", Language::None), ("asm", Language::None), ("MAIN.C", Language::C), ("a.h", Language::Cpp), ("a.cpp", Language::Cpp), ("13:/x/lib.rs", Language::Rust)] {
        assert_eq!(language(name), is, "{name}");
    }
}

#[test]
fn place_of_an_error() {
    let text = lines("10 print \"a:b\" : x=1:goto 30\n\n30 if x then y=1/0: ? 2 ");
    let file = Words::new(BASIC_65).tokenize(&text).unwrap();
    let at = |i: usize| (i + BASIC_65 as usize - 2) as u16;
    let found = |i: usize| statement_at(&file, at(i), &text).map(|(line, from, to)| (line, String::from_utf8_lossy(&text[line][from..to]).into_owned()));
    let colons: Vec<usize> = (0..file.len()).filter(|&i| file[i] == b':').collect();
    let second = file[6..].iter().position(|&b| b == 0).unwrap() + 6;
    assert_eq!(found(1), Some((0, "print \"a:b\" ".into())));
    assert_eq!(found(colons[1]), Some((0, "x=1".into())));
    assert_eq!(found(colons[2]), Some((0, "goto 30".into())));
    assert_eq!(found(second), Some((2, "if x then y=1/0".into())));
    assert_eq!(found(colons[3]), Some((2, "? 2".into())));
    assert_eq!(found(file.len()), None);
    assert_eq!((error_name(1), error_name(11), error_name(20), error_name(30), error_name(44), error_name(0)), ("TOO MANY FILES", "SYNTAX", "DIVISION BY ZERO", "BREAK", "CBDOS DRIVES ONLY", "UNKNOWN"));
}

#[test]
fn lines_that_run() {
    assert_eq!(run_line("13:/labs/My_game.prg").unwrap(), b"RUN\"/LABS/MY\xa4GAME.PRG\",U13\r");
    assert_eq!(run_line("8:/Game,p").unwrap(), b"RUN\"\xc7AME\",U8\r");
    assert!(run_line("8:/SUB/GAME").is_err());
}

#[test]
fn text_with_its_history() {
    let mut t = Text::new(lines("one\ntwo"), 10);
    t.replace((0, 3), (0, 3), b"!", (0, 3));
    t.replace((0, 0), (1, 1), b"T\nX", (1, 1));
    t.set_saved();
    t.undo();
    let mut w = Writer(vec![]);
    t.write(&mut w);
    let mut back = Text::read(&mut Reader(&w.0), 10).unwrap();
    assert!(back.is_changed() && back.lines == lines("one!\ntwo"));
    assert_eq!(back.redo(), Some((1, 1)));
    assert!(!back.is_changed() && back.lines == lines("T\nXwo"));
    back.undo();
    back.undo();
    assert_eq!(back.lines, lines("one\ntwo"));
    assert!((0..w.0.len()).all(|n| Text::read(&mut Reader(&w.0[..n]), 10).is_none()));
}

// Lines that belong together: each starts as the one before ended
fn check_code(language: Language, lines: &[(&str, &str)]) {
    let mut state = 0;
    for (line, want) in lines {
        let (got, next) = shown_parts(language, line, state);
        assert_eq!(got, *want, "{line}");
        state = next;
    }
    assert_eq!(state, 0);
}

#[test]
fn c_and_cpp() {
    check_code(Language::C, &[
        ("#include <stdio.h> // x", "dddddddd ttttttttt rrrr"),
        ("  # define A 0x1fUL", "  dddddddd   nnnnnn"),
        ("static int x = 1.5e-3f;", "iiiiii lll     nnnnnnn"),
        ("uint8_t c = '\\'', d = 'a';", "lllllll     tttt      ttt"),
        ("return a/b; /* one", "iiiiii      rrrrrr"),
        ("  two /* \"no\"", "rrrrrrrrrrrrr"),
        ("*/ if (class) puts(\"a\\\"b\");", "rr ii              tttttt"),
        ("s = \"one\\", "    ttttt"),
        ("two\" + 1;", "tttt   n"),
        ("char *open = \"abc", "llll         tttt"),
        ("x = y;", ""),
    ]);
    check_code(Language::Cpp, &[
        ("template <class T> T f() { return 1'000; }", "iiiiiiii  iiiii            iiiiii nnnnn"),
        ("auto s = R\"x(a \" b", "iiii     ttttttttt"),
        ("c)x\"; delete p;", "tttt  iiiiii"),
        ("L\"a\" u8\"b\"", "tttt ttttt"),
    ]);
}

#[test]
fn rust() {
    check_code(Language::Rust, &[
        ("#[derive(Clone, Copy)] pub struct Ab<'a>;", "dddddddddddddddddddddd iii iiiiii ll ll"),
        ("fn f(x: &'a str) -> Vec<u8> { vec![0..10] }", "ii       ll lll     lll ll    dddd n  nn"),
        ("let c = ['a', '\\n', '\\u{e4}', b'\\'']; // it's", "iii      ttt  tttt  tttttttt   tttt   rrrrrrr"),
        ("/* a /* b */ c", "rrrrrrrrrrrrrr"),
        ("d */ a != b", "rrrr"),
        ("println!(\"a {x}", "dddddddd tttttt"),
        ("  b\\\"c\", 1.0f32, MAX);", "ttttttt  nnnnnn"),
        ("let r = r#\"a \" b", "iii     tttttttt"),
        ("\"# ; b\"x\" 'x: loop {", "tt   tttt ll  iiii"),
        ("x.0.min(1.max(2)) 1_000u16", "  n     n     n   nnnnnnnn"),
    ]);
}

#[test]
fn listings() {
    let shown = |file: &[u8], name| {
        let l = load(file, name).unwrap();
        let words = Words::new(BASIC_65);
        assert_eq!(save(&l.lines, l.kind, l.crlf, &words, l.listing).unwrap(), file, "saved as it was");
        (l.kind, l.listing, l.lines.join(&b'\n'))
    };
    let small = b"10 print \"HELLO\"\n20 rem Hi\n";
    assert_eq!(shown(small, "test.bas"), (Kind::Basic, Listing::Small, small.to_vec()));
    let capitals = b"10 PRINT \"Hello\":X=1\r\n20 REM Hi There\r\n";
    assert_eq!(shown(capitals, "8:TEST.BAS,S"), (Kind::Basic, Listing::Capitals, b"10 print \"Hello\":x=1\n20 rem Hi There\n".to_vec()));
    assert_eq!(shown(small, "test.txt").0, Kind::Ascii);
    // With tokens, whatever its name is
    let lines = vec![b"10 print 1".to_vec()];
    let program = Words::new(BASIC_65).tokenize(&lines).unwrap();
    let l = load(&program, "test.bas").unwrap();
    assert_eq!((l.kind, l.listing, l.lines), (Kind::Basic, Listing::No, lines));
    assert_eq!(kind_of_name("TEST.BAS"), Kind::Basic);
    assert_eq!(load(b"", "new.bas").unwrap().listing, Listing::No);
}

#[test]
fn put_over() {
    let lines = |t: &[&str]| t.iter().map(|l| l.as_bytes().to_vec()).collect::<Vec<_>>();
    let mut t = Text::new(lines(&["abcdef", "x", "123456"]), b'\n');
    // One line, also over the end of the old one
    assert_eq!(t.put_over((0, 4), &lines(&["XYZ"]), (0, 4)), (0, 7));
    assert_eq!(t.lines, lines(&["abcdXYZ", "x", "123456"]));
    // Several: each in the same column, with spaces in front if the old one is shorter, and new lines at the end
    t.put_over((1, 2), &lines(&["--", "==", "++"]), (1, 0));
    assert_eq!(t.lines, lines(&["abcdXYZ", "x --", "12==56", "  ++"]));
    // One step for undo
    assert_eq!(t.undo(), Some((1, 0)));
    assert_eq!(t.lines, lines(&["abcdXYZ", "x", "123456"]));
    // Whole lines, copied with the end of the last one
    assert_eq!(t.put_over((0, 0), &lines(&["##", ""]), (0, 0)), (0, 2));
    assert_eq!(t.lines, lines(&["##cdXYZ", "x", "123456"]));
}
