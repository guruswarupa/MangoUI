# The Arch parts of mango-install (sourced by it).
chroot_run() { arch-chroot "$target" "$@"; }

# Take out what only the live system needs.
rm -f "$target/etc/mkinitcpio.conf.d/archiso.conf" "$target/etc/sudoers.d/00-live" "$target/etc/greetd/config.toml" \
      "$target/etc/sysusers.d/mango-live.conf" "$target/etc/tmpfiles.d/mango-live.conf" \
      "$target/etc/mango/autostart.d/installer" "$target/usr/local/bin/mango-installer" "$target/usr/local/bin/mango-install" \
      "$target/usr/local/bin/mango-live-session" "$target/usr/share/applications/org.mango.installer.desktop" \
      "$target/etc/systemd/journald.conf.d/volatile-storage.conf" "$target/etc/systemd/logind.conf.d/do-not-suspend.conf" \
      "$target/etc/polkit-1/rules.d/49-mango-live.rules" "$target/etc/pacman.d/hooks/zz-mango-fonts.hook" \
      "$target/etc/systemd/system/systemd-firstboot.service"
rm -rf "$target/usr/local/lib/mango-install"
# NVIDIA's driver travels on the stick as packages, not installed: it would leave older cards without a driver.
if [ "$nvidia" = yes ]; then
    cp -r "$target/usr/local/share/mango-install/nvidia" "$target/var/tmp/nvidia"
fi
rm -rf "$target/usr/local/share/mango-install"
if id mango >/dev/null 2>&1; then chroot_run userdel -rf mango >/dev/null 2>&1 || true; fi
: > "$target/etc/machine-id"

# The live image carries no kernel in /boot: take it from the USB stick and write the usual preset.
cp "$media/arch/boot/x86_64/vmlinuz-linux" "$target/boot/vmlinuz-linux"
cat > "$target/etc/mkinitcpio.d/linux.preset" <<'PRESET'
ALL_kver="/boot/vmlinuz-linux"
PRESETS=('default')
default_image="/boot/initramfs-linux.img"
PRESET

# Only those that are there: a name missing from the image must not stop the installation.
remove_packages() {
    present=$(chroot_run pacman -Qq "$@" 2>/dev/null) || true
    # shellcheck disable=SC2086  # a list of package names
    [ -z "$present" ] || chroot_run pacman -Rns --noconfirm $present >/dev/null 2>&1 || {
        # one is needed by something that stays: take out the others
        for package in $present; do chroot_run pacman -Rns --noconfirm "$package" >/dev/null 2>&1 || true; done
    }
}

setup_packages() {
    if [ "$nvidia" = yes ]; then
        chroot_run sh -c 'pacman -U --noconfirm --needed /var/tmp/nvidia/*.pkg.tar.zst' >/dev/null \
            || echo "WARNING NVIDIA's driver could not be installed; the built-in one is used"
        rm -rf "$target/var/tmp/nvidia"
    fi
    # Printers on the network are found by name.
    grep -q mdns_minimal "$target/etc/nsswitch.conf" || sed -i 's/^\(hosts:.*\)resolve/\1mdns_minimal [NOTFOUND=return] resolve/' "$target/etc/nsswitch.conf"
    chroot_run pacman-key --init >/dev/null 2>&1
    chroot_run pacman-key --populate archlinux >/dev/null 2>&1
    grep -q '^\[mango\]' "$target/etc/pacman.conf" || cat >> "$target/etc/pacman.conf" <<'REPO'

[mango]
SigLevel = Optional TrustAll
Server = https://guruswarupa.github.io/MangoUI/linux/arch
REPO
}

setup_boot() {
    root_uuid=$(blkid -s UUID -o value "$root_part")
    if [ "$encrypt" = yes ]; then
        sed -i -E '/^HOOKS=/ s/\bfilesystems\b/sd-encrypt filesystems/' "$target/etc/mkinitcpio.conf"
        root_opts="rd.luks.name=$root_uuid=mango-root root=/dev/mapper/mango-root rw"
    else
        root_opts="root=UUID=$root_uuid rw"
    fi
    # Next to another system the boot loader shares its EFI partition, too small for kernels: those are on /boot.
    if [ "$mode" = alongside ]; then
        chroot_run bootctl --esp-path=/efi --boot-path=/boot install >/dev/null 2>&1
        wait=5
    else
        chroot_run bootctl --esp-path=/boot install >/dev/null 2>&1
        wait=0
    fi
    mkdir -p "$target/boot/loader/entries" "$target$esp_mount/loader"
    printf 'default mango.conf\ntimeout %s\neditor no\n' "$wait" > "$target$esp_mount/loader/loader.conf"
    cat > "$target/boot/loader/entries/mango.conf" <<ENTRY
title   Mango OS (Arch)
linux   /vmlinuz-linux
initrd  /initramfs-linux.img
options $root_opts
ENTRY
    chroot_run mkinitcpio -P >/dev/null
    # Network, sound, Bluetooth and printing.
    chroot_run systemctl enable NetworkManager bluetooth >/dev/null 2>&1
    chroot_run systemctl enable cups.socket avahi-daemon >/dev/null 2>&1 || echo "WARNING printing could not be turned on"
    # For the apps that were kept.
    [ ! -e "$target/usr/lib/systemd/system/docker.socket" ] || chroot_run systemctl enable docker.socket >/dev/null 2>&1
    [ ! -e "$target/usr/lib/systemd/system/cronie.service" ] || chroot_run systemctl enable cronie >/dev/null 2>&1
}
