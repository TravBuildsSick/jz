//! The table of supported languages and how a file or stream is matched to one.

use std::path::Path;

// The one place a language's identity lives: how files are recognized, what
// other names it goes by (markdown code fences), and its LSP languageId.
pub struct LanguageInfo {
    pub name: &'static str,
    pub extensions: &'static [&'static str],
    pub file_names: &'static [&'static str],
    pub interpreters: &'static [&'static str],
    pub aliases: &'static [&'static str],
    pub lsp_id: &'static str,
}

pub static LANGUAGES: &[LanguageInfo] = &[
    LanguageInfo {
        name: "rust",
        extensions: &["rs"],
        file_names: &[],
        interpreters: &[],
        aliases: &[],
        lsp_id: "rust",
    },
    LanguageInfo {
        name: "python",
        extensions: &["py", "pyi", "pyw"],
        file_names: &[],
        interpreters: &["python", "pypy"],
        aliases: &["python3"],
        lsp_id: "python",
    },
    LanguageInfo {
        name: "shell",
        extensions: &["sh", "bash", "zsh"],
        file_names: &[
            "PKGBUILD",
            ".bashrc",
            ".bash_profile",
            ".bash_logout",
            ".bash_aliases",
            ".profile",
            ".zshrc",
            ".zshenv",
            ".zprofile",
            ".zlogin",
            ".xinitrc",
            ".xprofile",
        ],
        interpreters: &["sh", "bash", "dash", "ksh", "zsh"],
        aliases: &["ksh"],
        lsp_id: "shellscript",
    },
    LanguageInfo {
        name: "javascript",
        extensions: &["js", "mjs", "cjs", "jsx"],
        file_names: &[],
        interpreters: &["node", "nodejs"],
        aliases: &["node"],
        lsp_id: "javascript",
    },
    LanguageInfo {
        name: "json",
        extensions: &["json", "jsonc"],
        file_names: &[],
        interpreters: &[],
        aliases: &[],
        lsp_id: "json",
    },
    LanguageInfo {
        name: "typescript",
        extensions: &["ts", "mts", "cts"],
        file_names: &[],
        interpreters: &["deno", "bun", "ts-node", "tsx"],
        aliases: &[],
        lsp_id: "typescript",
    },
    LanguageInfo {
        name: "tsx",
        extensions: &["tsx"],
        file_names: &[],
        interpreters: &[],
        aliases: &[],
        lsp_id: "typescriptreact",
    },
    LanguageInfo {
        name: "go",
        extensions: &["go"],
        file_names: &[],
        interpreters: &[],
        aliases: &["golang"],
        lsp_id: "go",
    },
    LanguageInfo {
        name: "c",
        extensions: &["c", "h"],
        file_names: &[],
        interpreters: &[],
        aliases: &[],
        lsp_id: "c",
    },
    LanguageInfo {
        name: "cpp",
        extensions: &["cc", "cpp", "cxx", "hh", "hpp", "hxx"],
        file_names: &[],
        interpreters: &[],
        aliases: &["c++"],
        lsp_id: "cpp",
    },
    LanguageInfo {
        name: "java",
        extensions: &["java"],
        file_names: &[],
        interpreters: &[],
        aliases: &[],
        lsp_id: "java",
    },
    LanguageInfo {
        name: "ruby",
        extensions: &["rb", "gemspec", "rake"],
        file_names: &[
            "Gemfile",
            "Rakefile",
            "Guardfile",
            "Podfile",
            "Vagrantfile",
            "Brewfile",
        ],
        interpreters: &["ruby"],
        aliases: &[],
        lsp_id: "ruby",
    },
    LanguageInfo {
        name: "yaml",
        extensions: &["yaml", "yml"],
        file_names: &[],
        interpreters: &[],
        aliases: &[],
        lsp_id: "yaml",
    },
    LanguageInfo {
        name: "toml",
        extensions: &["toml"],
        file_names: &["Cargo.lock", "poetry.lock", "uv.lock"],
        interpreters: &[],
        aliases: &[],
        lsp_id: "toml",
    },
    LanguageInfo {
        name: "html",
        extensions: &["html", "htm"],
        file_names: &[],
        interpreters: &[],
        aliases: &[],
        lsp_id: "html",
    },
    LanguageInfo {
        name: "css",
        extensions: &["css"],
        file_names: &[],
        interpreters: &[],
        aliases: &[],
        lsp_id: "css",
    },
    LanguageInfo {
        name: "markdown",
        extensions: &["md", "markdown"],
        file_names: &[],
        interpreters: &[],
        aliases: &[],
        lsp_id: "markdown",
    },
];

