//! About This PC, styled after macOS's About This Mac and the Windows build's version of it: your wallpaper in a
//! circle, the system's name in large type with the essentials beside it, and tabs for the full detail of every
//! part of the computer (Overview, Processor, Memory, Graphics, Storage, Battery, Network).

use std::{fs, process::Command};

use gtk4::{self as gtk, gdk, glib, prelude::*};

use crate::hwicons;

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_default().trim().to_string()
}

fn run(program: &str, args: &[&str]) -> String {
    Command::new(program).args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// Physical cores and threads from /proc/cpuinfo.
pub fn cores_and_threads(cpuinfo: &str) -> (usize, usize) {
    let threads = cpuinfo.lines().filter(|l| l.starts_with("processor")).count();
    let mut seen = std::collections::HashSet::new();
    let (mut physical, mut core) = (String::new(), String::new());
    for line in cpuinfo.lines() {
        if let Some(v) = line.strip_prefix("physical id") {
            physical = v.trim_start_matches([' ', '\t', ':']).to_string();
        } else if let Some(v) = line.strip_prefix("core id") {
            core = v.trim_start_matches([' ', '\t', ':']).to_string();
            seen.insert((physical.clone(), core.clone()));
        }
    }
    (if seen.is_empty() { threads } else { seen.len() }, threads)
}

/// "476.9 GB" style size from bytes.
pub fn size_text(bytes: f64) -> String {
    let gb = bytes / 1_000_000_000.0;
    if gb >= 1000.0 { format!("{:.1} TB", gb / 1000.0) } else { format!("{gb:.0} GB") }
}

struct Battery {
    percent: u32,
    status: String,
    health: Option<u32>,
    cycles: Option<u32>,
    technology: String,
}

fn battery() -> Option<Battery> {
    for entry in fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        let p = entry.path();
        let read_in = |n: &str| fs::read_to_string(p.join(n)).ok().map(|s| s.trim().to_string());
        if read_in("type").as_deref() != Some("Battery") {
            continue;
        }
        let num = |a: &str, b: &str| read_in(a).or_else(|| read_in(b)).and_then(|s| s.parse::<f64>().ok());
        let (full, design) = (num("energy_full", "charge_full"), num("energy_full_design", "charge_full_design"));
        return Some(Battery {
            percent: read_in("capacity")?.parse().ok()?,
            status: read_in("status").unwrap_or_default(),
            health: full.zip(design).filter(|(_, d)| *d > 0.0).map(|(f, d)| (f / d * 100.0).round() as u32),
            cycles: read_in("cycle_count").and_then(|s| s.parse().ok()).filter(|c| *c > 0),
            technology: read_in("technology").unwrap_or_default(),
        });
    }
    None
}

struct Info {
    report: mango_core::sysinfo::Report,
    cores: usize,
    threads: usize,
    cpu_name: String,
    mem_total_kb: u64,
    ram: mango_core::sysinfo::MemorySlots,
    mem_available_kb: u64,
    swap_kb: u64,
    disks: Vec<[String; 4]>, // name, size, model, type
    interfaces: Vec<[String; 4]>, // name, state, mac, address
    wifi: String,
    bluetooth: String,
    serial: String,
    battery: Option<Battery>,
}

