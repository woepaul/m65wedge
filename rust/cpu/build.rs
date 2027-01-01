// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
// Dhrystone 2.1 (suites/dhrystone, unchanged) for --measure, by its own rules: two files, compiled separately, no inlining, no link-time
// optimization. The same options as the build "rules" of tests/dhrystone/run.sh, so the numbers can be compared.
use std::{env, path::Path, process::Command};

fn main() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = top.join("suites/dhrystone/v2.1");
    assert!(source.join("dhry_1.c").exists(), "{} isn't there: scripts/clone.sh", source.display());
    let clang = top.join(format!("build/llvm32/bin/{}-clang", env::var("TARGET").unwrap()));
    let out = env::var("OUT_DIR").unwrap();
    let rules = "-std=gnu89 -w -O2 -fno-lto -fno-inline -DMSC_CLOCK -DCLK_TCK=1000000 -Dmain=dhry_main -Dprintf=dhry_printf -Dscanf=dhry_scanf";
    for (file, options) in [(source.join("dhry_1.c"), rules), (source.join("dhry_2.c"), rules), ("src/dhrystone.c".into(), "-Os -Wall")] {
        let object = format!("{out}/{}.o", file.file_stem().unwrap().display());
        let done = Command::new(&clang).args(options.split(' ')).arg("-c").arg(&file).args(["-o", &object]).status();
        assert!(done.is_ok_and(|s| s.success()), "{} doesn't compile", file.display());
        println!("cargo:rustc-link-arg-bins={object}");
        println!("cargo:rerun-if-changed={}", file.display());
    }
    println!("cargo:rerun-if-changed={}", clang.display());
    println!("cargo:rerun-if-changed=build.rs");
}
