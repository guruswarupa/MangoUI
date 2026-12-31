//! What the installer asks for, checked the same way `mango-install` checks it, and the disks it may offer.

#[derive(Debug, Clone, PartialEq)]
pub struct Disk {
    pub path: String,
    pub bytes: u64,
    pub model: String,
}

/// An app the installer offers to keep or leave out.
#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub on: bool,
    /// Downloaded from Flathub while installing, instead of being on the live USB.
    pub download: bool,
    /// Its first package or Flathub id, which names it to `mango-install`.
    pub id: String,
    pub group: String,
    pub name: String,
}

/// The offered apps, from lines of `on|off | iso|flathub | packages | group | name`.
pub fn apps(text: &str) -> Vec<App> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('|').map(str::trim).collect();
            let [on, source, packages, group, name] = f[..] else { return None };
            Some(App { on: on == "on", download: source == "flathub", id: packages.split_whitespace().next()?.into(), group: group.into(), name: name.into() })
        })
        .collect()
}

/// The languages Mango OS speaks, and the system locale for each.
pub const LANGUAGES: [(&str, &str); 17] = [
    ("English", "en_US.UTF-8"), ("Português (Brasil)", "pt_BR.UTF-8"), ("Español", "es_ES.UTF-8"), ("Français", "fr_FR.UTF-8"),
    ("Deutsch", "de_DE.UTF-8"), ("Italiano", "it_IT.UTF-8"), ("日本語", "ja_JP.UTF-8"), ("한국어", "ko_KR.UTF-8"),
    ("简体中文", "zh_CN.UTF-8"), ("Русский", "ru_RU.UTF-8"), ("हिन्दी", "hi_IN.UTF-8"), ("Türkçe", "tr_TR.UTF-8"),
    ("Nederlands", "nl_NL.UTF-8"), ("Polski", "pl_PL.UTF-8"), ("Bahasa Indonesia", "id_ID.UTF-8"), ("Tiếng Việt", "vi_VN.UTF-8"),
    ("עברית", "he_IL.UTF-8"),
];

/// Whether NVIDIA's open driver runs this graphics chip (PCI device id): Turing, the GTX 16 and RTX 20 series, and newer.
pub fn nvidia_supported(device: u32) -> bool {
    device >= 0x1e00
}

/// What `sfdisk -F` and `sfdisk -d` say about installing next to what is on a disk: the bytes of the largest
/// unpartitioned stretch, and whether there is an EFI system partition.
pub fn room(free: &str, table: &str) -> (u64, bool) {
    let sector: u64 = free.lines().find(|l| l.starts_with("Units:")).and_then(|l| l.split_whitespace().rev().nth(1)?.parse().ok()).unwrap_or(512);
    let largest = free.lines().skip_while(|l| !l.trim_start().starts_with("Start")).skip(1).filter_map(|l| l.split_whitespace().nth(2)?.parse::<u64>().ok()).max().unwrap_or(0);
    (largest * sector, table.to_ascii_uppercase().contains("TYPE=C12A7328-F81F-11D2-BA4B-00A0C93EC93B"))
}

/// Free space needed to install next to another system, as in `disk.sh`.
pub const ALONGSIDE: u64 = 20_000_000_000;

pub const SMALLEST: u64 = 17_000_000_000;

/// The value of `key` in one line of `lsblk -P` output.
fn field<'a>(line: &'a str, key: &str) -> &'a str {
    let start = format!("{key}=\"");
    line.split_once(&start).and_then(|(_, rest)| rest.split_once('"')).map_or("", |(v, _)| v)
}

/// The disks that can be installed to, from `lsblk -dnbP -o NAME,SIZE,MODEL,TYPE,RO`, leaving out `live` (the stick).
pub fn disks(lsblk: &str, live: &str) -> Vec<Disk> {
    lsblk
        .lines()
        .filter(|l| field(l, "TYPE") == "disk" && field(l, "RO") == "0" && field(l, "NAME") != live)
        .filter_map(|l| {
            let (name, bytes) = (field(l, "NAME"), field(l, "SIZE").parse().ok()?);
            let model = field(l, "MODEL").trim();
            (bytes >= SMALLEST && !name.starts_with("zram")).then(|| Disk {
                path: format!("/dev/{name}"),
                bytes,
                model: if model.is_empty() { "Disk".into() } else { model.into() },
            })
        })
        .collect()
}

pub fn valid_user(name: &str) -> bool {
    let mut chars = name.chars();
    name != "root"
        && name.len() <= 31
        && chars.next().is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

pub fn valid_host(name: &str) -> bool {
    name.len() <= 63 && name.starts_with(|c: char| c.is_ascii_alphanumeric()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// A user name suggested from the full name.
pub fn user_from(full: &str) -> String {
    full.split_whitespace().next().unwrap_or("").to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_big_enough_disks_other_than_the_stick_are_offered() {
        let out = r#"NAME="sda" SIZE="32000000000" MODEL="USB Stick" TYPE="disk" RO="0"
NAME="nvme0n1" SIZE="512000000000" MODEL="SK hynix" TYPE="disk" RO="0"
NAME="sr0" SIZE="20000000000" MODEL="DVD" TYPE="rom" RO="0"
NAME="sdb" SIZE="8000000000" MODEL="Small" TYPE="disk" RO="0"
NAME="zram0" SIZE="32000000000" MODEL="" TYPE="disk" RO="0""#;
        let found = disks(out, "sda");
        assert_eq!(found, vec![Disk { path: "/dev/nvme0n1".into(), bytes: 512_000_000_000, model: "SK hynix".into() }]);
    }

    #[test]
    fn names_are_checked() {
        assert!(valid_user("guru") && valid_user("a_b-2"));
        assert!(!valid_user("root") && !valid_user("Guru") && !valid_user("2x") && !valid_user(""));
        assert!(valid_host("mango-pc") && !valid_host("-x") && !valid_host("a b"));
        assert_eq!(user_from("Guru Swarupa"), "guru");
    }

    #[test]
    fn the_offered_apps_are_read_and_a_browser_is_ticked() {
        let list = apps(include_str!("../../installer/arch/apps"));
        assert!(list.iter().any(|a| a.id == "firefox" && a.on && !a.download));
        assert!(list.iter().any(|a| a.id == "artcraft-launcher" && !a.download));
        // Browsers that may not be redistributed are never put on the ISO.
        for id in ["com.google.Chrome", "com.microsoft.Edge", "com.opera.Opera", "com.vivaldi.Vivaldi"] {
            assert!(list.iter().any(|a| a.id == id && a.download));
        }
        // Nothing that needs internet is ticked unasked.
        assert!(list.iter().all(|a| !(a.on && a.download) && !a.name.is_empty()));
    }

    #[test]
    fn room_next_to_windows_is_found() {
        let free = "Unpartitioned space /dev/sda: 29.9 GiB\nUnits: sectors of 1 * 512 = 512 bytes\nSector size (logical/physical): 512 bytes / 512 bytes\n\n   Start      End  Sectors  Size\n     34     2047     2014 1007K\n21178368 83886046 62707679 29.9G\n";
        let table = "label: gpt\n/dev/sda1 : start= 2048, size= 204800, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B\n";
        assert_eq!(room(free, table), (62707679 * 512, true));
        assert_eq!(room("", ""), (0, false));
    }

    #[test]
    fn old_nvidia_chips_are_not_offered_the_driver() {
        assert!(!nvidia_supported(0x1c96)); // MX350
        assert!(nvidia_supported(0x1f82)); // GTX 1650
        assert!(nvidia_supported(0x2684)); // RTX 4090
    }
}