fn gather() -> Info {
    let report = mango_core::sysinfo::gather(None, mango_ui::is_dark(), 100);
    let cpuinfo = read("/proc/cpuinfo");
    let (cores, threads) = cores_and_threads(&cpuinfo);
    let (cpu_name, _) = mango_core::sysinfo::cpu(&cpuinfo);
    let meminfo = read("/proc/meminfo");
    let kb = |key: &str| meminfo.lines().find_map(|l| l.strip_prefix(key)).and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0);

    let disks = run("lsblk", &["-dnb", "-o", "NAME,SIZE,MODEL,TYPE"])
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let (name, size, kind) = (f.first()?, f.get(1)?, f.last()?);
            if *kind != "disk" {
                return None;
            }
            let model = if f.len() > 3 { f[2..f.len() - 1].join(" ") } else { String::new() };
            let spinning = fs::read_to_string(format!("/sys/block/{name}/queue/rotational")).is_ok_and(|r| r.trim() == "1");
            let kind = if name.starts_with("nvme") { "NVMe SSD" } else if spinning { "Hard disk" } else { "SSD" };
            Some([name.to_string(), size_text(size.parse().unwrap_or(0.0)), model, kind.to_string()])
        })
        .collect();

    let mut interfaces = Vec::new();
    if let Ok(dir) = fs::read_dir("/sys/class/net") {
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == "lo" {
                continue;
            }
            let base = e.path();
            let state = fs::read_to_string(base.join("operstate")).unwrap_or_default().trim().to_string();
            let mac = fs::read_to_string(base.join("address")).unwrap_or_default().trim().to_string();
            let ip = run("ip", &["-4", "-o", "addr", "show", &name]).split_whitespace().skip_while(|w| *w != "inet").nth(1).unwrap_or("").to_string();
            interfaces.push([name, state, mac, ip]);
        }
    }
    let wifi = {
        let ssid = run("nmcli", &["-t", "-f", "active,ssid", "dev", "wifi", "list", "--rescan", "no"]).lines().find_map(|l| l.strip_prefix("yes:").map(str::to_string)).unwrap_or_default();
        if ssid.is_empty() { String::new() } else { format!("Connected to {ssid}") }
    };
    let bluetooth = {
        let out = run("bluetoothctl", &["show"]);
        if out.is_empty() { String::new() } else if out.contains("Powered: yes") { "On".into() } else { "Off".into() }
    };
    Info {
        report,
        cores,
        threads,
        cpu_name,
        mem_total_kb: kb("MemTotal:"),
        ram: mango_core::sysinfo::memory_slots(&run("udevadm", &["info", "-q", "property", "-p", "/sys/devices/virtual/dmi/id"])),
        mem_available_kb: kb("MemAvailable:"),
        swap_kb: kb("SwapTotal:"),
        disks,
        interfaces,
        wifi,
        bluetooth,
        serial: read("/sys/devices/virtual/dmi/id/product_serial"),
        battery: battery(),
    }
}

/// The picture of a drive from its kind.
fn drive_icon(kind: &str, size: i32) -> gtk::DrawingArea {
    match kind {
        "Hard disk" => hwicons::hard_disk(size),
        "NVMe SSD" => hwicons::ssd(size, true),
        _ => hwicons::ssd(size, false),
    }
}

/// A big picture with a title and a line beneath it, at the top of a tab's card.
fn header(icon: gtk::DrawingArea, title: &str, subtitle: &str) -> gtk::Widget {
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_valign(gtk::Align::Center);
    let t = gtk::Label::new(Some(title));
    t.set_xalign(0.0);
    t.set_wrap(true);
    t.set_markup(&format!("<span size='large' weight='bold'>{}</span>", gtk::glib::markup_escape_text(title)));
    text.append(&t);
    if !subtitle.is_empty() {
        let s = gtk::Label::new(Some(subtitle));
        s.add_css_class("sys-sub");
        s.set_xalign(0.0);
        text.append(&s);
    }
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    line.set_margin_bottom(12);
    line.append(&icon);
    line.append(&text);
    line.upcast()
}

fn gib(kb: u64) -> String {
    format!("{:.1} GB", kb as f64 / 1024.0 / 1024.0)
}

fn meter(fraction: f64, left: &str, right: &str) -> gtk::Box {
    let bar = gtk::LevelBar::new();
    bar.add_css_class("sys-meter");
    bar.set_value(fraction.clamp(0.0, 1.0));
    bar.set_margin_top(6);
    let captions = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let l = gtk::Label::new(Some(left));
    l.add_css_class("sys-sub");
    l.set_hexpand(true);
    l.set_xalign(0.0);
    let r = gtk::Label::new(Some(right));
    r.add_css_class("sys-sub");
    captions.append(&l);
    captions.append(&r);
    let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
    b.set_margin_bottom(8);
    b.append(&bar);
    b.append(&captions);
    b
}

