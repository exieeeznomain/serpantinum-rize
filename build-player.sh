#!/bin/sh
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/rize-build}"
cargo build --manifest-path player/Cargo.toml --release --locked
dir="${XDG_DATA_HOME:-$HOME/.local/share}/votify-dock"
mkdir -p "$dir"
install -m755 "$CARGO_TARGET_DIR/release/votify-dock" "$dir/votify-dock.new"
mv "$dir/votify-dock.new" "$dir/votify-dock"
install -m644 player/assets/INTER_LICENSE.txt "$dir/INTER_LICENSE.txt"
