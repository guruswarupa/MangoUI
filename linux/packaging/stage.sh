#!/bin/sh
# Puts everything Mango OS installs under DESTDIR (the same layout for every package):
#   usage: stage.sh DESTDIR            (PROFILE=release by default; PROFILE=debug for a development build)
set -e
here=$(cd "$(dirname "$0")" && pwd)
linux=$(cd "$here/.." && pwd)
dest=${1:?usage: stage.sh DESTDIR}
profile=${PROFILE:-release}
bins="mango-wm mango-bar mango-wallpaper mango-dock mango-launcher mango-settings mango-search mango-clipd mango-terminal mango-system mango-finder mango-notify mango-stage mango-genie mango-snap mango-activity mango-lock mango-greeter mango-mission mango-shelf mango-snapassist mango-widgets mango-preview mango-player mango-polkit"

install -d "$dest/usr/bin" "$dest/usr/lib/mango" "$dest/usr/share/mango" "$dest/usr/share/wayland-sessions" "$dest/usr/share/doc/mango"
for b in $bins; do
    install -m755 "$linux/target/$profile/$b" "$dest/usr/bin/$b"
done
cp -r "$linux/assets" "$dest/usr/share/mango/assets"
# The icon font the menu bar and panels draw with: fontconfig has to know it, or every icon shows as an empty box.
install -d "$dest/usr/share/fonts/mango"
install -m644 "$linux"/assets/fonts/*.ttf "$dest/usr/share/fonts/mango/"
install -m755 "$here/common/mango-session" "$dest/usr/bin/mango-session"
install -m755 "$here/common/mango-migrate" "$dest/usr/lib/mango/migrate"
install -m755 "$here/common/mango-session-inner" "$dest/usr/lib/mango/session-inner"
install -m644 "$here/common/mango.desktop" "$dest/usr/share/wayland-sessions/mango.desktop"
# The Terminal is pinned to the Dock from the first start, so its menu entry cannot wait until it has been run once.
install -D -m644 "$here/common/org.mango.terminal.desktop" "$dest/usr/share/applications/org.mango.terminal.desktop"
install -D -m644 "$here/common/mango-portals.conf" "$dest/usr/share/xdg-desktop-portal/mango-portals.conf"
# Preview and Player, and their being what opens pictures, videos and music inside Mango OS.
for a in preview player; do
    install -m644 "$here/common/org.mango.$a.desktop" "$dest/usr/share/applications/org.mango.$a.desktop"
done
install -m644 "$here/common/mango-mimeapps.list" "$dest/usr/share/applications/mango-mimeapps.list"
# The boot animation (Plymouth) and the login screen (greetd): installed, and turned on with `mango-boot-setup`.
install -d "$dest/usr/share/plymouth/themes/mango"
install -m644 "$here"/plymouth/mango/* "$dest/usr/share/plymouth/themes/mango/"
install -m644 "$here/common/greetd.toml" "$dest/usr/share/mango/greetd.toml"
install -m755 "$here/common/mango-boot-setup" "$dest/usr/bin/mango-boot-setup"
for f in LICENSE LICENSE.md LICENSE.txt; do
    [ -f "$linux/../$f" ] && install -m644 "$linux/../$f" "$dest/usr/share/doc/mango/$f"
done
exit 0