fn page(widgets: Vec<gtk::Widget>) -> gtk::ScrolledWindow {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    body.set_margin_top(10);
    body.set_margin_bottom(18);
    body.set_margin_start(28);
    body.set_margin_end(28);
    for w in widgets {
        body.append(&w);
    }
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&body));
    scroll
}

fn rows(items: &[(&str, String)]) -> Vec<gtk::Widget> {
    items.iter().filter_map(|(k, v)| crate::row(k, v)).map(|r| r.upcast()).collect()
}

/// Your wallpaper in a circle. Drawn, so that it is this size whatever the size of the picture.
fn wallpaper_circle(path: Option<std::path::PathBuf>, size: i32) -> gtk::DrawingArea {
    let picture = path.and_then(|p| mango_ui::small_picture(&p, 512));
    let area = gtk::DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_halign(gtk::Align::Start);
    area.set_valign(gtk::Align::Center);
    area.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        cr.arc(w / 2.0, h / 2.0, w.min(h) / 2.0, 0.0, std::f64::consts::TAU);
        cr.clip();
        match &picture {
            Some(picture) => {
                let (pw, ph) = (picture.width() as f64, picture.height() as f64);
                let scale = (w / pw).max(h / ph);
                cr.translate((w - pw * scale) / 2.0, (h - ph * scale) / 2.0);
                cr.scale(scale, scale);
                cr.set_source_pixbuf(picture, 0.0, 0.0);
                let _ = cr.paint();
            }
            // No picture: the built-in wallpaper's colours.
            None => {
                let g = gtk::cairo::LinearGradient::new(0.0, 0.0, 0.0, h);
                for (at, r, gr, b) in [(0.0, 0x1b, 0x2a, 0x4e), (0.32, 0x2f, 0x4f, 0x86), (0.62, 0x8a, 0x5a, 0x8c), (0.85, 0xe0, 0x87, 0x5f), (1.0, 0xf4, 0xc2, 0x7a)] {
                    g.add_color_stop_rgb(at, r as f64 / 255.0, gr as f64 / 255.0, b as f64 / 255.0);
                }
                let _ = cr.set_source(&g);
                let _ = cr.paint();
            }
        }
    });
    area
}

