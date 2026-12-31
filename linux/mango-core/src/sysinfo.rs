//! The `info` command of Mango OS Terminal: a system summary next to a pixel mango, in the style of
//! fastfetch and neofetch (the same fields as the Windows build: OS, Host, Kernel, Uptime, Apps, Shell,
//! Display, Desktop, Theme, Terminal, CPU, GPU, Memory, Disk, Battery, Network).
//!
//! Everything that reads the machine is split from the parts that turn text into fields, so the
//! parsers can be tested without a real machine.

use std::{fs, process::Command};

/// A used / total pair in GiB, drawn as a bar.
#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    pub used: f64,
    pub total: f64,
    pub note: String,
}

impl Usage {
    pub fn percent(&self) -> u32 {
        if self.total <= 0.0 { 0 } else { ((self.used / self.total) * 100.0).round().clamp(0.0, 100.0) as u32 }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    pub user: String,
    pub host: String,
    pub os: String,
    pub model: Option<String>,
    pub kernel: String,
    pub uptime: String,
    pub apps: Option<String>,
    pub shell: String,
    pub display: Option<String>,
    pub desktop: String,
    pub theme: String,
    pub terminal: String,
    pub cpu: String,
    pub gpu: Option<String>,
    pub memory: Option<Usage>,
    pub disk: Option<Usage>,
    pub battery: Option<(u32, String)>,
    pub network: Option<String>,
    /// Light theme: darker colours.
    pub light: bool,
    /// Terminal width in columns.
    pub width: usize,
}

// ---- parsers ----------------------------------------------------------------------------------

/// `PRETTY_NAME` from /etc/os-release.
pub fn os_name(os_release: &str) -> String {
    os_release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim().trim_matches('"').to_string())
        .unwrap_or_else(|| "Linux".into())
}

/// "11th Gen Intel(R) Core(TM) i5 @ 2.40GHz" and the thread count, from /proc/cpuinfo.
pub fn cpu(cpuinfo: &str) -> (String, usize) {
    let mut name = String::new();
    let mut threads = 0;
    for line in cpuinfo.lines() {
        if line.starts_with("processor") {
            threads += 1;
        }
        if name.is_empty() && (line.starts_with("model name") || line.starts_with("Hardware") || line.starts_with("cpu model")) {
            if let Some((_, v)) = line.split_once(':') {
                name = v.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        }
    }
    (if name.is_empty() { "Unknown CPU".into() } else { name }, threads)
}

/// Used and total memory in GiB from /proc/meminfo (used = total - available).
pub fn memory(meminfo: &str) -> Option<Usage> {
    let kb = |key: &str| -> Option<f64> {
        meminfo.lines().find_map(|l| l.strip_prefix(key)).and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<f64>().ok())
    };
    let total = kb("MemTotal:")?;
    let avail = kb("MemAvailable:").or_else(|| kb("MemFree:"))?;
    let gib = 1024.0 * 1024.0;
    Some(Usage { used: (total - avail) / gib, total: total / gib, note: String::new() })
}

/// One memory module, as the computer's firmware describes it.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Module {
    pub slot: String,
    pub form: String,
    pub kind: String,
    pub maker: String,
    pub part: String,
    pub bytes: u64,
    /// MT/s: what the module is made for, and what it runs at.
    pub speed: u32,
    pub running: u32,
}

/// The memory slots and what is in them.
#[derive(Debug, Default, PartialEq)]
pub struct MemorySlots {
    pub modules: Vec<Module>,
    pub slots: usize,
    pub max_bytes: u64,
}

/// Reads `udevadm info -q property -p /sys/devices/virtual/dmi/id`, which lists the slots without needing root.
pub fn memory_slots(properties: &str) -> MemorySlots {
    let values: std::collections::HashMap<&str, &str> = properties.lines().filter_map(|l| l.split_once('=')).collect();
    let number = |key: &str| values.get(key).and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0);
    let slots = number("MEMORY_ARRAY_NUM_DEVICES") as usize;
    let mut modules = Vec::new();
    for i in 0..slots.max(1).min(64) {
        let text = |field: &str| {
            let value = values.get(format!("MEMORY_DEVICE_{i}_{field}").as_str()).map(|v| v.trim()).unwrap_or("");
            if matches!(value, "Unknown" | "Not Specified" | "<OUT OF SPEC>") { "" } else { value }.to_string()
        };
        let bytes = number(&format!("MEMORY_DEVICE_{i}_SIZE"));
        if bytes == 0 {
            continue; // an empty slot
        }
        modules.push(Module {
            slot: text("LOCATOR"),
            form: text("FORM_FACTOR"),
            kind: text("TYPE"),
            maker: memory_maker(&text("MANUFACTURER")),
            part: text("PART_NUMBER"),
            bytes,
            speed: text("SPEED_MTS").parse().unwrap_or(0),
            running: text("CONFIGURED_SPEED_MTS").parse().unwrap_or(0),
        });
    }
    MemorySlots { slots: slots.max(modules.len()), max_bytes: number("MEMORY_ARRAY_MAX_CAPACITY"), modules }
}

