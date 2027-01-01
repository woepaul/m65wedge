// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Makes folders on the SD card: !MKDIR [-pv] FOLDER...
use tools::*;

#[cfg(target_os = "mega65")]
mega65::usage!("-p -v --help *");

const HELP: &str = "Usage: mkdir [-pv] FOLDER...
  -p  the folders above it, too, and no error
      if it is there already
  -v  show each new folder";

fn make(path: &str, parents: bool, verbose: bool) -> Result<(), String> {
    let path = path.trim_end_matches('/');
    if !is_card(path) {
        return Err("only the SD card can have new folders".into());
    }
    if parents {
        match info(path) {
            Ok(e) if e.is_folder => return Ok(()),
            Ok(_) => return Err("this is a file".into()),
            Err(_) => {}
        }
        let above = path[..path.len() - file_name(path).len()].trim_end_matches('/');
        if !above.is_empty() && !above.ends_with(':') {
            make(above, true, verbose)?;
        }
    }
    std::fs::create_dir(real(path)).map_err(|e| reason(&e))?;
    if verbose {
        println!("{path}");
    }
    Ok(())
}

fn main() {
    let a = arguments("mkdir", "p=parents v=verbose", HELP);
    if a.names.is_empty() {
        println!("{HELP}");
        std::process::exit(2);
    }
    let mut code = 0;
    for path in &a.names {
        if let Err(e) = make(path, a.has('p'), a.has('v')) {
            println!("mkdir: {path}: {e}");
            code = 1;
        }
    }
    std::process::exit(code);
}