fn overview(info: &Info, window: &gtk::ApplicationWindow) -> gtk::Widget {
    let r = &info.report;
    let config = mango_core::Config::load();

    let circle = wallpaper_circle(config.wallpaper.filter(|p| p.is_file()), 180);

    let os = r.os.rsplit_once(' ').map(|(name, _arch)| name).unwrap_or(&r.os).to_string();
    let name = gtk::Label::new(Some(&os));
    name.add_css_class("sys-big");
    name.set_xalign(0.0);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let version = gtk::Label::new(Some(&format!("{}  \u{b7}  {}", r.kernel, r.desktop)));
    version.add_css_class("sys-sub");
    version.set_xalign(0.0);
    version.set_margin_bottom(14);

    let facts = gtk::Grid::new();
    facts.set_row_spacing(6);
    facts.set_column_spacing(12);
    facts.set_column_homogeneous(false);
    let mut n = 0;
    let mut fact = |label: &str, value: String, icon: Option<gtk::DrawingArea>| {
        if value.trim().is_empty() {
            return;
        }
        if let Some(icon) = icon {
            icon.set_valign(gtk::Align::Center);
            facts.attach(&icon, 0, n, 1, 1);
        }
        let k = gtk::Label::new(Some(label));
        k.add_css_class("sys-fact-key");
        k.set_xalign(0.0);
        let v = gtk::Label::new(Some(&value));
        v.add_css_class("sys-fact-val");
        v.set_xalign(0.0);
        v.set_ellipsize(gtk::pango::EllipsizeMode::End);
        v.set_max_width_chars(48);
        facts.attach(&k, 1, n, 1, 1);
        facts.attach(&v, 2, n, 1, 1);
        n += 1;
    };
    fact("Model", r.model.clone().unwrap_or_default(), None);
    fact("Processor", format!("{}  \u{b7}  {} cores, {} threads", mango_core::sysinfo::clean_cpu(&info.cpu_name), info.cores, info.threads), Some(hwicons::cpu(22)));
    fact("Memory", memory_text(info), Some(hwicons::ram(22)));
    fact("Startup Disk", r.disk.as_ref().map(|d| format!("/  \u{b7}  {:.0} GB, {:.0} GB used", d.total, d.used)).unwrap_or_default(), Some(drive_icon(info.disks.first().map(|d| d[3].as_str()).unwrap_or("SSD"), 22)));
    fact("Graphics", r.gpu.clone().unwrap_or_default(), Some(hwicons::gpu(22)));
    fact("Wi-Fi", info.wifi.clone(), Some(hwicons::wifi(22, !info.wifi.is_empty())));
    fact("Bluetooth", info.bluetooth.clone(), Some(hwicons::bluetooth(22, info.bluetooth == "On")));
    if let Some(b) = &info.battery {
        fact("Battery", format!("{}%{}", b.percent, if b.status == "Charging" { "  \u{b7}  charging" } else { "" }), Some(hwicons::battery(22, b.percent, b.status == "Charging")));
    }
    fact("Serial Number", info.serial.clone(), None);

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    buttons.set_margin_top(18);
    let pill = |label: &str, on_click: Box<dyn Fn()>| {
        let b = gtk::Button::with_label(label);
        b.add_css_class("sys-pill");
        b.connect_clicked(move |_| on_click());
        b
    };
    buttons.append(&pill("System Report\u{2026}", Box::new(|| mango_core::spawn_sibling("mango-terminal"))));
    buttons.append(&pill("Software Update\u{2026}", Box::new(|| mango_core::spawn_sibling_with("mango-system", &["updates"]))));
    {
        let window = window.clone();
        let text = details_text(info);
        buttons.append(&pill("Copy Details", Box::new(move || window.clipboard().set_text(&text))));
    }

    let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
    right.set_valign(gtk::Align::Center);
    right.append(&name);
    right.append(&version);
    right.append(&facts);
    right.append(&buttons);

    let main = gtk::Box::new(gtk::Orientation::Horizontal, 34);
    main.set_halign(gtk::Align::Center);
    main.set_valign(gtk::Align::Center);
    main.set_vexpand(true);
    main.append(&circle);
    main.append(&right);

    main.upcast()
}

fn details_text(info: &Info) -> String {
    let r = &info.report;
    let mut t = format!("{}\n{}\n", r.os, r.kernel);
    for (k, v) in [
        ("Model", r.model.clone().unwrap_or_default()),
        ("Processor", format!("{} ({} cores, {} threads)", mango_core::sysinfo::clean_cpu(&info.cpu_name), info.cores, info.threads)),
        ("Memory", memory_text(info)),
        ("Graphics", r.gpu.clone().unwrap_or_default()),
    ] {
        if !v.is_empty() {
            t.push_str(&format!("{k}: {v}\n"));
        }
    }
    t
}

fn processor(info: &Info) -> gtk::Widget {
    let r = &info.report;
    let mut list = vec![header(hwicons::cpu(56), &mango_core::sysinfo::clean_cpu(&info.cpu_name), &format!("{} cores \u{b7} {} threads", info.cores, info.threads))];
    list.extend(rows(&[("Cores", info.cores.to_string()), ("Threads", info.threads.to_string()), ("Architecture", r.os.rsplit(' ').next().unwrap_or("").to_string())]));
    page(vec![crate::heading("Processor").upcast(), crate::card(&list).upcast()]).upcast()
}

/// A module's size, as the Windows build writes sizes.
fn size_gb(bytes: u64) -> String {
    format!("{} GB", bytes >> 30)
}

/// "32 GB DDR4" as installed; without a list of modules, what Linux can use.
fn installed_text(info: &Info) -> String {
    let installed: u64 = info.ram.modules.iter().map(|m| m.bytes).sum();
    if installed == 0 {
        return gib(info.mem_total_kb);
    }
    let kind = info.ram.modules.iter().map(|m| m.kind.as_str()).find(|k| !k.is_empty()).unwrap_or("");
    format!("{} {kind}", size_gb(installed)).trim().to_string()
}

