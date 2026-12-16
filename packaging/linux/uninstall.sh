#!/usr/bin/env bash
set -euo pipefail

if [ "$(id -u)" -ne 0 ] && { [ -f "/usr/local/bin/1807zalo" ] || [ -f "/usr/local/bin/ctdozlite" ]; } && command -v sudo >/dev/null 2>&1; then
    exec sudo bash "$0" "$@"
fi

rm -f /usr/local/bin/1807zalo \
      /usr/local/share/applications/1807zalo.desktop \
      /usr/local/share/icons/hicolor/256x256/apps/1807zalo.png \
      "$HOME/.local/bin/1807zalo" \
      "$HOME/.local/share/applications/1807zalo.desktop" \
      "$HOME/.local/share/icons/hicolor/256x256/apps/1807zalo.png" \
      /usr/local/bin/ctdozlite \
      /usr/local/share/applications/ctdozlite.desktop \
      /usr/local/share/icons/hicolor/256x256/apps/ctdozlite.png \
      "$HOME/.local/bin/ctdozlite" \
      "$HOME/.local/share/applications/ctdozlite.desktop" \
      "$HOME/.local/share/icons/hicolor/256x256/apps/ctdozlite.png"

echo "Đã gỡ cài đặt 1807zalo."
