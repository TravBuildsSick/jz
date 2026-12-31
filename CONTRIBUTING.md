# Contributing to jz

Issues and pull requests are welcome.

## Getting started

```sh
git clone https://github.com/TravBuildsSick/jz
cd jz
cargo test
```

Before opening a pull request, make sure these pass:

```sh
cargo fmt --check
cargo clippy
cargo test
```

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org)
(`feat:`, `fix:`, `refactor:`, `test:`, `docs:`, `chore:`).

## How it fits together

1. `src/main.rs` reads each file, or standard input.
2. `language::detect` picks the language from the extension, file name or
   shebang. Anything it can't place is printed unchanged.
3. `AnalyzerManager` tries the language server (`src/lsp.rs`) first, then
   tree-sitter (`src/treesitter.rs`). Standard input has no path, so it goes
   straight to tree-sitter.
4. `render::render` prints the source with colors.

## Changing colors or queries

Coloring is covered by snapshot tests. After a change, run `cargo test`. If a
snapshot differs on purpose, accept it with:

```sh
JZ_UPDATE_SNAPSHOTS=1 cargo test
```

Check the snapshot diff in `git diff tests/snapshots` before committing.

## Adding a language

1. Add the tree-sitter grammar crate to `Cargo.toml`.
2. Add a `LanguageInfo` entry in `src/language.rs` with its extensions, file
   names, shebang interpreters, aliases and LSP `languageId`.
3. Add a `LanguageConfig` entry in `src/treesitter.rs`, and an override query
   in `queries/<language>.scm` if the upstream highlights need fixing.
4. Add `tests/fixtures/sample.<ext>` and generate its snapshot with
   `JZ_UPDATE_SNAPSHOTS=1 cargo test`.
5. Optionally, add a language server in `config::server_for`.

The tests check that every language has a grammar, every query compiles, and
no two languages claim the same extension, file name or interpreter.