/// The line on the first page: "32 GB DDR4  \u{b7}  2 \u{d7} 16 GB".
fn memory_text(info: &Info) -> String {
    let sizes = mango_core::sysinfo::module_sizes(&info.ram.modules);
    if info.ram.modules.len() < 2 { installed_text(info) } else { format!("{}  \u{b7}  {sizes}", installed_text(info)) }
}

/// The card of one slot: its module, or that it is empty.
fn slot_card(module: Option<&mango_core::sysinfo::Module>, number: usize) -> gtk::Widget {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 3);
    body.set_margin_top(12);
    body.set_margin_bottom(12);
    body.set_margin_start(12);
    body.set_margin_end(12);
    let icon = hwicons::ram(96);
    icon.set_halign(gtk::Align::Center);
    body.append(&icon);
    let line = |text: String, class: Option<&str>| {
        if text.is_empty() {
            return;
        }
        let label = gtk::Label::new(Some(&text));
        label.set_wrap(true);
        label.set_justify(gtk::Justification::Center);
        if let Some(class) = class {
            label.add_css_class(class);
        }
        body.append(&label);
    };
    let join = |parts: &[&str]| parts.iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(" \u{b7} ");
    match module {
        Some(m) => {
            let speed = if m.speed > 0 { format!("-{}", m.speed) } else { String::new() };
            line(format!("{} {}{speed}", size_gb(m.bytes), m.kind), Some("heading"));
            let slot = if m.slot.is_empty() { format!("Slot {number}") } else { m.slot.clone() };
            line(join(&[&slot, &m.form]), Some("sys-sub"));
            line(join(&[&m.maker, &m.part]), None);
            line(match (m.speed, m.running) {
                (0, _) => String::new(),
                (made, run) if run > 0 && run != made => format!("{made} MT/s, running at {run} MT/s"),
                (made, _) => format!("{made} MT/s"),
            }, None);
        }
        None => {
            icon.set_opacity(0.3);
            line("Empty slot".into(), Some("heading"));
            line(format!("Slot {number}"), Some("sys-sub"));
        }
    }
    let card = crate::card(&[body.upcast::<gtk::Widget>()]);
    card.set_hexpand(true);
    card.upcast()
}

fn memory(info: &Info) -> gtk::Widget {
    let used = info.mem_total_kb.saturating_sub(info.mem_available_kb);
    let frac = if info.mem_total_kb == 0 { 0.0 } else { used as f64 / info.mem_total_kb as f64 };
    let ram = &info.ram;
    let mut summary = Vec::new();
    if let Some(speed) = ram.modules.iter().map(|m| if m.running > 0 { m.running } else { m.speed }).find(|s| *s > 0) {
        summary.push(format!("{speed} MT/s"));
    }
    if !ram.modules.is_empty() {
        summary.push(format!("{} of {} slots in use", ram.modules.len(), ram.slots));
    }
    if ram.max_bytes > 0 {
        summary.push(format!("up to {} supported", size_gb(ram.max_bytes)));
    }
    let mut list: Vec<gtk::Widget> = vec![
        header(hwicons::ram(56), &installed_text(info), &summary.join(" \u{b7} ")),
        meter(frac, &format!("{} used", gib(used)), &format!("{} usable", gib(info.mem_total_kb))).upcast(),
    ];
    list.extend(rows(&[("Available", gib(info.mem_available_kb)), ("Swap", if info.swap_kb > 0 { gib(info.swap_kb) } else { "None".into() })]));
    let mut widgets: Vec<gtk::Widget> = vec![crate::heading("Memory").upcast(), crate::card(&list).upcast()];
    if !ram.modules.is_empty() {
        let slots = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        slots.set_homogeneous(true);
        for i in 0..ram.slots {
            slots.append(&slot_card(ram.modules.get(i), i + 1));
        }
        widgets.push(crate::heading("Memory slots").upcast());
        widgets.push(slots.upcast());
    }
    page(widgets).upcast()
}

