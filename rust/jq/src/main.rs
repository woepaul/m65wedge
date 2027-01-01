// SPDX-FileCopyrightText: 2026-2027 Paul David Wögerer
// SPDX-License-Identifier: GPL-3.0-only
//! Shows JSON files in color and picks things out of them, with the most used parts of jq's language:
//!   RUN "JQ"                                   asks for a file, then for filters
//!   RUN "JQ":REM GAMES.JSON                    the same with this file
//!   RUN "JQ":REM .games[].name GAMES.JSON      starts with this filter
//! On the PC and on the simulator: jq [-c] [-r] FILTER FILE prints the result.
#[cfg_attr(not(all(target_os = "mega65", not(mos32_sim))), allow(dead_code))]
mod filter;
#[cfg(target_os = "mega65")]
mod text;
mod value;
#[cfg(all(target_os = "mega65", not(mos32_sim)))]
mod view;
#[cfg(all(target_os = "mega65", not(mos32_sim)))]
use view::end_was_pressed as stopped;
/// (On the MEGA65: ESC, RUN/STOP and CTRL-C)
#[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
fn stopped() -> bool {
    false
}

#[cfg(all(target_os = "mega65", not(mos32_sim)))]
#[cfg(target_os = "mega65")]
mega65::usage!("--help *");

const HELP: &str = "Usage: jq [[FILTER] FILE]
Shows a JSON file in color, and picks
things out of it. Without FILE it asks.
Examples:
  jq games.json
  jq .games[0].name games.json
  jq '.games | length' games.json
A filter with spaces or | needs the '.
Inside: RETURN new filter, F3 another
file, STOP ends, and HELP shows all that
a filter can do.";

#[cfg(all(target_os = "mega65", not(mos32_sim)))]
fn main() {
    let mut arguments: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if arguments.iter().any(|a| a == "--help") {
        return println!("{HELP}");
    }
    let file = arguments.pop();
    view::run(file, arguments.join(" "));
}

#[cfg(not(all(target_os = "mega65", not(mos32_sim))))]
fn main() {
    use filter::Stop;
    use value::Value;
    let (mut compact, mut raw, mut screen, mut rest) = (false, false, false, Vec::new());
    for a in std::env::args().skip(1) {
        match &*a {
            "-c" => compact = true,
            "-r" => raw = true,
            "--help" => {
                return println!("Usage: jq [-c] [-r] FILTER FILE\n  -c  each result in one line\n  -r  texts without their quotes");
            }
            "-t" => screen = true, // as for the MEGA65's screen: ../pgo.sh measures that
            _ => rest.push(a),
        }
    }
    // The simulator, like RUN on the MEGA65, passes one line: a filter with spaces comes in pieces.
    let file = rest.pop().filter(|_| !rest.is_empty());
    let Some(file) = file else { return println!("Usage: jq [-c] [-r] FILTER FILE") };
    let text = rest.join(" ");
    let result = || -> Result<(), String> {
        let filter = filter::parse(&text).map_err(|e| e.to_string())?;
        let json = std::fs::read(&file).map_err(|e| format!("{file}: {e}"))?;
        #[cfg(target_os = "mega65")]
        if screen {
            let mut lines = mega65::pager::Text::new();
            text::result(&text, &value::read(&json).map_err(|e| format!("{file}: {e}"))?, &mut lines, &mut false);
            println!("{} lines", lines.len());
            return Ok(());
        }
        let _ = screen;
        for v in value::read(&json).map_err(|e| format!("{file}: {e}"))? {
            let done = filter::run(&filter, &v, &mut |v| {
                match &v {
                    Value::Text(s) if raw => println!("{s}"),
                    _ => {
                        let mut s = String::new();
                        let _ = v.write(if compact { None } else { Some(0) }, &mut s);
                        println!("{s}");
                    }
                }
                Ok(())
            });
            if let Err(Stop::Error(e)) = done {
                return Err(e);
            }
        }
        Ok(())
    }();
    if let Err(e) = result {
        println!("jq: error: {e}");
        std::process::exit(5);
    }
}
