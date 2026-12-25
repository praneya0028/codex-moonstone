#!/bin/sh
# Builds Moonstone and puts it in ~/.local/bin. Set MOONSTONE_BIN for another folder.
set -e
cd "$(dirname "$0")"
bin=${MOONSTONE_BIN:-$HOME/.local/bin}

command -v cargo >/dev/null || { echo "Moonstone is built with Rust. Get it at https://rustup.rs"; exit 1; }
cargo build --release --locked
out=${CARGO_TARGET_DIR:-target}/release
mkdir -p "$bin"

# A running program must not be overwritten, so new files are moved into place.
put() { cp "$1" "$bin/.$2.new" && mv "$bin/.$2.new" "$bin/$2"; }
put "$out/moonstone" moonstone

major=$(sw_vers -productVersion 2>/dev/null | cut -d. -f1)
if [ "${major:-0}" -ge 26 ] && command -v swiftc >/dev/null; then
  swiftc -parse-as-library -O voice/moonstone-voice.swift -o "$out/moonstone-voice"
  put "$out/moonstone-voice" moonstone-voice
else
  echo "Voice needs macOS 26 and the Xcode command line tools. Everything else works without it."
fi

echo "Installed $("$bin/moonstone" --version | head -1) in $bin"
case ":$PATH:" in *":$bin:"*) ;; *) echo "Add $bin to your PATH to use it." ;; esac
command -v codex >/dev/null || echo "Next, install Codex: npm install -g @openai/codex"
echo "Start it with: moonstone"