fn graphics(info: &Info) -> gtk::Widget {
    let names = info.report.gpu.clone().unwrap_or_default();
    let mut cards: Vec<gtk::Widget> = vec![crate::heading("Graphics").upcast()];
    if names.is_empty() {
        cards.push(crate::card(&[crate::row("Graphics", "Not detected").map(|r| r.upcast()).unwrap_or_else(|| gtk::Label::new(None).upcast())]).upcast());
    }
    for name in names.split(", ").filter(|n| !n.is_empty()) {
        let mut list = vec![header(hwicons::gpu(56), name, "")];
        list.extend(rows(&[("Adapter", name.to_string())]));
        cards.push(crate::card(&list).upcast());
    }
    if let Some(display) = info.report.display.clone() {
        let mut list = vec![header(hwicons::monitor(54), "Main display", &display)];
        list.extend(rows(&[("Resolution", display)]));
        cards.push(crate::card(&list).upcast());
    }
    page(cards).upcast()
}

fn storage(info: &Info) -> gtk::Widget {
    let mut cards: Vec<gtk::Widget> = vec![crate::heading("Storage").upcast()];
    if let Some(d) = &info.report.disk {
        let kind = info.disks.first().map(|x| x[3].as_str()).unwrap_or("SSD");
        let list: Vec<gtk::Widget> = vec![
            header(drive_icon(kind, 56), "Startup Disk", &format!("{:.0} GB, {:.0} GB used", d.total, d.used)),
            meter(d.used / d.total.max(0.001), &format!("{:.0} GB used", d.used), &format!("{:.0} GB total", d.total)).upcast(),
            crate::row("Mounted at", "/").map(|r| r.upcast()).unwrap_or_else(|| gtk::Label::new(None).upcast()),
        ];
        cards.push(crate::card(&list).upcast());
    }
    for [name, size, model, kind] in &info.disks {
        let mut list = vec![header(drive_icon(kind, 56), if model.is_empty() { name } else { model }, &format!("{size} \u{b7} {kind}"))];
        list.extend(rows(&[("Drive", name.clone()), ("Size", size.clone()), ("Model", model.clone()), ("Type", kind.clone())]));
        cards.push(crate::card(&list).upcast());
    }
    page(cards).upcast()
}

fn battery_page(info: &Info) -> gtk::Widget {
    let b = info.battery.as_ref();
    let mut list: Vec<gtk::Widget> = Vec::new();
    if let Some(b) = b {
        list.push(header(hwicons::battery(56, b.percent, b.status == "Charging"), &format!("{}%", b.percent), &b.status));
        list.push(meter(b.percent as f64 / 100.0, &format!("{}%", b.percent), &b.status).upcast());
        list.extend(rows(&[
            ("Health", b.health.map(|h| format!("{h}%")).unwrap_or_default()),
            ("Cycle count", b.cycles.map(|c| c.to_string()).unwrap_or_default()),
            ("Technology", b.technology.clone()),
        ]));
    }
    page(vec![crate::heading("Battery").upcast(), crate::card(&list).upcast()]).upcast()
}

fn network(info: &Info) -> gtk::Widget {
    let mut cards: Vec<gtk::Widget> = vec![crate::heading("Network").upcast()];
    for [name, state, mac, ip] in &info.interfaces {
        let wireless = name.starts_with("wl");
        let mut list = vec![header(hwicons::wifi(56, state == "up"), name, &if ip.is_empty() { state.clone() } else { format!("{state} \u{b7} {ip}") })];
        let _ = wireless;
        list.extend(rows(&[("Interface", name.clone()), ("State", state.clone()), ("Address", ip.clone()), ("MAC address", mac.clone())]));
        cards.push(crate::card(&list).upcast());
    }
    page(cards).upcast()
}

