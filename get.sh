#!/bin/sh
# Installs or updates Moonstone without building it. Set MOONSTONE_BIN for another folder than ~/.local/bin.
set -eu
from=${MOONSTONE_FROM:-https://github.com/praneya0028/codex-moonstone/releases/latest/download}
bin=${MOONSTONE_BIN:-$HOME/.local/bin}
case "$bin" in /*) ;; *) bin=$PWD/$bin ;; esac
stop() { echo "$1" >&2; exit 1; }

case "$(uname -s) $(uname -m)" in
  "Darwin arm64") name=macos-arm64 ;;
  "Darwin x86_64") name=macos-x64 ;;
  "Linux x86_64") name=linux-x64 ;;
  "Linux aarch64" | "Linux arm64") name=linux-arm64 ;;
  *) stop "There is no ready program for $(uname -s) $(uname -m). Build it instead: https://github.com/praneya0028/codex-moonstone#build-it-yourself" ;;
esac

shell=${SHELL:-/bin/sh}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
file=moonstone-$name.tar.gz
echo "Getting Moonstone for $name"
curl -fsSL "$from/$file" -o "$work/$file" || stop "Could not download $from/$file"
curl -fsSL "$from/$file.sha256" -o "$work/$file.sha256" || stop "Could not download the checksum"

# What arrived has to be what was built.
cd "$work"
if command -v shasum >/dev/null; then shasum -a 256 -c "$file.sha256" >/dev/null 2>&1; else sha256sum -c "$file.sha256" >/dev/null 2>&1; fi ||
  stop "The download is damaged. Nothing was installed."
tar -xzf "$file"
case "$(./moonstone --version 2>/dev/null | head -1)" in "moonstone "*) ;; *) stop "This program does not start here. Nothing was installed." ;; esac

# A running program must not be overwritten, so new files are moved into place.
mkdir -p "$bin"
for part in moonstone moonstone-voice; do
  [ -f "$part" ] || continue
  cp "$part" "$bin/.$part.new"
  chmod 755 "$bin/.$part.new"
  mv "$bin/.$part.new" "$bin/$part"
done

echo "Installed $("$bin/moonstone" --version 2>/dev/null | head -1) in $bin"
case ":$PATH:" in *":$bin:"*) ;; *) echo "Add it to your PATH: echo 'export PATH=\"$bin:\$PATH\"' >> ~/.${shell##*/}rc" ;; esac
command -v codex >/dev/null || echo "Next, install Codex: npm install -g @openai/codex"
echo "Start it with: moonstone"
