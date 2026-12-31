#!/bin/sh
# Tests disk.sh on image files; needs no root:  sh linux/installer/common/test-disk.sh
set -eu
. "$(dirname "$0")/disk.sh"
img=$(mktemp)
trap 'rm -f "$img"' EXIT
fail() { echo "FAIL $*"; exit 1; }
windows() {  # a disk as Windows leaves it, after shrinking: a small ESP, its system, then free space
    : > "$img"; truncate -s "$1" "$img"
    printf 'label: gpt\nsize=100MiB, type=uefi\nsize=10GiB, type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7\n' | sfdisk -q "$img" >/dev/null
}

windows 40G
old=$(sfdisk -d "$img" | grep ' : ')
[ "$(esp_partition "$img")" = "${img}1" ] || fail "the ESP is not found"
add_partitions "$img" || fail "no room found on a disk with 30 GiB free"
[ "$(sfdisk -d "$img" | grep ' : ' | head -n 2)" = "$old" ] || fail "the existing partitions changed"
[ "$boot_part" = "${img}3" ] && [ "$root_part" = "${img}4" ] || fail "new partitions: $boot_part $root_part"
sfdisk -V "$img" >/dev/null || fail "the table is not valid"

windows 25G
old=$(sfdisk -d "$img")
! add_partitions "$img" || fail "14 GiB free was accepted"
[ "$(sfdisk -d "$img")" = "$old" ] || fail "a refused disk was changed"
echo "disk.sh: all tests passed"
