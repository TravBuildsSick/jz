#!/usr/bin/env bash
# installer.sh: a guided installer for jz.
#
# Asks a few questions, shows what it will do, and only then does it.
# Nothing here needs root unless you pick a system folder, and it asks
# before using sudo.
#
#   ./installer.sh               guided install
#   ./installer.sh --dry-run     show every step without changing anything
#   ./installer.sh --yes         accept all defaults, no questions
#   ./installer.sh --uninstall   remove what this script installed
#
# Works on Linux (including WSL) and macOS with bash 3.2 or newer.

set -euo pipefail

REPO_URL="https://github.com/TravBuildsSick/jz"
MIN_RUST_MINOR=85 # edition 2024 needs Rust 1.85+
MARK_BEGIN="# >>> jz installer >>>"
MARK_END="# <<< jz installer <<<"

ASSUME_YES=0
DRY_RUN=0
UNINSTALL=0
PREFIX=""

# ── output ────────────────────────────────────────────────────────────────

if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
    BOLD=$'\033[1m' DIM=$'\033[2m' ACCENT=$'\033[36m' WARN=$'\033[33m'
    ERR=$'\033[31m' OK=$'\033[32m' RESET=$'\033[0m'
else
    BOLD="" DIM="" ACCENT="" WARN="" ERR="" OK="" RESET=""
fi

say() { printf '%s\n' "$*"; }
step() { printf '%s==>%s %s%s%s\n' "$ACCENT" "$RESET" "$BOLD" "$*" "$RESET"; }
note() { printf '%s    %s%s\n' "$DIM" "$*" "$RESET"; }
warn() { printf '%swarning:%s %s\n' "$WARN" "$RESET" "$*" >&2; }
die() {
    printf '%serror:%s %s\n' "$ERR" "$RESET" "$*" >&2
    exit 1
}

usage() {
    cat <<EOF
usage: installer.sh [options]

  -n, --dry-run     show every step without changing anything
  -y, --yes         accept all defaults, ask nothing
  -p, --prefix DIR  install jz into DIR (default: ~/.local/bin)
      --uninstall   remove jz and anything this script added
  -h, --help        show this help
EOF
}

# ── arguments ─────────────────────────────────────────────────────────────

while [ $# -gt 0 ]; do
    case "$1" in
        -n | --dry-run) DRY_RUN=1 ;;
        -y | --yes) ASSUME_YES=1 ;;
        -p | --prefix)
            [ $# -ge 2 ] || die "--prefix needs a folder"
            PREFIX=$2
            shift
            ;;
        --prefix=*) PREFIX=${1#--prefix=} ;;
        --uninstall) UNINSTALL=1 ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            usage >&2
            die "unknown option: $1"
            ;;
    esac
    shift
done

# ── prompts ───────────────────────────────────────────────────────────────

# Questions are read from the terminal, so `curl ... | bash` still works.
if [ "$ASSUME_YES" = 0 ]; then
    if ! { exec 3</dev/tty; } 2>/dev/null; then
        die "no terminal to ask questions on; rerun with --yes to take the defaults"
    fi
fi

# ask_yn QUESTION DEFAULT(y|n): succeeds on yes.
ask_yn() {
    local question=$1 default=$2 hint answer
    if [ "$default" = y ]; then hint="[Y/n]"; else hint="[y/N]"; fi

    if [ "$ASSUME_YES" = 1 ]; then
        [ "$default" = y ]
        return
    fi

    while true; do
        printf '%s?%s %s %s ' "$ACCENT" "$RESET" "$question" "$hint"
        IFS= read -r answer <&3 || answer=""
        answer=$(printf '%s' "$answer" | tr '[:upper:]' '[:lower:]')
        case "$answer" in
            "") [ "$default" = y ] && return 0 || return 1 ;;
            y | yes) return 0 ;;
            n | no) return 1 ;;
            *) say "Please answer y or n." ;;
        esac
    done
}

# ask_text QUESTION DEFAULT: prints the answer.
ask_text() {
    local question=$1 default=$2 answer
    if [ "$ASSUME_YES" = 1 ]; then
        printf '%s' "$default"
        return
    fi
    printf '%s?%s %s %s[%s]%s ' "$ACCENT" "$RESET" "$question" "$DIM" "$default" "$RESET" >&2
    IFS= read -r answer <&3 || answer=""
    printf '%s' "${answer:-$default}"
}

# ── actions (all changes go through here, so --dry-run covers them) ──────

SUDO=""
BUILD_DIR=""

run() {
    if [ "$DRY_RUN" = 1 ]; then
        printf '%s    would run:%s' "$DIM" "$RESET"
        printf ' %q' "$@"
        printf '\n'
        return 0
    fi
    "$@"
}

