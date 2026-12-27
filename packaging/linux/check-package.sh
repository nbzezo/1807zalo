#!/usr/bin/env bash
# Install one Linux package on a clean system and check that both frontends stay open.
# Runs as root in a throwaway container: check-package.sh <package file>
set -euo pipefail

package="$1"
program=1807zalo

if command -v apt-get >/dev/null 2>&1; then
    # The security archive of Debian 11 is gone.
    sed -i '/bullseye-security/d' /etc/apt/sources.list 2>/dev/null || true
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    screen=(xvfb xauth mesa-vulkan-drivers libgl1-mesa-dri)
    case "$package" in
        *.deb) apt-get install -y -qq --no-install-recommends "$package" ;;
        # What a desktop has; not the X11 half of xkbcommon, which the AppImage brings along.
        *) screen+=(libasound2 libx11-6 libxcursor1 libxi6 libxcb1 libgl1 libegl1 libstdc++6) ;;
    esac
else
    dnf install -y -q --setopt=install_weak_deps=False "$package"
    screen=(xorg-x11-server-Xvfb xorg-x11-xauth mesa-vulkan-drivers mesa-dri-drivers)
fi

if [[ "$package" == *.AppImage ]]; then
    cp "$package" /tmp/app.AppImage
    chmod +x /tmp/app.AppImage
    (cd /tmp && ./app.AppImage --appimage-extract >/dev/null)
    program=/tmp/squashfs-root/AppRun
    binary=/tmp/squashfs-root/usr/bin/1807zalo
else
    binary="$(command -v 1807zalo)"
fi

# Before the screen is installed, so that a dependency it brings does not hide a missing one.
if [[ "$package" != *.AppImage ]] && ldd "$binary" | grep 'not found'; then
    echo "ERROR: the package does not ask for every library the program needs"
    exit 1
fi

if command -v apt-get >/dev/null 2>&1; then
    apt-get install -y -qq --no-install-recommends "${screen[@]}"
else
    dnf install -y -q "${screen[@]}"
fi
if ldd "$binary" | grep 'not found'; then
    echo "ERROR: a library is missing"
    exit 1
fi

"$program" --version
export LIBGL_ALWAYS_SOFTWARE=1
for frontend in --gui --gpui; do
    data="$(mktemp -d)"
    status=0
    timeout 20 xvfb-run -a -s '-screen 0 1280x800x24' "$program" "$frontend" --data-dir "$data" >"$data/out" 2>&1 || status=$?
    # 124: still open when the time was up.
    if [ "$status" -ne 124 ]; then
        echo "ERROR: $frontend ended by itself with $status"
        tail -n 40 "$data/out"
        exit 1
    fi
    echo "$frontend stays open"
done
