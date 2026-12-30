#!/bin/sh
# Installs DimmGlow in a new container of a distribution, starts its programs, and removes it:
#   docker run --rm -v "$PWD:/packages:ro" debian:12 sh /packages/try.sh
# It shows that they start there, not that the lighting works.
set -eu

folder=$(dirname "$0")
package=$(echo "$folder"/dimmglow-*-linux-x86_64.tar.gz)
package=${package%.tar.gz}
. /etc/os-release

fail() {
    echo "error: $*" >&2
    exit 1
}

# The static programs start everywhere.
tar -xzf "$package.tar.gz" -C /tmp
version=$("/tmp/$(basename "$package")/dimmglow" --version)
echo "$PRETTY_NAME: $version"

window=dimmglow-ui
case "$ID" in
debian | ubuntu)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -qq -y --no-install-recommends "$package.deb"
    remove="apt-get purge -qq -y dimmglow"
    screen="apt-get install -qq -y --no-install-recommends xvfb libgl1-mesa-dri"
    ;;
fedora)
    dnf install -q -y "$package.rpm"
    remove="dnf remove -q -y dimmglow"
    screen="dnf install -q -y xorg-x11-server-Xvfb mesa-dri-drivers"
    ;;
opensuse*)
    zypper -q --non-interactive install --allow-unsigned-rpm "$package.rpm"
    remove="zypper -q --non-interactive remove dimmglow"
    screen="zypper -q --non-interactive install xorg-x11-server-Xvfb Mesa-dri"
    ;;
arch)
    # What a desktop has. The AppImage relies on it.
    pacman -Syu -q --noconfirm libxcursor libxi libxkbcommon-x11 mesa wayland
    cp "$package.AppImage" /tmp/DimmGlow.AppImage
    chmod +x /tmp/DimmGlow.AppImage
    # A container cannot open it as a folder.
    window="/tmp/DimmGlow.AppImage --appimage-extract-and-run"
    remove=
    screen="pacman -S -q --noconfirm xorg-server-xvfb"
    ;;
alpine)
    exit 0
    ;;
*)
    fail "no package for $ID"
    ;;
esac

if [ -n "$remove" ]; then
    [ "$(dimmglow --version)" = "$version" ] || fail "the package has another version"
    command -v pkexec xdg-open >/dev/null || fail "the window lacks a program"
fi
# Before the screen brings its own libraries: the window opens these by itself.
for library in libEGL.so.1 libGL.so.1 libX11.so.6 libX11-xcb.so.1 libXcursor.so.1 libXi.so.6 \
    libwayland-client.so.0 libwayland-cursor.so.0 libwayland-egl.so.1 libxkbcommon.so.0 \
    libxkbcommon-x11.so.0; do
    ldconfig -p | grep -q "$library " || fail "$library is missing"
done

$screen
Xvfb :9 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 2
DISPLAY=:9 LIBGL_ALWAYS_SOFTWARE=1 $window &
program=$!
sleep 8
kill -0 "$program" 2>/dev/null || fail "the window closed by itself"
kill "$program"
echo "the window stays open"

if [ -n "$remove" ]; then
    mkdir -p /var/lib/dimmglow
    $remove
    for file in /usr/bin/dimmglow /usr/bin/dimmglow-ui /usr/share/doc/dimmglow /var/lib/dimmglow; do
        [ ! -e "$file" ] || fail "$file is still there"
    done
    echo "nothing is left"
fi
