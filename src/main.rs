macro_rules! debug {
    ($($arg:tt)*) => {
        if $crate::debug_enabled() {
            eprintln!($($arg)*);
        }
    };
}

mod analyzer;
mod config;
mod lsp;
mod render;
mod treesitter;

use crate::analyzer::{AnalyzerManager, SemanticModel};

use std::env;
use std::fs;
use std::io::{self, BufWriter, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::OnceLock;

const USAGE: &str = "usage: jz [--color=auto|always|never] [FILE]...
With no FILE, or when FILE is -, read standard input.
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

    let language = detect_language(path, source);

    if language == "text" {
        return out.write_all(bytes);
    }

    match analyze(language, path, source) {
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

fn detect_language(path: Option<&Path>, source: &str) -> &'static str {
    path.and_then(language_for_extension)
        .or_else(|| path.and_then(language_for_file_name))
        .or_else(|| language_for_shebang(source))
        .unwrap_or("text")
}

fn language_for_extension(path: &Path) -> Option<&'static str> {
    match path.extension().and_then(|x| x.to_str()) {
        Some("rs") => Some("rust"),
        Some("py") | Some("pyi") | Some("pyw") => Some("python"),
        Some("sh") | Some("bash") | Some("zsh") => Some("shell"),
        Some("js") | Some("mjs") | Some("cjs") | Some("jsx") => Some("javascript"),
        Some("json") | Some("jsonc") => Some("json"),
        Some("ts") | Some("mts") | Some("cts") => Some("typescript"),
        Some("tsx") => Some("tsx"),
        Some("go") => Some("go"),
        Some("c") | Some("h") => Some("c"),
        Some("cc") | Some("cpp") | Some("cxx") | Some("hh") | Some("hpp") | Some("hxx") => {
            Some("cpp")
        }
        Some("java") => Some("java"),
        Some("rb") | Some("gemspec") | Some("rake") => Some("ruby"),
        Some("yaml") | Some("yml") => Some("yaml"),
        Some("toml") => Some("toml"),
        Some("html") | Some("htm") => Some("html"),
        Some("css") => Some("css"),
        Some("md") | Some("markdown") => Some("markdown"),
        _ => None,
    }
}

fn language_for_file_name(path: &Path) -> Option<&'static str> {
    match path.file_name()?.to_str()? {
        "Gemfile" | "Rakefile" | "Guardfile" | "Podfile" | "Vagrantfile" | "Brewfile" => {
            Some("ruby")
        }
        "Cargo.lock" | "poetry.lock" | "uv.lock" => Some("toml"),
        "PKGBUILD" | ".bashrc" | ".bash_profile" | ".bash_logout" | ".bash_aliases"
        | ".profile" | ".zshrc" | ".zshenv" | ".zprofile" | ".zlogin" | ".xinitrc"
        | ".xprofile" => Some("shell"),
        _ => None,
    }
}

// "#!/usr/bin/env -S python3 -u" and "#!/bin/bash" both name the interpreter;
// version suffixes like python3.14 are dropped.
fn language_for_shebang(source: &str) -> Option<&'static str> {
    let line = source.lines().next()?.strip_prefix("#!")?;

    let mut words = line.split_whitespace();
    let mut program = words.next()?.rsplit('/').next()?;

    if program == "env" {
        program = words.find(|word| !word.starts_with('-'))?;
    }

    match program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.') {
        "python" | "pypy" => Some("python"),
        "node" | "nodejs" => Some("javascript"),
        "deno" | "bun" | "ts-node" | "tsx" => Some("typescript"),
        "ruby" => Some("ruby"),
        "sh" | "bash" | "dash" | "ksh" | "zsh" => Some("shell"),
        _ => None,
    }
}
