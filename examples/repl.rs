// SPDX-License-Identifier: MPL-2.0

//! A REPL in a terminal, and the smallest whole host: it makes the
//! capabilities, loads files into one package and evaluates lines in it.
//!
//! ```sh
//! cargo run --example repl                       # lines from the terminal
//! cargo run --example repl -- FILE.ashl ...      # load files first
//! echo '(+ 1 2)' | cargo run --example repl      # or a pipe
//! ```
//!
//! The package declares every effect and gets, in `caps`: `fs`, the
//! files under the current directory, to read; `buffer`, a buffer in
//! memory with a line of text; `buffers`, buffers of its own to open.
//!
//! One line is one evaluation. A file that fails to load, or a line
//! from a pipe that fails, makes the exit code 1.

use std::io::{BufRead, IsTerminal, Write};
use std::process::ExitCode;

use ashilla::{DEFAULT_LIMITS, Data, Effect, Host, Package, repl};

fn main() -> ExitCode {
    let host = Host::new(".");
    let buffer = host.new_buffer("Some text to edit.\n");
    let mut package = Package::load_granted(
        "repl",
        &[Effect::FsRead, Effect::BufferEdit, Effect::BufferOpen],
        vec![
            ("fs", host.fs_cap()),
            ("buffer", host.buffer_cap(buffer)),
            ("buffers", host.open_cap()),
        ],
        "",
        &host,
        DEFAULT_LIMITS,
    )
    .expect("an empty package loads");

    let mut failed = false;
    for file in std::env::args().skip(1) {
        let loaded = std::fs::read_to_string(&file)
            .map_err(|e| e.to_string())
            .and_then(|source| package.run(&source).map_err(|e| e.to_string()));
        if let Err(error) = loaded {
            eprintln!("{file}: {error}");
            return ExitCode::FAILURE;
        }
    }

    let terminal = std::io::stdin().is_terminal();
    let prompt = || {
        if terminal {
            print!("> ");
            let _ = std::io::stdout().flush();
        }
    };
    prompt();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if !line.trim().is_empty() {
            match repl::eval(&line, &mut package) {
                Ok(Data::Unspecified) => {}
                Ok(value) => println!("{value}"),
                Err(error) => {
                    eprintln!("{error}");
                    failed = !terminal;
                }
            }
        }
        prompt();
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
