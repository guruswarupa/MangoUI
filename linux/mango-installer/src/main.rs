//! mango-installer: the window on the live USB that puts Mango OS on a disk. It asks which disk and who you are, shows
//! what will happen, and then runs `mango-install` (which does the work, and checks everything again).

mod answers;

use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

use answers::Disk;
use gtk4::{self as gtk, gio, glib, prelude::*};

const CSS: &str = "
.in-root { padding: 30px 40px 24px 40px; }
.in-title { font-size: 24px; font-weight: 700; }
.in-sub { opacity: 0.65; }
.in-group { font-weight: 700; margin-top: 10px; }
.in-warn { color: #FF5F57; font-weight: 600; }
.in-log { font-size: 12px; opacity: 0.7; }
";

fn output(program: &str, args: &[&str]) -> String {
    Command::new(program).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// The NVIDIA graphics chip, if there is one: its PCI device id.
fn nvidia_chip() -> Option<u32> {
    std::fs::read_dir("/sys/bus/pci/devices").ok()?.flatten().find_map(|d| {
        let read = |name: &str| std::fs::read_to_string(d.path().join(name)).unwrap_or_default().trim().trim_start_matches("0x").to_string();
        (read("vendor") == "10de" && read("class").starts_with("03")).then(|| u32::from_str_radix(&read("device"), 16).ok())?
    })
}

/// The disk the live system started from, such as `sdb`.
fn live_disk() -> String {
    let source = output("findmnt", &["-no", "SOURCE", "/run/archiso/bootmnt"]);
    output("lsblk", &["-no", "PKNAME", source.trim()]).lines().next().unwrap_or("").to_string()
}

fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_wrap(true);
    l.set_xalign(0.0);
    l.add_css_class(class);
    l
}

fn page(title: &str, sub: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 12);
    b.append(&label(title, "in-title"));
    b.append(&label(sub, "in-sub"));
    b
}

fn field(parent: &gtk::Box, name: &str, widget: &impl IsA<gtk::Widget>) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let l = label(name, "in-sub");
    l.set_width_chars(16);
    widget.set_hexpand(true);
    row.append(&l);
    row.append(widget);
    parent.append(&row);
}

struct Form {
    disks: Vec<Disk>,
    disk: gtk::DropDown,
    full: gtk::Entry,
    user: gtk::Entry,
    host: gtk::Entry,
    pass: gtk::PasswordEntry,
    again: gtk::PasswordEntry,
    zone: gtk::Entry,
    keymap: gtk::Entry,
    apps: Vec<(answers::App, gtk::CheckButton)>,
    language: gtk::DropDown,
    alongside: gtk::CheckButton,
    encrypt: gtk::CheckButton,
    phrase: gtk::PasswordEntry,
    phrase_again: gtk::PasswordEntry,
    nvidia: gtk::CheckButton,
}

impl Form {
    fn chosen(&self) -> Option<&Disk> {
        self.disks.get(self.disk.selected() as usize)
    }

    /// What is wrong with the answers, if anything.
    fn disk_problem(&self) -> Option<&'static str> {
        if self.encrypt.is_active() && self.phrase.text().chars().count() < 8 {
            Some("The disk passphrase needs 8 characters or more.")
        } else if self.encrypt.is_active() && self.phrase.text() != self.phrase_again.text() {
            Some("The two passphrases differ.")
        } else {
            None
        }
    }

    fn problem(&self) -> Option<&'static str> {
        if self.full.text().trim().is_empty() {
            Some("Enter your name.")
        } else if !answers::valid_user(&self.user.text()) {
            Some("The user name must be lower-case letters, digits, - or _.")
        } else if !answers::valid_host(&self.host.text()) {
            Some("The computer name must be letters, digits or -.")
        } else if self.pass.text().is_empty() {
            Some("Choose a password.")
        } else if self.pass.text() != self.again.text() {
            Some("The two passwords differ.")
        } else if !std::path::Path::new("/usr/share/zoneinfo").join(self.zone.text().as_str()).is_file() {
            Some("Unknown time zone. Write it like Asia/Kolkata.")
        } else {
            None
        }
    }
}

/// Runs `mango-install`, sending each line it prints, then `EXIT <ok|failed>`.
fn start_install(args: Vec<String>, password: String, passphrase: Option<String>) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let child = Command::new("sudo").args(["-n", "sh", "-c", "exec mango-install \"$@\" 2>&1", "mango-install"]).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
        let Ok(mut child) = child else {
            let _ = tx.send("ERROR the installer could not be started".into());
            let _ = tx.send("EXIT failed".into());
            return;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = writeln!(stdin, "{password}");
            if let Some(p) = passphrase {
                let _ = writeln!(stdin, "{p}");
            }
        }
        if let Some(out) = child.stdout.take() {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        }
        let ok = child.wait().is_ok_and(|s| s.success());
        let _ = tx.send(format!("EXIT {}", if ok { "ok" } else { "failed" }));
    });
    rx
}