# Run a command, with sudo when the target needs it.
run_priv() {
    if [ -n "$SUDO" ]; then run sudo "$@"; else run "$@"; fi
}

# ── OS detection ──────────────────────────────────────────────────────────

OS="" FAMILY="" WSL=0

detect_os() {
    local id="" like=""
    case "$(uname -s)" in
        Linux)
            OS="linux"
            if [ -r /etc/os-release ]; then
                id=$(. /etc/os-release && printf '%s' "${ID:-}")
                like=$(. /etc/os-release && printf '%s' "${ID_LIKE:-}")
            fi
            if grep -qi microsoft /proc/version 2>/dev/null; then WSL=1; fi
            case " $id $like " in
                *" arch "* | *" manjaro "* | *" endeavouros "*) FAMILY="arch" ;;
                *" debian "* | *" ubuntu "*) FAMILY="debian" ;;
                *" fedora "* | *" rhel "*) FAMILY="fedora" ;;
                *" suse "* | *opensuse*) FAMILY="suse" ;;
                *" alpine "*) FAMILY="alpine" ;;
                *) FAMILY="other" ;;
            esac
            ;;
        Darwin)
            OS="macos"
            FAMILY="macos"
            ;;
        MINGW* | MSYS* | CYGWIN*)
            die "Windows shells aren't supported yet. Use WSL, or run: cargo install --git $REPO_URL"
            ;;
        *)
            OS="other"
            FAMILY="other"
            warn "untested OS: $(uname -s). Continuing, but expect rough edges."
            ;;
    esac
}

os_label() {
    case "$OS" in
        linux)
            local name="Linux"
            [ "$FAMILY" != other ] && name="Linux ($FAMILY family)"
            [ "$WSL" = 1 ] && name="$name under WSL"
            printf '%s' "$name"
            ;;
        macos) printf 'macOS' ;;
        *) printf '%s' "$(uname -s)" ;;
    esac
}

# Where jz keeps its settings and cache (matches the dirs crate's config_dir).
cache_dir() {
    if [ "$OS" = macos ]; then
        printf '%s' "$HOME/Library/Application Support/jz"
    else
        printf '%s' "${XDG_CONFIG_HOME:-$HOME/.config}/jz"
    fi
}

# How to get each missing tool on this OS. Printed, never run.
hint_for() {
    case "$1" in
        rust)
            if [ "$FAMILY" = arch ]; then
                say "sudo pacman -S rustup && rustup default stable"
            else
                say "see https://rustup.rs"
            fi
            ;;
        rust-analyzer)
            if command -v rustup >/dev/null 2>&1; then
                say "rustup component add rust-analyzer"
            elif [ "$FAMILY" = arch ]; then
                say "sudo pacman -S rust-analyzer"
            else
                say "see https://rust-analyzer.github.io"
            fi
            ;;
        pylsp)
            if [ "$FAMILY" = arch ]; then
                say "sudo pacman -S python-lsp-server"
            else
                say "pipx install python-lsp-server"
            fi
            ;;
        bash-language-server)
            if [ "$FAMILY" = arch ]; then
                say "sudo pacman -S bash-language-server"
            else
                say "npm install -g bash-language-server"
            fi
            ;;
    esac
}

# ── helpers ───────────────────────────────────────────────────────────────

expand_path() {
    case "$1" in
        "~") printf '%s' "$HOME" ;;
        "~/"*) printf '%s' "$HOME/${1#\~/}" ;;
        *) printf '%s' "$1" ;;
    esac
}

# Succeeds when FILE is a jz binary (it answers --help with jz's usage).
is_jz() {
    [ -f "$1" ] && [ -x "$1" ] && "$1" --help 2>/dev/null | grep -q '^usage: jz'
}

# Succeeds when we can write into DIR, or create it, without sudo.
writable() {
    local dir=$1
    while [ ! -e "$dir" ]; do dir=$(dirname "$dir"); done
    [ -d "$dir" ] && [ -w "$dir" ]
}

on_path() {
    case ":$PATH:" in *":$1:"*) return 0 ;; *) return 1 ;; esac
}

shell_name() { basename "${SHELL:-sh}"; }

rc_file() {
    case "$(shell_name)" in
        bash) printf '%s' "$HOME/.bashrc" ;;
        zsh) printf '%s' "${ZDOTDIR:-$HOME}/.zshrc" ;;
        fish) printf '%s' "${XDG_CONFIG_HOME:-$HOME/.config}/fish/config.fish" ;;
        *) printf '' ;;
    esac
}

alias_line() {
    if [ "$(shell_name)" = fish ]; then
        printf 'alias cat jz'
    else
        printf "alias cat='jz'"
    fi
}

