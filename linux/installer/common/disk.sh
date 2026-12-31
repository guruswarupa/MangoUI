# Partitioning for mango-install (sourced by it). Works on a disk or, for testing, an image file.
ESP_TYPE=C12A7328-F81F-11D2-BA4B-00A0C93EC93B
XBOOTLDR_TYPE=BC13C2FF-59E6-4262-A352-B275FD6F7172

# Room needed to install next to another system, in bytes.
NEEDED_FREE=20000000000

# The partition devices of a disk, one per line.
partitions() { sfdisk -d "$1" 2>/dev/null | awk '$2 == ":" { print $1 }'; }

# The first EFI system partition of a GPT disk, or nothing.
esp_partition() { sfdisk -d "$1" 2>/dev/null | awk -v t="type=$ESP_TYPE," '$2 == ":" && toupper($0) ~ toupper(t) { print $1; exit }'; }

# The largest unpartitioned stretch of a disk: "start sectors sector-size", or nothing.
largest_free() {
    LC_ALL=C sfdisk -F "$1" 2>/dev/null | awk '
        /^Units:/ { size = $(NF - 1) }
        $1 == "Start" { table = 1; next }
        table && $3 + 0 > most { start = $1; most = $3 }
        END { if (most) printf "%.0f %.0f %d\n", start, most, size }'
}

# Adds a 1 GiB boot partition and a root partition in the largest free stretch, touching nothing else. Sets $boot_part
# and $root_part. Fails, changing nothing, if there is not enough room.
add_partitions() {
    set -- "$1" $(largest_free "$1")
    [ $# = 4 ] && [ $(($3 * $4)) -ge "$NEEDED_FREE" ] || return 1
    start=$(((($2 + 2047) / 2048) * 2048))
    sectors=$((($3 - (start - $2)) / 2048 * 2048))
    boot=$((1073741824 / $4))
    before=$(partitions "$1")
    printf 'start=%s, size=%s, type=%s\nstart=%s, size=%s, type=linux\n' "$start" "$boot" "$XBOOTLDR_TYPE" \
        $((start + boot)) $((sectors - boot)) | sfdisk -q --append --no-reread "$1" >/dev/null || return 1
    boot_part= root_part=
    for p in $(partitions "$1"); do
        echo "$before" | grep -qxF "$p" && continue
        if sfdisk -d "$1" | grep -F "$p :" | grep -qi "type=$XBOOTLDR_TYPE"; then boot_part=$p; else root_part=$p; fi
    done
    [ -n "$boot_part" ] && [ -n "$root_part" ]
}