fn build(app: &gtk::Application) {
    let window = gtk::ApplicationWindow::new(app);
    window.set_title(Some("Install Mango OS"));
    window.set_default_size(640, 560);
    window.set_decorated(false); // the window manager draws the title bar

    let disks = answers::disks(&output("lsblk", &["-dnbP", "-o", "NAME,SIZE,MODEL,TYPE,RO"]), &live_disk());
    let names: Vec<String> = disks.iter().map(|d| format!("{}, {} GB ({})", d.model, d.bytes / 1_000_000_000, d.path)).collect();
    let zone = output("timedatectl", &["show", "-P", "Timezone"]);
    let form = Rc::new(Form {
        disk: gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>()),
        disks,
        full: gtk::Entry::new(),
        user: gtk::Entry::new(),
        host: gtk::Entry::builder().text("mango").build(),
        pass: gtk::PasswordEntry::builder().show_peek_icon(true).build(),
        again: gtk::PasswordEntry::builder().show_peek_icon(true).build(),
        zone: gtk::Entry::builder().text(if zone.trim().is_empty() { "UTC" } else { zone.trim() }).build(),
        keymap: gtk::Entry::builder().text("us").build(),
        apps: answers::apps(&std::fs::read_to_string("/usr/local/lib/mango-install/apps").unwrap_or_default())
            .into_iter()
            .map(|a| {
                let check = gtk::CheckButton::with_label(&if a.download { format!("{}  ↓", a.name) } else { a.name.clone() });
                check.set_active(a.on);
                (a, check)
            })
            .collect(),
        language: gtk::DropDown::from_strings(&answers::LANGUAGES.map(|(name, _)| name)),
        alongside: gtk::CheckButton::with_label("Install next to what is there, in the free space"),
        encrypt: gtk::CheckButton::with_label("Encrypt Mango OS (a passphrase is asked at every start)"),
        phrase: gtk::PasswordEntry::builder().show_peek_icon(true).build(),
        phrase_again: gtk::PasswordEntry::builder().show_peek_icon(true).build(),
        nvidia: gtk::CheckButton::with_label("Install NVIDIA's graphics driver"),
    });
    {
        let user = form.user.clone();
        let suggested = std::cell::RefCell::new(String::new());
        form.full.connect_changed(move |full| {
            if user.text() == suggested.borrow().as_str() {
                *suggested.borrow_mut() = answers::user_from(&full.text());
                user.set_text(&suggested.borrow());
            }
        });
    }

    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::SlideLeftRight);
    stack.set_vexpand(true);

    let welcome = page("Install Mango OS", "Puts the system you are trying now on this computer. No internet connection is needed.");
    let logo = mango_ui::mango_logo(120, 120);
    logo.set_vexpand(true);
    welcome.append(&logo);

    let disk = page("Choose a disk", "");
    if form.disks.is_empty() {
        disk.append(&label("No disk of 16 GB or more was found.", "in-warn"));
    } else {
        disk.append(&form.disk);
    }
    let whole = gtk::CheckButton::with_label("Erase the whole disk");
    whole.set_active(true);
    form.alongside.set_group(Some(&whole));
    let found = label("", "in-sub");
    disk.append(&whole);
    disk.append(&form.alongside);
    disk.append(&found);
    disk.append(&form.encrypt);
    let secret = gtk::Box::new(gtk::Orientation::Vertical, 8);
    field(&secret, "Passphrase", &form.phrase);
    field(&secret, "Passphrase again", &form.phrase_again);
    secret.set_visible(false);
    disk.append(&secret);
    form.encrypt.connect_toggled(move |c| secret.set_visible(c.is_active()));
    // Whether there is room next to what is on the chosen disk.
    let look: Rc<dyn Fn()> = {
        let (form, whole, found) = (form.clone(), whole.clone(), found.clone());
        Rc::new(move || {
            let Some(d) = form.chosen() else { return };
            let (free, esp) = answers::room(&output("sudo", &["-n", "env", "LC_ALL=C", "sfdisk", "-F", &d.path]), &output("sudo", &["-n", "sfdisk", "-d", &d.path]));
            let possible = esp && free >= answers::ALONGSIDE;
            form.alongside.set_sensitive(possible);
            if !possible {
                whole.set_active(true);
            }
            found.set_text(&if possible {
                format!("{} GB are free. If Windows uses BitLocker, have your recovery key ready: it may ask for it once.", free / 1_000_000_000)
            } else {
                "To keep another system, first shrink it so that 20 GB or more are unpartitioned (in Windows: Disk Management).".into()
            });
        })
    };
    look();
    form.disk.connect_selected_notify(move |_| look());

    let apps = page("Choose your apps", "Files, Terminal, a photo and PDF viewer and a media player are always included. Apps marked ↓ are downloaded while installing, so connect to the internet first (Wi-Fi is in the menu bar).");
    let list = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let mut group = "";
    for (app, check) in &form.apps {
        if app.group != group {
            group = &app.group;
            list.append(&label(group, "in-group"));
        }
        list.append(check);
    }
    if let Some(chip) = nvidia_chip() {
        list.prepend(&if answers::nvidia_supported(chip) {
            form.nvidia.set_active(true);
            form.nvidia.clone().upcast::<gtk::Widget>()
        } else {
            label("This NVIDIA chip is too old for NVIDIA's current driver; the built-in one is used.", "in-sub").upcast()
        });
    }
    let scroll_apps = gtk::ScrolledWindow::new();
    scroll_apps.set_child(Some(&list));
    scroll_apps.set_vexpand(true);
    apps.append(&scroll_apps);

    let you = page("About you", "");
    field(&you, "Language", &form.language);
    field(&you, "Your name", &form.full);
    field(&you, "User name", &form.user);
    field(&you, "Computer name", &form.host);
    field(&you, "Password", &form.pass);
    field(&you, "Password again", &form.again);
    field(&you, "Time zone", &form.zone);
    field(&you, "Keyboard layout", &form.keymap);
    let layout = label("", "in-warn");
    you.append(&layout);
    form.keymap.connect_changed(move |k| layout.set_text(if k.text() == "us" { "" } else { "You are typing with a US layout now: check your passwords with the eye button." }));
    let you_scroll = gtk::ScrolledWindow::new();
    you_scroll.set_child(Some(&you));

    let confirm = page("Ready to install", "");
    let summary = label("", "in-sub");
    let warning = label("", "in-warn");
    let sure = gtk::CheckButton::with_label("Erase this disk. I have saved anything I need from it.");
    confirm.append(&summary);
    confirm.append(&warning);
    confirm.append(&sure);

    let progress = page("Installing", "Keep the computer switched on.");
    let bar = gtk::ProgressBar::new();
    bar.set_show_text(true);
    let log = label("", "in-log");
    log.set_selectable(true);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&log));
    scroll.set_vexpand(true);
    progress.append(&bar);
    progress.append(&scroll);

    let done = page("Mango OS is installed", "Restart, and remove the USB stick when the screen goes dark.");
    let missed = label("", "in-warn");
    done.append(&missed);

    for (name, p) in [("welcome", welcome.upcast_ref::<gtk::Widget>()), ("disk", disk.upcast_ref()), ("apps", apps.upcast_ref()), ("you", you_scroll.upcast_ref()), ("confirm", confirm.upcast_ref()), ("progress", progress.upcast_ref()), ("done", done.upcast_ref())] {
        stack.add_named(p, Some(name));
    }

    let error = label("", "in-warn");
    let back = gtk::Button::with_label("Back");
    let next = gtk::Button::with_label("Continue");
    next.add_css_class("suggested-action");
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    error.set_hexpand(true);
    buttons.append(&error);
    buttons.append(&back);
    buttons.append(&next);
    back.set_visible(false);

    let show: Rc<dyn Fn(&str)> = {
        let (stack, back, next, error, sure, form, summary, warning) =
            (stack.clone(), back.clone(), next.clone(), error.clone(), sure.clone(), form.clone(), summary.clone(), warning.clone());
        Rc::new(move |name: &str| {
            error.set_text("");
            stack.set_visible_child_name(name);
            back.set_visible(matches!(name, "disk" | "apps" | "you" | "confirm"));
            next.set_visible(name != "progress");
            next.set_sensitive(name != "disk" || !form.disks.is_empty());
            next.set_label(match name {
                "confirm" if form.alongside.is_active() => "Install",
                "confirm" => "Erase and Install",
                "done" => "Restart",
                _ => "Continue",
            });
            if name == "confirm" {
                sure.set_active(false);
                next.set_sensitive(false);
                let chosen: Vec<&str> = form.apps.iter().filter(|(_, c)| c.is_active()).map(|(a, _)| a.name.split(" (").next().unwrap_or(&a.name)).collect();
                summary.set_text(&format!("User {} on a computer named {}. Time zone {}, keyboard {}.\nApps: {}.", form.user.text(), form.host.text(), form.zone.text(), form.keymap.text(), if chosen.is_empty() { "none extra".to_string() } else { chosen.join(", ") }));
                let extra = format!("{}{}", if form.encrypt.is_active() { "\nEncrypted." } else { "" }, if form.nvidia.is_active() { "\nWith NVIDIA's driver." } else { "" });
                summary.set_text(&format!("{}{extra}", summary.text()));
                if let Some(d) = form.chosen() {
                    let gb = d.bytes / 1_000_000_000;
                    if form.alongside.is_active() {
                        warning.set_text(&format!("Mango OS goes into the free space of {} ({}, {gb} GB). What is there now is kept.", d.path, d.model));
                        sure.set_label(Some("I have a backup of anything important."));
                    } else {
                        warning.set_text(&format!("Everything on {} ({}, {gb} GB) will be permanently deleted.", d.path, d.model));
                        sure.set_label(Some("Erase this disk. I have saved anything I need from it."));
                    }
                }
            }
        })
    };
    {
        let next = next.clone();
        sure.connect_toggled(move |c| next.set_sensitive(c.is_active()));
    }
    {
        let (stack, show) = (stack.clone(), show.clone());
        back.connect_clicked(move |_| match stack.visible_child_name().as_deref() {
            Some("apps") => show("disk"),
            Some("you") => show("apps"),
            Some("confirm") => show("you"),
            _ => show("welcome"),
        });
    }
    {
        let (stack, show, form, error, bar, log) = (stack.clone(), show.clone(), form.clone(), error.clone(), bar.clone(), log.clone());
        next.connect_clicked(move |_| match stack.visible_child_name().as_deref() {
            Some("welcome") => show("disk"),
            Some("disk") => match form.disk_problem() {
                Some(p) => error.set_text(p),
                None => show("apps"),
            },
            Some("apps") => show("you"),
            Some("you") => match form.problem() {
                Some(p) => error.set_text(p),
                None => show("confirm"),
            },
            Some("confirm") => {
                let Some(d) = form.chosen() else { return };
                let args = [
                    ("--disk", d.path.clone()),
                    ("--user", form.user.text().into()),
                    ("--fullname", form.full.text().into()),
                    ("--hostname", form.host.text().into()),
                    ("--timezone", form.zone.text().into()),
                    ("--keymap", form.keymap.text().into()),
                    ("--locale", answers::LANGUAGES.get(form.language.selected() as usize).map_or("en_US.UTF-8", |l| l.1).into()),
                    ("--mode", if form.alongside.is_active() { "alongside" } else { "erase" }.into()),
                    ("--encrypt", if form.encrypt.is_active() { "yes" } else { "no" }.into()),
                    ("--nvidia", if form.nvidia.is_active() { "yes" } else { "no" }.into()),
                ];
                let keep: Vec<&str> = form.apps.iter().filter(|(_, c)| c.is_active()).map(|(a, _)| a.id.as_str()).collect();
                let args = args.into_iter().chain([("--apps", keep.join(","))]).flat_map(|(k, v)| [k.to_string(), v]).collect();
                let lines = start_install(args, form.pass.text().into(), form.encrypt.is_active().then(|| form.phrase.text().into()));
                show("progress");
                let (bar, log, show, error, missed) = (bar.clone(), log.clone(), show.clone(), error.clone(), missed.clone());
                let mut warnings = Vec::new();
                let mut text = String::new();
                let mut failure = String::from("The installation failed. The details are above.");
                glib::timeout_add_local(Duration::from_millis(150), move || {
                    while let Ok(line) = lines.try_recv() {
                        if let Some(w) = line.strip_prefix("WARNING ") {
                            warnings.push(w.to_string());
                        }
                        if line == "EXIT ok" {
                            missed.set_text(&warnings.join("\n"));
                            show("done");
                            return glib::ControlFlow::Break;
                        }
                        if line == "EXIT failed" {
                            error.set_text(&failure);
                            return glib::ControlFlow::Break;
                        }
                        if let Some(rest) = line.strip_prefix("STEP ") {
                            if let Some((count, what)) = rest.split_once(' ')
                                && let Some((n, of)) = count.split_once('/')
                                && let (Ok(n), Ok(of)) = (n.parse::<f64>(), of.parse::<f64>())
                            {
                                bar.set_fraction((n - 1.0) / of);
                                bar.set_text(Some(what));
                            }
                        } else if let Some(why) = line.strip_prefix("ERROR ") {
                            failure = why.to_string();
                        }
                        text.push_str(&line);
                        text.push('\n');
                        log.set_text(&text);
                    }
                    bar.pulse();
                    glib::ControlFlow::Continue
                });
            }
            Some("done") => {
                let _ = Command::new("systemctl").arg("reboot").spawn();
            }
            _ => {}
        });
    }

    let root = gtk::Box::new(gtk::Orientation::Vertical, 16);
    root.add_css_class("in-root");
    root.append(&stack);
    root.append(&buttons);
    window.set_child(Some(&root));
    window.present();
}

fn main() -> glib::ExitCode {
    mango_ui::quiet_gpu();
    let app = gtk::Application::builder().application_id("org.mango.installer").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| {
        mango_ui::install_css(CSS);
        mango_ui::watch_config(|_| {});
    });
    app.connect_activate(build);
    app.run_with_args::<&str>(&[])
}
