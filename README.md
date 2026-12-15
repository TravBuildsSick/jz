# jz

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust 2024](https://img.shields.io/badge/rust-2024_edition-orange.svg)

**A `cat` that colors code and never pages.**

`jz` prints files straight to your terminal and exits. No pager, no `less`,
nothing to quit out of. On a terminal it colors code by what it *means*, not
just how it looks: it asks your language server for semantic tokens, and falls
back to a built-in tree-sitter analyzer for 17 languages when there isn't one.
Piped, it's plain `cat`. Nothing to configure.

```console
$ jz src/main.rs            # colored when stdout is a terminal
$ jz a.py b.go | grep TODO  # plain bytes when piped, like cat
$ curl -s example.com/x.sh | jz --color=always
```

## Why

- **Never pages.** The file lands in your scrollback and you're back at the
  prompt. Long files don't get pulled into `less`.
- **Drop-in for `cat`.** Many files, `-` for stdin, `--` to end options. Output
  goes through unchanged when it isn't a terminal, so `jz file | grep` works
  exactly like `cat file | grep`.
- **Semantic, not regex.** Parameters keep their color inside the function body,
  local references take their definition's color, and names that can't be
  resolved stay plain instead of guessing.
- **Embedded code.** Fenced blocks in Markdown and `<script>`/`<style>` in HTML
  get highlighted in their own language.
- **Safe.** Binary files and anything that isn't UTF-8 pass through byte for
  byte. `jz file | head` exits cleanly.

### Why not bat?

bat is great and does a lot more: line numbers, a git gutter, themes. But it
pages long files through `less` by default, and it highlights with regex
grammars, so it colors what text looks like. jz colors what a name is: a
parameter keeps its color inside the function body, a local takes its
definition's color, and a name it can't resolve stays plain instead of being
guessed.

## Install

You need a stable Rust toolchain (1.85+ for edition 2024). The guided installer asks a few questions, shows its plan, and changes nothing until you say go:

```sh
git clone https://github.com/TravBuildsSick/jz
cd jz
./installer.sh --dry-run   # see every step first
./installer.sh             # install (defaults to ~/.local/bin, no sudo)
```

It detects Linux, WSL and macOS, never overwrites a file that isn't jz, asks before using sudo, and can add an optional `cat` alias. `./installer.sh --uninstall` undoes all of it, and `--yes` takes the defaults without asking.

Or skip the installer:

```sh
cargo install --path .
```

## Usage

```
usage: jz [--color=auto|always|never] [FILE]...
With no FILE, or when FILE is -, read standard input.
Set JZ_DEBUG=1 to see which analyzer handled each file.
```

| Option / variable        | Effect                                                        |
| ------------------------ | ------------------------------------------------------------- |
| `--color=auto` (default) | Color only when stdout is a terminal                          |
| `--color=always`         | Always color, e.g. when piping into `less -R`                 |
| `--color=never`          | Never color, behave exactly like `cat`                        |
| `NO_COLOR`               | Set and non-empty: turns off `auto` color ([no-color.org](https://no-color.org)) |
| `JZ_DEBUG=1`             | Log which analyzer handled each file, and LSP server stderr    |

## Supported languages

Rust · Python · Shell (bash/zsh/sh) · JavaScript · TypeScript · TSX · JSON ·
Go · C · C++ · Java · Ruby · YAML · TOML · HTML · CSS · Markdown

Languages are detected by extension, then well-known file names (`PKGBUILD`,
`.zshrc`, `Gemfile`, `Cargo.lock`, ...), then the shebang line
(`#!/usr/bin/env -S python3 -u` works).

### Language servers

For these languages `jz` tries a language server first when reading from a file:

| Language | Server                                |
| -------- | ------------------------------------- |
| Rust     | `rust-analyzer`                       |
| Python   | `pylsp`                               |
| Shell    | `bash-language-server`                |

If the server isn't installed, fails, doesn't provide semantic tokens, or
doesn't answer within 2 seconds, tree-sitter takes over. Standard input always uses tree-sitter, since servers
open documents by path.

What each server supports is cached in `~/.config/jz/cache/<language>.toml`
and rechecked automatically when the server binary changes. Delete the file to
force a recheck.

## How it works

```
file ──► detect language ──► analyzers, in order ──► spans ──► ANSI renderer
                              1. LSP semantic tokens
                              2. tree-sitter
```

The tree-sitter analyzer paints each file in layers, each over the last:

1. generic rules for anonymous tokens (keywords, operators, punctuation)
2. named node kinds that always mean the same thing
3. the highlight queries shipped with each grammar crate
4. `jz`'s own queries in [`queries/`](queries), for what upstream misses
5. locals: references to a local definition take the definition's color

then injections color embedded code over the host language.

## Development

```sh
cargo test                           # unit + snapshot tests
JZ_UPDATE_SNAPSHOTS=1 cargo test     # accept coloring changes
```

Snapshot tests render every file in `tests/fixtures/` as `«Kind:text»` markup
and compare it with `tests/snapshots/`, so any change in coloring shows up as a
readable diff. See [CONTRIBUTING.md](CONTRIBUTING.md) for adding a language.

## License

[MIT](LICENSE) © TravBuildsSick