/// Makers are often given as a JEDEC number (80CE is Samsung) instead of a name.
fn memory_maker(value: &str) -> String {
    if value.len() < 4 || !value.chars().all(|c| c.is_ascii_hexdigit()) {
        return value.to_string();
    }
    let name = |code: &str| match code.to_ascii_uppercase().as_str() {
        "80CE" => Some("Samsung"),
        "802C" => Some("Micron"),
        "80AD" => Some("SK hynix"),
        "859B" => Some("Crucial"),
        "04CD" => Some("G.Skill"),
        "029E" => Some("Corsair"),
        "0198" => Some("Kingston"),
        "02CB" => Some("ADATA"),
        "04EF" => Some("Team Group"),
        "014F" => Some("Transcend"),
        _ => None,
    };
    name(&value[..4]).or_else(|| name(&value[value.len() - 4..])).map(String::from).unwrap_or_default()
}

/// "2 x 16 GB" for like modules, "16 + 8 GB" for unlike ones.
pub fn module_sizes(modules: &[Module]) -> String {
    let gb = |bytes: u64| (bytes >> 30).to_string();
    match modules {
        [] => String::new(),
        [first, rest @ ..] if rest.iter().all(|m| m.bytes == first.bytes) => format!("{} \u{d7} {} GB", modules.len(), gb(first.bytes)),
        _ => format!("{} GB", modules.iter().map(|m| gb(m.bytes)).collect::<Vec<_>>().join(" + ")),
    }
}

/// "3 hours, 15 mins" from seconds.
pub fn uptime_text(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    let part = |n: u64, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut parts = Vec::new();
    if d > 0 {
        parts.push(part(d, "day", "days"));
    }
    if h > 0 {
        parts.push(part(h, "hour", "hours"));
    }
    if m > 0 || parts.is_empty() {
        parts.push(part(m, "min", "mins"));
    }
    parts.join(", ")
}

/// The root filesystem from `df -B1 /` (second line: device size used avail pct mount).
pub fn disk(df: &str) -> Option<Usage> {
    let line = df.lines().nth(1)?;
    let f: Vec<&str> = line.split_whitespace().collect();
    if f.len() < 6 {
        return None;
    }
    let gib = 1024.0 * 1024.0 * 1024.0;
    Some(Usage { used: f[2].parse::<f64>().ok()? / gib, total: f[1].parse::<f64>().ok()? / gib, note: format!("({})", f[5]) })
}

/// Graphics adapters from `lspci -mm`, e.g. `Intel Corporation Iris Xe Graphics`. Several are joined by ", ".
pub fn gpus(lspci_mm: &str) -> Option<String> {
    let mut names: Vec<String> = Vec::new();
    for line in lspci_mm.lines() {
        let q: Vec<&str> = line.split('"').collect();
        // 0: slot, 1: class, 3: vendor, 5: device
        if q.len() < 6 {
            continue;
        }
        let class = q[1];
        if !(class.contains("VGA") || class.contains("3D controller") || class.contains("Display controller")) {
            continue;
        }
        let vendor = q[3].replace(" Corporation", "").replace(" Inc.", "").replace("Advanced Micro Devices, Inc. [AMD/ATI]", "AMD");
        let device = q[5];
        let device = device.rsplit_once('[').map(|(_, d)| d.trim_end_matches(']')).unwrap_or(device);
        names.push(format!("{} {}", vendor.trim(), device.trim()).trim().to_string());
    }
    names.dedup();
    if names.is_empty() { None } else { Some(names.join(", ")) }
}