pub fn show(app: &gtk::Application) {
    let window = crate::window(app, "About This PC", 900, 580);
    window.add_css_class("glass");
    let stack = gtk::Stack::new();
    stack.set_vexpand(true);
    let tabs = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    tabs.add_css_class("sys-tabs");
    tabs.set_halign(gtk::Align::Center);
    tabs.set_margin_top(10);
    tabs.set_margin_bottom(6);

    let loading = gtk::Label::new(Some("Reading system information\u{2026}"));
    loading.set_opacity(0.55);
    loading.set_vexpand(true);
    stack.add_named(&loading, Some("loading"));

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&tabs);
    root.append(&stack);
    crate::set_on_glass(&window, &root);

    // Escape closes; Left and Right move between the tabs.
    let names: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
    let keys = gtk::EventControllerKey::new();
    {
        let (window, stack, names) = (window.clone(), stack.clone(), names.clone());
        keys.connect_key_pressed(move |_, key, _, _| {
            let step = |delta: i32| {
                let names = names.borrow();
                let at = names.iter().position(|n| Some(n.as_str()) == stack.visible_child_name().as_deref()).unwrap_or(0) as i32;
                if let Some(next) = names.get((at + delta).clamp(0, names.len() as i32 - 1) as usize) {
                    stack.set_visible_child_name(next);
                }
            };
            match key {
                gdk::Key::Escape => window.close(),
                gdk::Key::Left => step(-1),
                gdk::Key::Right => step(1),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
    }
    window.add_controller(keys);
    window.present();

    // The reading takes a moment (disks, network), so it happens off the main thread.
    let window_for_task = window.clone();
    glib::spawn_future_local(async move {
        let info = std::rc::Rc::new(gtk::gio::spawn_blocking(gather).await.ok());
        let Some(info) = info.as_ref() else { return };
        stack.remove(&loading);
        let mut pages: Vec<(&str, gtk::Widget)> = vec![
            ("Overview", overview(info, &window_for_task)),
            ("Processor", processor(info)),
            ("Memory", memory(info)),
            ("Graphics", graphics(info)),
            ("Storage", storage(info)),
        ];
        if info.battery.is_some() {
            pages.push(("Battery", battery_page(info)));
        }
        pages.push(("Network", network(info)));
        let buttons: std::rc::Rc<std::cell::RefCell<Vec<(String, gtk::Button)>>> = Default::default();
        for (name, widget) in pages {
            stack.add_named(&widget, Some(name));
            names.borrow_mut().push(name.to_string());
            let b = gtk::Button::with_label(name);
            b.add_css_class("sys-tab");
            b.set_focusable(false);
            let (stack_for_click, buttons_for_click) = (stack.clone(), buttons.clone());
            let n = name.to_string();
            b.connect_clicked(move |_| {
                stack_for_click.set_visible_child_name(&n);
                for (bn, bb) in buttons_for_click.borrow().iter() {
                    if *bn == n { bb.add_css_class("on") } else { bb.remove_css_class("on") }
                }
            });
            tabs.append(&b);
            buttons.borrow_mut().push((name.to_string(), b));
        }
        if let Some((_, first)) = buttons.borrow().first() {
            first.add_css_class("on");
        }
        // Keep the tab highlight in step with arrow-key changes.
        let buttons_for_stack = buttons.clone();
        stack.connect_visible_child_name_notify(move |s| {
            let current = s.visible_child_name().map(|n| n.to_string()).unwrap_or_default();
            for (bn, bb) in buttons_for_stack.borrow().iter() {
                if *bn == current { bb.add_css_class("on") } else { bb.remove_css_class("on") }
            }
        });
        stack.set_visible_child_name("Overview");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cores_and_threads_are_told_apart() {
        let two_core_four_thread = "processor\t: 0\nphysical id\t: 0\ncore id\t\t: 0\nprocessor\t: 1\nphysical id\t: 0\ncore id\t\t: 0\nprocessor\t: 2\nphysical id\t: 0\ncore id\t\t: 1\nprocessor\t: 3\nphysical id\t: 0\ncore id\t\t: 1\n";
        assert_eq!(cores_and_threads(two_core_four_thread), (2, 4));
        // No topology lines (a virtual machine): every thread counts as a core.
        assert_eq!(cores_and_threads("processor\t: 0\nprocessor\t: 1\n"), (2, 2));
    }

    #[test]
    fn sizes_read_in_gigabytes_and_terabytes() {
        assert_eq!(size_text(512_110_190_592.0), "512 GB");
        assert_eq!(size_text(2_000_398_934_016.0), "2.0 TB");
    }
}