# Remove the block this script added to FILE, keeping a backup.
strip_block() {
    local file=$1 tmp
    [ -f "$file" ] && grep -qF "$MARK_BEGIN" "$file" || return 0
    step "Removing the cat alias from $file"
    if [ "$DRY_RUN" = 1 ]; then
        note "would remove the lines between \"$MARK_BEGIN\" and \"$MARK_END\""
        return 0
    fi
    cp "$file" "$file.jz-bak"
    tmp=$(mktemp)
    awk -v b="$MARK_BEGIN" -v e="$MARK_END" '
        $0 == b { skip = 1; next }
        $0 == e { skip = 0; next }
        !skip
    ' "$file" >"$tmp"
    cat "$tmp" >"$file"
    rm -f "$tmp"
    note "backup saved as $file.jz-bak"
}

# ── uninstall ─────────────────────────────────────────────────────────────

do_uninstall() {
    local candidates found=0 bin dir rc cache

    if [ -n "$PREFIX" ]; then
        candidates="$(expand_path "$PREFIX")/jz"
    else
        candidates="$HOME/.local/bin/jz /usr/local/bin/jz"
    fi

    for bin in $candidates; do
        [ -e "$bin" ] || continue
        if ! is_jz "$bin"; then
            warn "$bin isn't jz, leaving it alone"
            continue
        fi
        found=1
        dir=$(dirname "$bin")
        SUDO=""
        if ! writable "$dir"; then SUDO="sudo"; fi
        if ask_yn "Remove $bin${SUDO:+ (needs sudo)}" y; then
            if [ -n "$SUDO" ] && [ "$ASSUME_YES" = 1 ]; then
                die "$bin needs sudo to remove; rerun without --yes"
            fi
            step "Removing $bin"
            run_priv rm -f "$bin"
        fi
    done

    [ "$found" = 1 ] || note "no jz binary found in: $candidates"

    for rc in "$HOME/.bashrc" "${ZDOTDIR:-$HOME}/.zshrc" \
        "${XDG_CONFIG_HOME:-$HOME/.config}/fish/config.fish"; do
        strip_block "$rc"
    done

    cache=$(cache_dir)
    if [ -d "$cache" ] && ask_yn "Remove jz's settings and cache ($cache)" y; then
        step "Removing $cache"
        run rm -rf "$cache"
    fi

    step "Done"
    [ "$DRY_RUN" = 1 ] && note "dry run: nothing was changed"
    return 0
}

# ── install ───────────────────────────────────────────────────────────────