/// The first non-loopback IPv4 address from `ip -4 -o addr`, with the interface name.
pub fn network(ip_out: &str) -> Option<(String, String)> {
    for line in ip_out.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 4 || f[1] == "lo" {
            continue;
        }
        let addr = f.iter().position(|x| *x == "inet").and_then(|i| f.get(i + 1))?;
        return Some((addr.split('/').next().unwrap_or(addr).to_string(), f[1].to_string()));
    }
    None
}

// ---- reading the machine ----------------------------------------------------------------------

fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `lspci -mm`, asked once per login. Listing the devices wakes a sleeping graphics chip, which takes over half a second, and
/// the hardware does not change while the session runs.
fn pci_devices() -> Option<String> {
    let kept = std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join("mango").join("lspci"));
    if let Some(text) = kept.as_ref().and_then(|k| fs::read_to_string(k).ok()).filter(|t| !t.is_empty()) {
        return Some(text);
    }
    let text = run("lspci", &["-mm"])?;
    if let Some(kept) = kept {
        if let Some(dir) = kept.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = fs::write(kept, &text);
    }
    Some(text)
}

fn installed_apps() -> Option<String> {
    let count = |program: &str, args: &[&str]| run(program, args).map(|o| o.lines().filter(|l| !l.trim().is_empty()).count());
    if let Some(n) = count("pacman", &["-Qq"]) {
        return Some(format!("{n} installed \x1b[90m(pacman)\x1b[0m"));
    }
    if let Some(n) = count("dpkg-query", &["-f", ".\n", "-W"]) {
        return Some(format!("{n} installed \x1b[90m(dpkg)\x1b[0m"));
    }
    if let Some(n) = count("rpm", &["-qa"]) {
        return Some(format!("{n} installed \x1b[90m(rpm)\x1b[0m"));
    }
    None
}

fn battery() -> Option<(u32, String)> {
    for entry in fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        let path = entry.path();
        if fs::read_to_string(path.join("type")).ok()?.trim() != "Battery" {
            continue;
        }
        let percent = fs::read_to_string(path.join("capacity")).ok()?.trim().parse().ok()?;
        let status = fs::read_to_string(path.join("status")).unwrap_or_default().trim().to_lowercase();
        return Some((percent, status));
    }
    None
}

/// Reads this machine. `display` is the screen size, if the caller knows it (the terminal does).
pub fn gather(display: Option<String>, dark: bool, width: usize) -> Report {
    let read = |p: &str| fs::read_to_string(p).unwrap_or_default();
    let (cpu_name, threads) = cpu(&read("/proc/cpuinfo"));
    let model = {
        let vendor = read("/sys/devices/virtual/dmi/id/sys_vendor");
        let product = read("/sys/devices/virtual/dmi/id/product_name");
        let joined = format!("{} {}", vendor.trim(), product.trim()).trim().to_string();
        (!joined.is_empty()).then_some(joined)
    };
    let uptime = read("/proc/uptime").split_whitespace().next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0) as u64;
    let shell = std::env::var("SHELL").ok().and_then(|s| s.rsplit('/').next().map(str::to_string)).unwrap_or_else(|| "sh".into());
    let net = run("ip", &["-4", "-o", "addr"]).and_then(|o| network(&o)).map(|(ip, iface)| {
        let kind = if std::path::Path::new(&format!("/sys/class/net/{iface}/wireless")).exists() { "Wi-Fi" } else { "Ethernet" };
        format!("{ip} ({kind})")
    });
    Report {
        user: std::env::var("USER").unwrap_or_else(|_| "user".into()),
        host: read("/proc/sys/kernel/hostname").trim().to_string(),
        os: format!("{} {}", os_name(&read("/etc/os-release")), run("uname", &["-m"]).unwrap_or_default().trim()).trim().to_string(),
        model,
        kernel: format!("Linux {}", read("/proc/sys/kernel/osrelease").trim()),
        uptime: uptime_text(uptime),
        apps: installed_apps(),
        shell: shell_name(&shell),
        display,
        desktop: format!("Mango OS {}", crate::VERSION),
        theme: if dark { "Dark" } else { "Light" }.into(),
        terminal: "Mango OS Terminal".into(),
        cpu: if threads > 0 { format!("{} \x1b[90m({threads} threads)\x1b[0m", clean_cpu(&cpu_name)) } else { clean_cpu(&cpu_name) },
        gpu: pci_devices().and_then(|o| gpus(&o)),
        memory: memory(&read("/proc/meminfo")),
        disk: run("df", &["-B1", "/"]).and_then(|o| disk(&o)),
        battery: battery(),
        network: net,
        light: !dark,
        width,
    }
}

