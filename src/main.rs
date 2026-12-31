//! Command line entry point: parses arguments, reads each input and prints it,
//! colored when the language is known.

macro_rules! debug {
    ($($arg:tt)*) => {
        if $crate::debug_enabled() {
            eprintln!($($arg)*);
        }
    };
}

mod analyzer;
mod config;
mod language;
mod lsp;
mod render;
#[cfg(test)]
mod snapshots;
mod treesitter;

use crate::analyzer::{AnalyzerManager, SemanticModel};

use std::env;
use std::fs;
use std::io::{self, BufWriter, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::OnceLock;

const USAGE: &str = "usage: jz [--color=auto|always|never] [FILE]...
With no FILE, or when FILE is -, read standard input (no FILE at a terminal shows this help).
Set JZ_DEBUG=1 to see which analyzer handled each file.";

enum ColorChoice {
    Auto,
    Always,
    Never,
}

fn debug_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();

    *ENABLED.get_or_init(|| env::var_os("JZ_DEBUG").is_some())
}

fn main() -> ExitCode {
    let mut color = ColorChoice::Auto;
    let mut inputs = Vec::new();
    let mut only_inputs = false;

    for arg in env::args().skip(1) {
        if only_inputs || arg == "-" || !arg.starts_with('-') {
            inputs.push(arg);
            continue;
        }

        match arg.as_str() {
            "--" => only_inputs = true,
            "--color=auto" => color = ColorChoice::Auto,
            "--color=always" => color = ColorChoice::Always,
            "--color=never" => color = ColorChoice::Never,

            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }

            _ => {
                eprintln!("jz: unknown option {arg}\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }

    if inputs.is_empty() {
        // Bare `jz` at a prompt would sit waiting on the keyboard; show help
        // instead. Piped input (`cmd | jz`) still reads standard input.
        if io::stdin().is_terminal() {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }

        inputs.push("-".into());
    }

    // https://no-color.org: set and non-empty disables automatic color.
    let colorize = match color {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => {
            io::stdout().is_terminal() && env::var_os("NO_COLOR").is_none_or(|x| x.is_empty())
        }
    };

    let mut out = BufWriter::new(io::stdout().lock());
    let mut failed = false;

    for input in &inputs {
        let (path, bytes) = match read_input(input) {
            Ok(read) => read,

            Err(error) => {
                eprintln!("jz: {input}: {}", describe(&error));
                failed = true;
                continue;
            }
        };

        let written = show(&mut out, path.as_deref(), &bytes, colorize).and_then(|_| out.flush());

        match written {
            Ok(()) => {}

            // The reader went away, as with `jz file | head`; that's not an error.
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return ExitCode::SUCCESS,

            Err(error) => {
                eprintln!("jz: {}", describe(&error));
                return ExitCode::FAILURE;
            }
        }
    }

    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn read_input(input: &str) -> io::Result<(Option<PathBuf>, Vec<u8>)> {
    if input == "-" {
        let mut bytes = Vec::new();
        io::stdin().lock().read_to_end(&mut bytes)?;

        return Ok((None, bytes));
    }

    let path = PathBuf::from(input);
    let bytes = fs::read(&path)?;

    Ok((Some(path), bytes))
}

// "No such file or directory (os error 2)" reads better without the suffix.
fn describe(error: &io::Error) -> String {
    let text = error.to_string();

    match text.find(" (os error") {
        Some(index) => text[..index].to_string(),
        None => text,
    }
}

// Anything that can't be colored, including files that aren't UTF-8, is
// passed through byte for byte like cat would.
fn show(out: &mut impl Write, path: Option<&Path>, bytes: &[u8], colorize: bool) -> io::Result<()> {
    let source = match std::str::from_utf8(bytes) {
        Ok(source) if colorize => source,
        _ => return out.write_all(bytes),
    };

    let Some(language) = language::detect(path, source) else {
        return out.write_all(bytes);
    };

    match analyze(language.name, path, source) {
        Some(model) => render::render(out, source, &model),
        None => out.write_all(bytes),
    }
}

fn analyze(language: &str, path: Option<&Path>, source: &str) -> Option<SemanticModel> {
    let mut manager = AnalyzerManager::new();

    // LSP servers open documents by path, so stdin goes straight to tree-sitter.
    if let (Some(_), Some(server)) = (path, config::server_for(language)) {
        manager.add(Box::new(lsp::LspAnalyzer::new(language, server)));
    }

    manager.add(Box::new(treesitter::TreeSitterAnalyzer::new(language)));

    match manager.analyze(language, path.unwrap_or(Path::new("")), source) {
        Ok(Some(model)) => Some(model),

        Ok(None) => {
            debug!("jz: no analyzer available for {language}");
            None
        }

        Err(error) => {
            debug!("jz: analyzer failed: {error}");
            None
        }
    }
}
