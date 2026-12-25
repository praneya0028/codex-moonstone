#!/bin/sh
# Compares moonstone with plain codex, screen by screen and request by request. Costs nothing and sends nothing.
set -e
cd "$(dirname "$0")"
[ -d node_modules ] || npm install --no-audit --no-fund --silent
chmod +x node_modules/node-pty/prebuilds/*/spawn-helper 2>/dev/null || true
exec node check.mjs "${MOONSTONE:-$(command -v moonstone)}" "$@"