// ---- drawing ----------------------------------------------------------------------------------
//
// This follows the Windows build's `info` (SystemInfo.cs): the mango from the app icon drawn with
// quadrant blocks (2 x 2 pixels per character), colours that change with the theme, 10-cell bars that
// turn yellow and red as they fill, and the same field order.

type Rgb = (i32, i32, i32);
type Pt = (f64, f64);

fn rgb(c: Rgb) -> String {
    format!("\x1b[38;2;{};{};{}m", c.0, c.1, c.2)
}

/// A closed shape made of straight segments.
fn flatten(start: Pt, curves: &[[Pt; 3]]) -> Vec<Pt> {
    let mut out = vec![start];
    let mut p0 = start;
    for [c1, c2, p3] in curves {
        for i in 1..=24 {
            let t = i as f64 / 24.0;
            let u = 1.0 - t;
            let x = u * u * u * p0.0 + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * p3.0;
            let y = u * u * u * p0.1 + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * p3.1;
            out.push((x, y));
        }
        p0 = *p3;
    }
    out
}

fn inside(poly: &[Pt], p: Pt) -> bool {
    let mut hit = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            hit = !hit;
        }
        j = i;
    }
    hit
}

/// The mango of the Mango OS mark, on the mark's 120-unit grid fitted to a 16 x 16 box: a body with a dip in its
/// left side, a stem and a leaf. Keep in step with `mango_logo` in mango-ui and MangoLogo.cs in the Windows edition.
struct Mango {
    body: Vec<Pt>,
    leaf: Vec<Pt>,
    stem: Vec<Pt>,
}

/// Half the width of the stem's line, on the 120-unit grid.
const STEM_HALF: f64 = 2.75;

impl Mango {
    fn new() -> Mango {
        let body = flatten(
            (47.0, 31.0),
            &[
                [(66.0, 31.0), (84.0, 45.0), (85.0, 66.0)],
                [(86.0, 90.0), (66.0, 111.0), (37.0, 113.0)],
                [(22.0, 114.0), (11.0, 109.0), (11.0, 98.0)],
                [(11.0, 89.0), (23.0, 81.0), (22.0, 71.0)],
                [(21.0, 63.0), (15.0, 61.0), (16.0, 53.0)],
                [(18.0, 39.0), (32.0, 31.0), (47.0, 31.0)],
            ],
        );
        let leaf = flatten((53.0, 27.0), &[[(56.0, 10.0), (72.0, 1.0), (96.0, 13.0)], [(89.0, 30.0), (71.0, 33.0), (53.0, 27.0)]]);
        let stem = flatten((47.5, 33.0), &[[(48.0, 24.0), (46.5, 17.0), (44.0, 12.0)]]);
        Mango { body, leaf, stem }
    }

