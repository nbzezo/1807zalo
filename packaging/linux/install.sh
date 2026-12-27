#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if [ "$(id -u)" -eq 0 ]; then
    BIN_DIR="/usr/local/bin"
    APP_DIR="/usr/local/share/applications"
    ICON_DIR="/usr/local/share/icons/hicolor/256x256/apps"
elif command -v sudo >/dev/null 2>&1; then
    echo "Cài đặt 1807zalo vào /usr/local/bin (yêu cầu quyền sudo)..."
    exec sudo bash "$0" "$@"
else
    BIN_DIR="$HOME/.local/bin"
    APP_DIR="$HOME/.local/share/applications"
    ICON_DIR="$HOME/.local/share/icons/hicolor/256x256/apps"
fi

mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR"

install -m 755 "$SCRIPT_DIR/1807zalo" "$BIN_DIR/1807zalo"
install -m 644 "$SCRIPT_DIR/1807zalo.desktop" "$APP_DIR/1807zalo.desktop"
install -m 644 "$SCRIPT_DIR/1807zalo.png" "$ICON_DIR/1807zalo.png"

# Remove the launcher of the app's former name so the menu does not list it twice.
rm -f "$BIN_DIR/ctdozlite" "$APP_DIR/ctdozlite.desktop" "$ICON_DIR/ctdozlite.png"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi

missing="$(ldd "$BIN_DIR/1807zalo" 2>/dev/null | awk '/not found/ { print $1 }' | sort -u | paste -sd' ' -)" || true
if [ -n "$missing" ]; then
    echo "Máy còn thiếu thư viện: $missing"
    echo "Hãy cài bằng trình quản lý gói của máy rồi mở lại ứng dụng."
fi

echo "Đã cài đặt thành công 1807zalo tại $BIN_DIR/1807zalo"
echo "Chạy ứng dụng bằng lệnh: 1807zalo (hoặc mở từ menu ứng dụng)."
