#!/usr/bin/env bash
# Sourced by the release scripts: keeps the builder's own paths (home folder, checkout, cargo
# cache) out of the binary. Panic messages and debug info would otherwise carry them.
_nk_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
_nk_cargo="${CARGO_HOME:-$HOME/.cargo}"
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$_nk_root=. --remap-path-prefix=$_nk_cargo=cargo --remap-path-prefix=$HOME=~"
unset _nk_root _nk_cargo