    /// The colour at a point of the 16-unit box, or None where there is nothing.
    fn colour_at(&self, p: Pt, light: bool) -> Option<Rgb> {
        // back to the mark's own grid
        let q = ((p.0 - 8.0) * 107.0 / 16.0 + 53.5, (p.1 - 8.0) * 107.0 / 16.0 + 61.5);
        let green = if light { (0x1F, 0x7A, 0x3C) } else { (0x5C, 0xC4, 0x4C) };
        if inside(&self.leaf, q) {
            return Some(green);
        }
        if inside(&self.body, q) {
            // Yellow at the top to ripe orange at the bottom, leaning as the app icon's does.
            let (u, v) = ((q.0 - 11.0) / 74.0, (q.1 - 31.0) / 83.0);
            let t = (((u - 0.25) * 0.5 + v) / 1.25).clamp(0.0, 1.0);
            let (from, to): (Rgb, Rgb) = ((0xFF, 0xCC, 0x34), (0xF3, 0x6A, 0x1C));
            let mix = |a: i32, b: i32| (a as f64 + (b - a) as f64 * t).round() as i32;
            return Some((mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2)));
        }
        let near_stem = self.stem.windows(2).any(|s| {
            let (a, b) = (s[0], s[1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let t = (((q.0 - a.0) * dx + (q.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
            (q.0 - a.0 - t * dx).hypot(q.1 - a.1 - t * dy) <= STEM_HALF
        });
        near_stem.then_some(green)
    }

    /// One pixel of a `w` x `h` grid (the mango stretched over it), anti-aliased with 4 x 4 samples.
    /// Returns the colour blended against `bg`, or None when it is almost empty.
    fn pixel(&self, x: usize, y: usize, w: usize, h: usize, light: bool, bg: Rgb) -> Option<Rgb> {
        const N: usize = 4;
        let (mut count, mut r, mut g, mut b) = (0, 0.0, 0.0, 0.0);
        for sy in 0..N {
            for sx in 0..N {
                let fx = (x as f64 + (sx as f64 + 0.5) / N as f64) * 256.0 / w as f64;
                let fy = (y as f64 + (sy as f64 + 0.5) / N as f64) * 256.0 / h as f64;
                let p = ((fx - 128.0) / 16.2 + 8.0, (fy - 128.0) / 16.2 + 8.05);
                if let Some(c) = self.colour_at(p, light) {
                    count += 1;
                    r += c.0 as f64;
                    g += c.1 as f64;
                    b += c.2 as f64;
                }
            }
        }
        let alpha = count as f64 / (N * N) as f64;
        if alpha * 255.0 < 28.0 {
            return None;
        }
        let n = count as f64;
        let blend = |c: f64, back: i32| (c / n * alpha + back as f64 * (1.0 - alpha)) as i32;
        Some((blend(r, bg.0), blend(g, bg.1), blend(b, bg.2)))
    }
}

const QUADRANTS: [char; 16] = [' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█'];

fn mean(p: &[Option<Rgb>; 4], mask: usize) -> Rgb {
    let (mut n, mut r, mut g, mut b) = (0, 0, 0, 0);
    for i in 0..4 {
        if mask & (1 << i) != 0 {
            if let Some(c) = p[i] {
                n += 1;
                r += c.0;
                g += c.1;
                b += c.2;
            }
        }
    }
    if n == 0 { (0, 0, 0) } else { (r / n, g / n, b / n) }
}

/// How far the pixels in `mask` are from their own average colour.
fn cost(p: &[Option<Rgb>; 4], mask: usize) -> f64 {
    let m = mean(p, mask);
    let mut sum = 0.0;
    for i in 0..4 {
        if mask & (1 << i) != 0 {
            if let Some(c) = p[i] {
                sum += ((c.0 - m.0).pow(2) + (c.1 - m.1).pow(2) + (c.2 - m.2).pow(2)) as f64;
            }
        }
    }
    sum
}

/// The mango as `cols` characters wide lines. A cell is about 8 x 19 pixels, so the height follows from that.
pub fn logo(cols: usize, light: bool) -> Vec<String> {
    let rows = (cols as f64 * 8.0 / 19.0).round() as usize;
    let (w, h) = (cols * 2, rows * 2);
    let mango = Mango::new();
    let bg: Rgb = if light { (247, 247, 248) } else { (28, 30, 36) };
    let mut lines = Vec::new();
    for cy in 0..rows {
        let mut line = String::new();
        for cx in 0..cols {
            // bit 0 top-left, 1 top-right, 2 bottom-left, 3 bottom-right
            let p: [Option<Rgb>; 4] = [
                mango.pixel(cx * 2, cy * 2, w, h, light, bg),
                mango.pixel(cx * 2 + 1, cy * 2, w, h, light, bg),
                mango.pixel(cx * 2, cy * 2 + 1, w, h, light, bg),
                mango.pixel(cx * 2 + 1, cy * 2 + 1, w, h, light, bg),
            ];
            let solid = (0..4).filter(|i| p[*i].is_some()).fold(0usize, |m, i| m | (1 << i));
            if solid == 0 {
                line.push_str("\x1b[0m ");
                continue;
            }
            if solid != 15 {
                let c = mean(&p, solid);
                line.push_str(&format!("\x1b[0;38;2;{};{};{}m{}", c.0, c.1, c.2, QUADRANTS[solid]));
                continue;
            }
            // A full cell: the split into two colours that loses the least detail.
            let (mut best, mut best_cost) = (15usize, f64::MAX);
            for mask in 1..15usize {
                let c = cost(&p, mask) + cost(&p, 15 ^ mask);
                if c < best_cost {
                    best_cost = c;
                    best = mask;
                }
            }
            if cost(&p, 15) <= best_cost + 12.0 {
                best = 15;
            }
            let fg = mean(&p, best);
            if best == 15 {
                line.push_str(&format!("\x1b[0;38;2;{};{};{}m{}", fg.0, fg.1, fg.2, QUADRANTS[15]));
            } else {
                let b = mean(&p, 15 ^ best);
                line.push_str(&format!("\x1b[38;2;{};{};{};48;2;{};{};{}m{}", fg.0, fg.1, fg.2, b.0, b.1, b.2, QUADRANTS[best]));
            }
        }
        line.push_str("\x1b[0m");
        lines.push(line);
    }
    lines
}

/// A 10-cell bar. Green, then yellow, then red as `fraction` fills; for a battery a low charge is the warning.
fn bar(fraction: f64, light: bool, full_is_good: bool) -> String {
    let fraction = fraction.clamp(0.0, 1.0);
    let cells = 10usize;
    let filled = (fraction * cells as f64).round() as usize;
    let load = if full_is_good { 1.0 - fraction } else { fraction };
    let colour = if light {
        if load < 0.6 { (20, 112, 44) } else if load < 0.85 { (140, 90, 0) } else { (170, 34, 26) }
    } else if load < 0.6 {
        (110, 214, 110)
    } else if load < 0.85 {
        (236, 200, 80)
    } else {
        (236, 100, 90)
    };
    let empty = if light { (184, 187, 196) } else { (70, 70, 78) };
    format!("{}{}{}{}\x1b[0m", rgb(colour), "█".repeat(filled), rgb(empty), "█".repeat(cells - filled))
}

fn percent(fraction: f64) -> String {
    format!("{}%", (fraction.clamp(0.0, 1.0) * 100.0).round() as u32)
}

/// "11th Gen Intel(R) Core(TM) i5-1135G7 CPU @ 2.40GHz" -> "11th Gen Intel Core i5-1135G7 @ 2.40GHz"
pub fn clean_cpu(name: &str) -> String {
    let no_marks = name.replace("(R)", " ").replace("(TM)", " ").replace("(tm)", " ").replace("(r)", " ");
    no_marks.split_whitespace().filter(|w| *w != "CPU").collect::<Vec<_>>().join(" ")
}

/// "bash" -> "Bash": the same friendly shell names as the Windows build.
pub fn shell_name(shell: &str) -> String {
    match shell {
        "pwsh" => "PowerShell".into(),
        "nu" => "Nushell".into(),
        "bash" => "Bash".into(),
        "zsh" => "Zsh".into(),
        "fish" => "Fish".into(),
        other => other.to_string(),
    }
}

/// The detail lines (to the right of the mango).
fn details(r: &Report) -> Vec<String> {
    let light = r.light;
    let label = if light { rgb((16, 88, 38)) } else { rgb((126, 214, 106)) };
    let dim = if light { rgb((72, 72, 84)) } else { rgb((140, 140, 150)) };
    let accent = if light { rgb((30, 78, 12)) } else { rgb((190, 240, 120)) };
    let reset = "\x1b[0m";
    let mut lines: Vec<String> = Vec::new();
    let mut add = |name: &str, value: String| {
        if !value.trim().is_empty() {
            lines.push(format!("{label}{name:<10}{reset}{value}"));
        }
    };
    let usage = |u: &Usage, decimals: usize| {
        let note = if u.note.is_empty() { String::new() } else { format!(" {}", u.note) };
        let f = u.used / u.total.max(0.0001);
        format!("{:.d$} / {:.d$} GiB{note}  {} {dim}{}{reset}", u.used, u.total, bar(f, light, false), percent(f), d = decimals)
    };
    add("OS", r.os.clone());
    if let Some(m) = &r.model {
        add("Host", m.clone());
    }
    add("Kernel", r.kernel.clone());
    add("Uptime", r.uptime.clone());
    if let Some(a) = &r.apps {
        add("Apps", a.clone());
    }
    add("Shell", r.shell.clone());
    if let Some(d) = &r.display {
        add("Display", d.clone());
    }
    add("Desktop", r.desktop.clone());
    add("Theme", r.theme.clone());
    add("Terminal", r.terminal.clone());
    add("CPU", r.cpu.clone());
    if let Some(g) = &r.gpu {
        add("GPU", g.clone());
    }
    if let Some(m) = &r.memory {
        add("Memory", usage(m, 1));
    }
    if let Some(d) = &r.disk {
        add("Disk", usage(d, 0).replace(&format!(" {}", d.note), &format!(" {dim}{}{reset}", d.note)));
    }
    if let Some((p, state)) = &r.battery {
        let f = *p as f64 / 100.0;
        add("Battery", format!("{} {} {dim}{state}{reset}", percent(f), bar(f, light, true)));
    }
    if let Some(n) = &r.network {
        add("Network", n.replace(" (", &format!(" {dim}(")).replace(')', &format!("){reset}")));
    }
    let mut out = Vec::new();
    out.push(format!("{accent}\x1b[1m{}{reset}{dim}@{reset}{accent}\x1b[1m{}{reset}", r.user, r.host));
    out.push(format!("{dim}{}{reset}", "─".repeat(r.user.chars().count() + r.host.chars().count() + 1)));
    out.extend(lines);
    out.push(String::new());
    let swatch = |base: u32| format!("{}{reset}", (0..8).map(|i| format!("\x1b[{}m   ", base + i)).collect::<String>());
    out.push(swatch(40));
    out.push(swatch(100));
    out
}

/// The finished screen: the mango on the left, the fields on the right. The mango is as wide as the
/// terminal allows (up to 44 columns), leaving room for the details.
pub fn render(r: &Report) -> String {
    let info = details(r);
    let cols = 44usize.min(r.width.saturating_sub(70));
    let show_logo = cols >= 16;
    let art = if show_logo { logo(cols, r.light) } else { Vec::new() };
    let rows = art.len().max(info.len());
    let mut out = String::from("\n");
    for i in 0..rows {
        out.push_str("  ");
        if show_logo {
            match art.get(i) {
                Some(line) => out.push_str(line),
                None => out.push_str(&" ".repeat(cols)),
            }
            out.push_str("   ");
        }
        if let Some(line) = info.get(i) {
            out.push_str(line);
        }
        out.push_str("\x1b[0m\n");
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_os_name_comes_from_pretty_name() {
        assert_eq!(os_name("NAME=\"Arch Linux\"\nPRETTY_NAME=\"Arch Linux\"\nID=arch\n"), "Arch Linux");
        assert_eq!(os_name("ID=x\n"), "Linux");
    }

    #[test]
    fn cpu_name_and_threads() {
        let info = "processor\t: 0\nmodel name\t: 11th Gen   Intel(R) Core(TM) i5-1135G7 @ 2.40GHz\nprocessor\t: 1\nmodel name\t: same\n";
        assert_eq!(cpu(info), ("11th Gen Intel(R) Core(TM) i5-1135G7 @ 2.40GHz".to_string(), 2));
        assert_eq!(cpu("").0, "Unknown CPU");
    }

    #[test]
    fn memory_slots_and_their_modules() {
        let found = memory_slots("MEMORY_ARRAY_NUM_DEVICES=2\nMEMORY_ARRAY_MAX_CAPACITY=34359738368\nMEMORY_DEVICE_0_SIZE=17179869184\nMEMORY_DEVICE_0_TYPE=DDR4\nMEMORY_DEVICE_0_MANUFACTURER=80CE000080CE\nMEMORY_DEVICE_1_SIZE=17179869184\n");
        assert_eq!((found.slots, found.modules.len()), (2, 2));
        assert_eq!(found.modules[0].maker, "Samsung");
        assert_eq!(module_sizes(&found.modules), "2 \u{d7} 16 GB");
        assert_eq!(memory_slots(""), MemorySlots::default());
    }

    #[test]
    fn memory_uses_available_not_free() {
        let m = memory("MemTotal:       16777216 kB\nMemFree:         1000000 kB\nMemAvailable:    8388608 kB\n").unwrap();
        assert!((m.total - 16.0).abs() < 0.001);
        assert!((m.used - 8.0).abs() < 0.001);
        assert_eq!(m.percent(), 50);
    }

    #[test]
    fn uptime_reads_like_the_windows_one() {
        assert_eq!(uptime_text(3 * 3600 + 15 * 60 + 4), "3 hours, 15 mins");
        assert_eq!(uptime_text(86_400 + 3600), "1 day, 1 hour");
        assert_eq!(uptime_text(5), "0 mins");
        assert_eq!(uptime_text(60), "1 min");
    }

    #[test]
    fn the_disk_is_the_root_filesystem() {
        let df = "Filesystem 1B-blocks Used Available Use% Mounted on\n/dev/sda1 511705088000 85899345920 400000000000 18% /\n";
        let d = disk(df).unwrap();
        assert!((d.total - 476.55).abs() < 0.1);
        assert!((d.used - 80.0).abs() < 0.01);
        assert_eq!(d.note, "(/)");
        assert!(disk("only one line").is_none());
    }

    #[test]
    fn graphics_adapters_are_named_plainly() {
        let out = "00:02.0 \"VGA compatible controller\" \"Intel Corporation\" \"TigerLake-LP GT2 [Iris Xe Graphics]\" -r01 \"Dell\" \"x\"\n\
                   01:00.0 \"3D controller\" \"NVIDIA Corporation\" \"GP108M [GeForce MX350]\" -ra1 \"Dell\" \"y\"\n\
                   00:1f.3 \"Audio device\" \"Intel Corporation\" \"Tiger Lake\" -r01 \"Dell\" \"z\"\n";
        assert_eq!(gpus(out).as_deref(), Some("Intel Iris Xe Graphics, NVIDIA GeForce MX350"));
        assert_eq!(gpus("nothing"), None);
    }

    #[test]
    fn the_first_real_address_wins() {
        let out = "1: lo    inet 127.0.0.1/8 scope host lo\n2: wlan0    inet 192.168.0.7/24 brd 192.168.0.255 scope global wlan0\n";
        assert_eq!(network(out), Some(("192.168.0.7".to_string(), "wlan0".to_string())));
        assert_eq!(network("1: lo    inet 127.0.0.1/8 scope host lo\n"), None);
    }

    #[test]
    fn the_screen_has_the_mango_the_fields_and_a_palette() {
        let r = Report {
            user: "arch".into(), host: "box".into(), os: "Arch Linux x86_64".into(), kernel: "Linux 6.1".into(), uptime: "1 min".into(),
            shell: "Bash".into(), desktop: "Mango OS 0.1.0".into(), theme: "Dark".into(), terminal: "Mango OS Terminal".into(), cpu: "CPU".into(),
            memory: Some(Usage { used: 1.0, total: 4.0, note: String::new() }), width: 100, ..Default::default()
        };
        let text = render(&r);
        for needle in ["arch", "OS", "Arch Linux", "Kernel", "Mango OS Terminal", "Memory", "25%", "1.0 / 4.0 GiB", "\x1b[40m", "\x1b[107m"] {
            assert!(text.contains(needle), "missing {needle}");
        }
        assert!(!text.contains("Battery"), "no battery: no battery line");
        assert!(text.lines().count() >= 14, "the mango and the details are both drawn");
    }

    #[test]
    fn a_narrow_terminal_leaves_the_mango_out() {
        let r = Report { user: "a".into(), host: "b".into(), width: 60, ..Default::default() };
        assert!(!render(&r).contains('▀'));
    }

    #[test]
    fn the_mango_has_a_dip_a_stem_and_a_leaf_and_follows_the_theme() {
        let dark = logo(30, false).join("\n");
        let light = logo(30, true).join("\n");
        assert_ne!(dark, light);
        assert_eq!(logo(30, false).len(), 13);
        let mango = Mango::new();
        // points given on the mark's 120-unit grid
        let at = |x: f64, y: f64| mango.colour_at(((x - 53.5) * 16.0 / 107.0 + 8.0, (y - 61.5) * 16.0 / 107.0 + 8.0), false);
        assert!(at(50.0, 70.0).is_some(), "the body");
        assert!(at(47.0, 22.0).is_some(), "the stem");
        assert!(at(72.0, 16.0).is_some(), "the leaf");
        assert!(at(16.0, 75.0).is_none(), "the dip in the left side");
        assert!(at(5.0, 5.0).is_none());
    }

    #[test]
    fn bars_change_colour_as_they_fill() {
        let low = bar(0.3, false, false);
        let high = bar(0.9, false, false);
        assert!(low.contains("38;2;110;214;110"));
        assert!(high.contains("38;2;236;100;90"));
        // a nearly empty battery is the warning
        assert!(bar(0.1, false, true).contains("38;2;236;100;90"));
        assert_eq!(percent(0.666), "67%");
    }

    #[test]
    fn the_cpu_name_is_tidied_like_on_windows() {
        assert_eq!(clean_cpu("11th Gen Intel(R) Core(TM) i5-1135G7 CPU @ 2.40GHz"), "11th Gen Intel Core i5-1135G7 @ 2.40GHz");
        assert_eq!(shell_name("pwsh"), "PowerShell");
        assert_eq!(shell_name("dash"), "dash");
    }
}