pub fn by_name(name: &str) -> Option<&'static LanguageInfo> {
    LANGUAGES.iter().find(|language| language.name == name)
}

// For names written by people, like a ```Py code fence: the name, an alias or
// an extension, ignoring case.
pub fn by_any_name(name: &str) -> Option<&'static LanguageInfo> {
    let name = name.to_ascii_lowercase();
    let name = name.as_str();

    LANGUAGES.iter().find(|language| {
        language.name == name
            || language.aliases.contains(&name)
            || language.extensions.contains(&name)
    })
}

// Extension first, then well-known file names, then the shebang line.
pub fn detect(path: Option<&Path>, source: &str) -> Option<&'static LanguageInfo> {
    let extension = path.and_then(|path| path.extension()?.to_str());
    let file_name = path.and_then(|path| path.file_name()?.to_str());
    let interpreter = shebang_interpreter(source);

    extension
        .and_then(|extension| {
            LANGUAGES
                .iter()
                .find(|language| language.extensions.contains(&extension))
        })
        .or_else(|| {
            let file_name = file_name?;
            LANGUAGES
                .iter()
                .find(|language| language.file_names.contains(&file_name))
        })
        .or_else(|| {
            let interpreter = interpreter?;
            LANGUAGES
                .iter()
                .find(|language| language.interpreters.contains(&interpreter))
        })
}

// "#!/usr/bin/env -S python3 -u" and "#!/bin/bash" both name the interpreter;
// version suffixes like python3.14 are dropped.
fn shebang_interpreter(source: &str) -> Option<&str> {
    let line = source.lines().next()?.strip_prefix("#!")?;

    let mut words = line.split_whitespace();
    let mut program = words.next()?.rsplit('/').next()?;

    if program == "env" {
        program = words.find(|word| !word.starts_with('-'))?;
    }

    Some(program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detected(path: Option<&str>, source: &str) -> Option<&'static str> {
        detect(path.map(Path::new), source).map(|language| language.name)
    }

    #[test]
    fn detects_by_extension_file_name_and_shebang() {
        assert_eq!(detected(Some("a/b.py"), ""), Some("python"));
        assert_eq!(detected(Some("Gemfile"), ""), Some("ruby"));
        assert_eq!(detected(Some("/home/x/.zshrc"), ""), Some("shell"));
        assert_eq!(detected(Some("Cargo.lock"), ""), Some("toml"));
        assert_eq!(
            detected(Some("script"), "#!/usr/bin/env -S python3.14 -u\n"),
            Some("python")
        );
        assert_eq!(detected(None, "#!/bin/bash\necho"), Some("shell"));
        assert_eq!(detected(Some("notes"), "hello"), None);
        assert_eq!(detected(Some("x.py"), "#!/bin/bash\n"), Some("python"));
    }

    #[test]
    fn identities_do_not_collide() {
        let mut seen = std::collections::HashMap::new();

        for language in LANGUAGES {
            let keys = std::iter::once(language.name)
                .chain(language.aliases.iter().copied())
                .chain(language.extensions.iter().copied())
                .map(|key| format!("name:{key}"))
                .chain(
                    language
                        .file_names
                        .iter()
                        .map(|name| format!("file:{name}")),
                )
                .chain(
                    language
                        .interpreters
                        .iter()
                        .map(|name| format!("interpreter:{name}")),
                );

            for key in keys {
                if let Some(other) = seen.insert(key.clone(), language.name) {
                    assert_eq!(
                        other, language.name,
                        "{key} claimed by {other} and {}",
                        language.name
                    );
                }
            }
        }
    }
}
