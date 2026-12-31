#!/bin/sh
# Builds mango_<version>_<arch>.deb from an already built tree (cargo build --release --workspace).
#   usage: build-deb.sh VERSION [OUTDIR]
set -e
here=$(cd "$(dirname "$0")" && pwd)
version=${1:?usage: build-deb.sh VERSION [OUTDIR]}
out=${2:-.}
deb_version=$(echo "$version" | tr '-' '~')-1
arch=$(dpkg --print-architecture)
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT

PROFILE=release sh "$here/../stage.sh" "$root"
mkdir -p "$root/DEBIAN"
size=$(du -sk "$root/usr" | cut -f1)
# Everything the desktop uses is a dependency, so installing Mango OS is enough to use it.
cat > "$root/DEBIAN/control" <<CONTROL
Package: mango-os
Replaces: pearui
Breaks: pearui (<< $deb_version)
Provides: mango
Version: $deb_version
Section: x11
Priority: optional
Architecture: $arch
Installed-Size: $size
Maintainer: Mango OS <https://github.com/guruswarupa/MangoUI>
Homepage: https://github.com/guruswarupa/MangoUI
Depends: libgtk-4-1 (>= 4.12), libgtk4-layer-shell0, libvte-2.91-gtk4-0, cage, sway, greetd, plymouth, dbus-user-session, libxkbcommon0, libegl1, libgles2, libwayland-client0, librsvg2-common, pciutils, wl-clipboard, playerctl, brightnessctl, grim, slurp, pipewire-pulse, wireplumber, network-manager, bluez, curl, zip, unzip, libarchive-tools, polkitd | policykit-1, libpolkit-agent-1-0, xdg-desktop-portal-gtk, udisks2, poppler-utils, gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, gstreamer1.0-libav, fonts-inter, fonts-noto-core, fonts-noto-cjk, fonts-noto-color-emoji, papirus-icon-theme, adwaita-icon-theme
Description: Mango OS, a macOS-style desktop
 A Wayland desktop with its own compositor, a menu bar, a Dock with window
 previews, All Apps, Finder, Terminal, Control Center, notifications, Stage
 Manager and system settings. Choose "Mango OS" at the login screen.
CONTROL
cat > "$root/DEBIAN/postinst" <<'POSTINST'
#!/bin/sh
[ "$1" = configure ] && /usr/lib/mango/migrate system || true
POSTINST
chmod 755 "$root/DEBIAN/postinst"
mkdir -p "$out"
dpkg-deb --root-owner-group --build "$root" "$out/mango-os_${deb_version}_${arch}.deb"

# The old package name, now empty, so that `apt upgrade` brings existing installs over.
old="$root.old"
mkdir -p "$old/DEBIAN"
cat > "$old/DEBIAN/control" <<CONTROL
Package: pearui
Version: $deb_version
Section: oldlibs
Priority: optional
Architecture: all
Maintainer: Mango OS <https://github.com/guruswarupa/MangoUI>
Depends: mango-os (>= $deb_version)
Description: PearUI is now Mango OS
 This empty package can be removed.
CONTROL
dpkg-deb --root-owner-group --build "$old" "$out/pearui_${deb_version}_all.deb"
rm -rf "$old"
