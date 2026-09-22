mod analyzer;
mod config;
mod lsp;
mod render;
mod treesitter;

use crate::analyzer::AnalyzerManager;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let mut args = env::args().skip(1);

    let Some(filename) = args.next() else {
        eprintln!("usage: jz <file>");
        std::process::exit(2);
    };

    let path = PathBuf::from(&filename);

    if !path.exists() {
        eprintln!("jz: {filename}: no such file");
        std::process::exit(1);
    }

    let source = match fs::read_to_string(&path) {
        Ok(source) => source,

        Err(error) => {
            eprintln!("jz: {filename}: {error}");
            std::process::exit(1);
        }
    };

    let language = detect_language(&path, &source);

    if language == "text" {
        print!("{source}");
        return;
    }

    let mut manager = AnalyzerManager::new();

    if let Some(server) = config::server_for(language) {
        manager.add(Box::new(lsp::LspAnalyzer::new(language, server)));
    }

    manager.add(Box::new(treesitter::TreeSitterAnalyzer::new(language)));

    match manager.analyze(language, &path, &source) {
        Ok(Some(model)) => {
            render::render(&source, &model);
        }

        Ok(None) => {
            eprintln!("jz: no analyzer available for {language}");

            print!("{source}");
        }

        Err(error) => {
            eprintln!("jz: analyzer failed: {error}");

            print!("{source}");
        }
    }
}

fn detect_language(path: &Path, source: &str) -> &'static str {
    language_for_extension(path)
        .or_else(|| language_for_file_name(path))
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
        Some("cc") | Some("cpp") | Some("cxx") | Some("hh") | Some("hpp") | Some("hxx") => Some("cpp"),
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