do_install() {
    local script_dir src_dir="" dest version minor rest add_alias=0
    local rc existing tmp missing="" server

    # 1. Rust toolchain
    command -v cargo >/dev/null 2>&1 ||
        die "cargo isn't installed. Get Rust first: $(hint_for rust)"

    version=$(cargo --version | awk '{print $2}')
    rest=${version#*.}
    minor=${rest%%.*}
    case "$minor" in '' | *[!0-9]*) minor=0 ;; esac
    if [ "${version%%.*}" = 1 ] && [ "$minor" -lt "$MIN_RUST_MINOR" ]; then
        die "jz needs Rust 1.$MIN_RUST_MINOR or newer, found $version. Update with: rustup update"
    fi

    # 2. Source: this checkout if we're in one, otherwise GitHub.
    script_dir=$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" 2>/dev/null && pwd || true)
    if [ -n "$script_dir" ] && [ -f "$script_dir/Cargo.toml" ] &&
        grep -q '^name = "jz"' "$script_dir/Cargo.toml"; then
        src_dir=$script_dir
    fi

    # 3. Where to put it
    if [ -n "$PREFIX" ]; then
        dest=$PREFIX
    else
        say ""
        say "Where should jz go?"
        note "~/.local/bin needs no sudo. /usr/local/bin is shared by all users and needs sudo."
        dest=$(ask_text "Install folder" "~/.local/bin")
    fi
    dest=$(expand_path "$dest")
    case "$dest" in
        /*) ;;
        *) die "use a full path for the install folder, not: $dest" ;;
    esac
    dest=${dest%/}

    if ! writable "$dest"; then
        SUDO="sudo"
        if [ "$ASSUME_YES" = 1 ]; then
            die "$dest needs sudo; rerun without --yes, or pick a folder you own with --prefix"
        fi
        ask_yn "$dest needs sudo to write. Use sudo for that step" n ||
            die "stopped. Pick a folder you own, like ~/.local/bin"
    fi

    # 4. Something already there?
    if [ -e "$dest/jz" ]; then
        if is_jz "$dest/jz"; then
            ask_yn "jz is already installed in $dest. Replace it" y ||
                die "stopped, nothing changed"
        else
            [ "$ASSUME_YES" = 1 ] && die "$dest/jz exists and isn't jz; not touching it"
            ask_yn "$dest/jz exists and ISN'T jz. Overwrite it anyway" n ||
                die "stopped, nothing changed"
        fi
    fi

    # 5. Optional cat alias
    rc=$(rc_file)
    if [ -z "$rc" ]; then
        note "skipping the cat alias: unknown shell $(shell_name)"
    elif [ -f "$rc" ] && grep -qF "$MARK_BEGIN" "$rc"; then
        note "the cat alias is already in $rc"
    else
        say ""
        note "An alias only changes cat in interactive shells. Scripts still get the real cat."
        if ask_yn "Make cat run jz in $(shell_name)" n; then add_alias=1; fi
    fi

    # 6. Language servers (checked, never installed)
    for server in rust-analyzer pylsp bash-language-server; do
        command -v "$server" >/dev/null 2>&1 || missing="$missing $server"
    done

    # 7. Summary
    say ""
    step "Here's the plan"
    say "  system:     $(os_label)"
    say "  rust:       cargo $version"
    if [ -n "$src_dir" ]; then
        say "  source:     this checkout ($src_dir)"
    else
        say "  source:     $REPO_URL"
    fi
    say "  install to: $dest/jz${SUDO:+ (with sudo)}"
    if [ "$add_alias" = 1 ]; then
        say "  cat alias:  add to $rc (backup kept)"
    else
        say "  cat alias:  no"
    fi
    [ "$DRY_RUN" = 1 ] && say "  ${WARN}dry run: nothing will be changed${RESET}"
    say ""

    ask_yn "Go ahead" y || die "stopped, nothing changed"

    # 8. Build into a temporary folder, then copy the one binary into place.
    step "Building jz (this takes a minute the first time)"
    if [ "$DRY_RUN" = 1 ]; then
        tmp="${TMPDIR:-/tmp}/jz-install.XXXXXX"
    else
        tmp=$(mktemp -d "${TMPDIR:-/tmp}/jz-install.XXXXXX")
        BUILD_DIR=$tmp
        trap 'rm -rf "${BUILD_DIR:-}"' EXIT
    fi
    if [ -n "$src_dir" ]; then
        run cargo install --locked --quiet --path "$src_dir" --root "$tmp"
    else
        run cargo install --locked --quiet --git "$REPO_URL" --root "$tmp"
    fi

    step "Installing to $dest"
    run_priv mkdir -p "$dest"
    run_priv install -m 0755 "$tmp/bin/jz" "$dest/jz"

    if [ "$DRY_RUN" = 0 ]; then
        is_jz "$dest/jz" || die "installed $dest/jz but it doesn't run; please open an issue"
    fi

    # 9. Alias
    if [ "$add_alias" = 1 ]; then
        step "Adding the cat alias to $rc"
        if [ "$DRY_RUN" = 1 ]; then
            note "would append:"
            note "  $MARK_BEGIN"
            note "  $(alias_line)"
            note "  $MARK_END"
        else
            mkdir -p "$(dirname "$rc")"
            [ -f "$rc" ] && cp "$rc" "$rc.jz-bak"
            printf '\n%s\n%s\n%s\n' "$MARK_BEGIN" "$(alias_line)" "$MARK_END" >>"$rc"
            note "open a new terminal, or run: source $rc"
        fi
    fi

    # 10. Follow-ups
    say ""
    if [ "$DRY_RUN" = 1 ]; then
        printf '%s==>%s %sDry run finished. Nothing was changed.%s\n' "$OK" "$RESET" "$BOLD" "$RESET"
    else
        printf '%s==>%s %sjz is installed at %s/jz%s\n' "$OK" "$RESET" "$BOLD" "$dest" "$RESET"
    fi

    if ! on_path "$dest"; then
        warn "$dest isn't on your PATH yet. Add this to your shell config:"
        if [ "$(shell_name)" = fish ]; then
            say "    fish_add_path $dest"
        else
            say "    export PATH=\"$dest:\$PATH\""
        fi
    fi

    existing=$(command -v jz 2>/dev/null || true)
    if [ -n "$existing" ] && [ "$existing" != "$dest/jz" ]; then
        warn "another jz at $existing comes first on your PATH"
    fi

    if [ -n "$missing" ]; then
        say ""
        say "Optional: jz colors more precisely with a language server. Not found:"
        for server in $missing; do
            say "  $server  →  $(hint_for "$server")"
        done
        note "jz works fine without them, using its built-in tree-sitter analyzer."
    fi
}

# ── main ──────────────────────────────────────────────────────────────────

detect_os

if [ "$UNINSTALL" = 1 ]; then
    do_uninstall
else
    do_install
fi
