#!/bin/bash
# Builds the Mango OS (Arch) live installer ISO from this checkout. Run as your own user on Arch:
#   linux/installer/arch/build.sh VERSION [OUTDIR]
# Needs archiso and the build dependencies of the mango-os package. mkarchiso itself needs root and asks for it.
set -euo pipefail
version=${1:?usage: build.sh VERSION [OUTDIR]}
here=$(cd "$(dirname "$0")" && pwd)
linux=$(cd "$here/../.." && pwd)
out=${2:-$PWD/out}
work=${WORK:-$HOME/.cache/mango-iso}
target=${CARGO_TARGET_DIR:-$work/target}
releng=/usr/share/archiso/configs/releng
mkdir -p "$out" "$work/repo" "$target"
out=$(cd "$out" && pwd)

# 1. The mango-os package of this checkout, in a repository of its own.
src=$work/src
rm -rf "$src"
mkdir -p "$src/linux"
tar -C "$linux" --exclude=./target -cf - . | tar -C "$src/linux" -xf -
for f in "$src"/linux/*/Cargo.toml; do sed -i "0,/^version = \".*\"/s//version = \"$version\"/" "$f"; done
ln -s "$target" "$src/linux/target"
rm -f "$work"/repo/*
(cd "$src/linux/packaging/arch" && env -u CARGO_TARGET_DIR MANGO_VERSION="$version" PKGDEST="$work/repo" BUILDDIR="$work/makepkg" makepkg -f --nodeps --noconfirm)
# Packages that are not in Arch's repositories, from the recipes kept (and checksummed) here.
# Built once for each version of a recipe: compiling them is slow.
for recipe in "$here"/pkgs/*/; do
    built=$work/pkgcache/$(sha256sum "$recipe/PKGBUILD" | cut -c1-16)
    if ! ls "$built"/*.pkg.tar.zst >/dev/null 2>&1; then
        rm -rf "$work/aur"
        cp -r "$recipe" "$work/aur"
        (cd "$work/aur" && env -u CARGO_TARGET_DIR PKGDEST="$built" makepkg -f --nodeps --noconfirm)
        rm -f "$built"/*-debug-*
    fi
    cp "$built"/*.pkg.tar.zst "$work/repo/"
done
rm -f "$work"/repo/*-debug-*
repo-add -q "$work/repo/mangoiso.db.tar.gz" "$work"/repo/*.pkg.tar.zst
(cd "$src/linux" && env -u CARGO_TARGET_DIR cargo build --release -q -p mango-installer)

# 2. The ISO's description: Arch's own boot set-up, our packages and files.
profile=$work/profile
rm -rf "$profile"
mkdir -p "$profile"
cp -r "$releng/efiboot" "$releng/pacman.conf" "$profile/"
rm -f "$profile"/efiboot/loader/entries/0[23]*
sed -i "s/Arch Linux install medium/Mango OS (Arch) live/" "$profile"/efiboot/loader/entries/01*
sed -i 's/^timeout .*/timeout 3/; s/^beep .*/beep off/' "$profile/efiboot/loader/loader.conf"
cp -r "$here/airootfs" "$profile/"
a=$profile/airootfs
mkdir -p "$a/etc/mkinitcpio.conf.d" "$a/etc/pacman.d/hooks"
cp "$releng/airootfs/etc/mkinitcpio.conf.d/archiso.conf" "$a/etc/mkinitcpio.conf.d/"
sed -i 's/ archiso_pxe_[a-z]*//g; s/ memdisk//' "$a/etc/mkinitcpio.conf.d/archiso.conf"   # neither network nor BIOS (memdisk) boot
cp "$releng/airootfs/etc/pacman.d/hooks/uncomment-mirrors.hook" "$a/etc/pacman.d/hooks/"
cp "$releng/airootfs/etc/shadow" "$releng/airootfs/etc/passwd" "$a/etc/"
sed -i 's|/usr/bin/zsh|/usr/bin/bash|' "$a/etc/passwd"   # releng's root shell is not on this image
install -m755 "$here/../common/mango-install" "$a/usr/local/bin/mango-install"
install -m755 "$target/release/mango-installer" "$a/usr/local/bin/mango-installer"
install -m644 "$here/distro.sh" "$a/usr/local/lib/mango-install/distro.sh"
install -m644 "$here/../common/disk.sh" "$a/usr/local/lib/mango-install/disk.sh"
# NVIDIA's driver: carried as packages for the installer, matching the kernel on this image.
nvidia=$a/usr/local/share/mango-install/nvidia
mkdir -p "$nvidia" "$work/nvdb"
fakeroot pacman --config "$releng/pacman.conf" --dbpath "$work/nvdb" --cachedir "$nvidia" --logfile "$work/nvdb/log" \
    --disable-sandbox --noconfirm -Syw -dd nvidia-open nvidia-utils egl-wayland egl-wayland2 egl-gbm egl-x11 eglexternalplatform >/dev/null
rm -f "$nvidia"/*.sig
grep -v '^#' "$here/packages" > "$profile/packages.x86_64"
# The apps the installer offers are all on the image; it removes the ones left unticked.
awk -F'|' '!/^#/ && NF == 5 && $2 ~ /iso/ { n = split($3, p, " "); for (i = 1; i <= n; i++) print p[i] }' "$here/apps" >> "$profile/packages.x86_64"
install -m644 "$here/apps" "$a/usr/local/lib/mango-install/apps"
cat >> "$profile/pacman.conf" <<REPO

[mangoiso]
SigLevel = Optional TrustAll
Server = file://$work/repo
REPO
cat > "$profile/profiledef.sh" <<DEF
iso_name="mangoos-arch"
iso_label="MANGO_ARCH"
iso_publisher="Mango OS <https://github.com/guruswarupa/MangoUI>"
iso_application="Mango OS live installer (Arch)"
iso_version="$version"
install_dir="arch"
bootmodes=('uefi.systemd-boot')
pacman_conf="pacman.conf"
airootfs_image_type="squashfs"
airootfs_image_tool_options=('-comp' 'zstd' '-Xcompression-level' '15' '-b' '1M')
file_permissions=(
  ["/etc/shadow"]="0:0:400"
  ["/etc/sudoers.d/00-live"]="0:0:440"
  ["/usr/local/bin/mango-install"]="0:0:755"
  ["/usr/local/bin/mango-installer"]="0:0:755"
  ["/usr/local/bin/mango-live-session"]="0:0:755"
  ["/etc/mango/autostart.d/installer"]="0:0:755"
)
DEF

# 3. The image.
root=sudo
[ -t 0 ] || root=pkexec
$root sh -c "rm -rf '$work/iso-work' && mkarchiso -v -w '$work/iso-work' -o '$out' '$profile' && rm -rf '$work/iso-work' && chown -R $(id -u):$(id -g) '$out'"
(cd "$out" && sha256sum ./*.iso > SHA256SUMS)
ls -lh "$out"
