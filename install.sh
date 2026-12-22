#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OS="$(uname -s)"

echo "Installing Tide ($OS)..."

if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust/Cargo not found. Installing via rustup..."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
  # shellcheck disable=SC1091
  source "$HOME/.cargo/env"
fi

cargo install --path "$ROOT_DIR" --locked --force

BIN_PATH="$HOME/.cargo/bin/tide"
echo "Installed binary to $BIN_PATH"

if [ "$OS" = "Linux" ]; then
  APP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
  ICON_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/scalable/apps"
  mkdir -p "$APP_DIR" "$ICON_DIR"
  if [ -f "$ROOT_DIR/assets/logo.svg" ]; then
    cp "$ROOT_DIR/assets/logo.svg" "$ICON_DIR/tide.svg"
  fi
  cat > "$APP_DIR/tide.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Tide
Comment=Local Strudel live-coding REPL
Exec=$BIN_PATH
Icon=tide
Terminal=false
Categories=AudioVideo;Audio;Music;
EOF
  echo "Installed desktop entry to $APP_DIR/tide.desktop"
fi

echo ""
echo "Checking runtime dependencies:"
if command -v node >/dev/null 2>&1; then
  echo "  [ok] Node.js ($(node -v))"
else
  echo "  [missing] Node.js — needed for JavaScript Strudel patterns (install via your package manager or https://nodejs.org)"
fi

if [ "$OS" = "Linux" ]; then
  if command -v pw-play >/dev/null 2>&1 || command -v paplay >/dev/null 2>&1 || command -v aplay >/dev/null 2>&1 || command -v play >/dev/null 2>&1 || command -v ffplay >/dev/null 2>&1; then
    echo "  [ok] Audio sink available"
  else
    echo "  [missing] Audio sink — install pipewire (pw-play), pulseaudio-utils (paplay), alsa-utils (aplay), sox, or ffmpeg"
  fi
elif [ "$OS" = "Darwin" ]; then
  if command -v play >/dev/null 2>&1 || command -v ffplay >/dev/null 2>&1; then
    echo "  [ok] Audio sink available"
  else
    echo "  [missing] Audio sink — run: brew install sox  (or: brew install ffmpeg)"
  fi
fi

echo ""
echo "Done! Run 'tide' to launch."
