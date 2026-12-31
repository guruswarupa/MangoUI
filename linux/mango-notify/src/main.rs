//! mango-notify: the notification service. It takes the place of the desktop's own (`org.freedesktop.Notifications`),
//! shows a frosted banner in the top right corner for each notification, keeps a history for the bell in the
//! menu bar, and stays quiet while Focus is on.
//!
//! Files in `$XDG_RUNTIME_DIR/mango/`:
//!   `notifications`   the history, one line per notification: id, app, time, summary, body, icon (tab separated)
//!   `notify-cmd`      what the bell asks for: `clear`, or `dismiss <id>`

use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc, time::Duration};

use gtk4::{self as gtk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

const XML: &str = r#"<node><interface name='org.freedesktop.Notifications'>
<method name='GetCapabilities'><arg type='as' direction='out'/></method>
<method name='Notify'>
  <arg type='s' name='app_name' direction='in'/><arg type='u' name='replaces_id' direction='in'/><arg type='s' name='app_icon' direction='in'/>
  <arg type='s' name='summary' direction='in'/><arg type='s' name='body' direction='in'/><arg type='as' name='actions' direction='in'/>
  <arg type='a{sv}' name='hints' direction='in'/><arg type='i' name='expire_timeout' direction='in'/><arg type='u' direction='out'/>
</method>
<method name='CloseNotification'><arg type='u' direction='in'/></method>
<method name='GetServerInformation'><arg type='s' direction='out'/><arg type='s' direction='out'/><arg type='s' direction='out'/><arg type='s' direction='out'/></method>
<signal name='NotificationClosed'><arg type='u'/><arg type='u'/></signal>
<signal name='ActionInvoked'><arg type='u'/><arg type='s'/></signal>
</interface></node>"#;

const CSS: &str = "
window.mango-notify { background: transparent; }
.note { color: @mango_text; padding: 11px 13px; font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif; }
.note-app { font-size: 11px; opacity: 0.6; }
.note-summary { font-size: 13px; font-weight: 600; }
.note-body { font-size: 12.5px; opacity: 0.85; }
@keyframes note-in { from { opacity: 0; transform: translateX(60px); } to { opacity: 1; transform: none; } }
.note-in { animation: note-in 240ms ease-out; }
.note-thumb { border-radius: 7px; }
button.note-action { min-height: 0; padding: 4px 12px; border-radius: 8px; border: none; box-shadow: none; background: alpha(@mango_text, 0.12); color: @mango_text; font-size: 12px; }
button.note-action:hover { background: alpha(@mango_text, 0.22); }
button.note-close { min-height: 18px; min-width: 18px; padding: 0; margin: 1px; border-radius: 10px; border: 1px solid alpha(@mango_text, 0.2); box-shadow: 0 1px 4px rgba(0, 0, 0, 0.3); background: @mango_popup_bg; color: @mango_text; -gtk-icon-size: 11px; }
";

#[derive(Clone)]
struct Note {
    id: u32,
    app: String,
    time: i64,
    summary: String,
    body: String,
    icon: String,
}

struct Service {
    conn: RefCell<Option<gio::DBusConnection>>,
    window: gtk::ApplicationWindow,
    list: gtk::Box,
    banners: RefCell<Vec<(u32, gtk::Widget)>>,
    history: RefCell<Vec<Note>>,
    next_id: RefCell<u32>,
    focus: RefCell<bool>,
    banners_on: RefCell<bool>,
}

fn run_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("mango"))
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}

impl Service {
    fn save_history(&self) {
        let Some(dir) = run_dir() else { return };
        let _ = std::fs::create_dir_all(&dir);
        let text: Vec<String> = self.history.borrow().iter().map(|n| format!("{}\t{}\t{}\t{}\t{}\t{}", n.id, escape(&n.app), n.time, escape(&n.summary), escape(&n.body), escape(&n.icon))).collect();
        let tmp = dir.join("notifications.tmp");
        if std::fs::write(&tmp, text.join("\n")).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join("notifications"));
        }
    }

    fn emit(&self, signal: &str, params: glib::Variant) {
        if let Some(conn) = self.conn.borrow().as_ref() {
            let _ = conn.emit_signal(None, "/org/freedesktop/Notifications", "org.freedesktop.Notifications", signal, Some(&params));
        }
    }

    fn close(self: &Rc<Self>, id: u32, reason: u32) {
        let mut b = self.banners.borrow_mut();
        if let Some(i) = b.iter().position(|(n, _)| *n == id) {
            let (_, w) = b.remove(i);
            self.list.remove(&w);
            self.emit("NotificationClosed", (id, reason).to_variant());
        }
        if b.is_empty() {
            self.window.set_visible(false);
        }
    }

    fn show_banner(self: &Rc<Self>, note: &Note, actions: &[String], timeout: i32, critical: bool) {
        // A replaced notification takes the old one's place.
        let old = self.banners.borrow().iter().position(|(n, _)| *n == note.id);
        if let Some(i) = old {
            let (_, w) = self.banners.borrow_mut().remove(i);
            self.list.remove(&w);
        }
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.add_css_class("note");
        let icon = mango_ui::notification_icon(&note.app, &note.icon, 34);
        icon.set_valign(gtk::Align::Center);
        let text = gtk::Box::new(gtk::Orientation::Vertical, 1);
        text.set_hexpand(true);
        text.set_valign(gtk::Align::Center);
        let mk = |s: &str, class: &str, lines: i32| {
            let l = gtk::Label::new(Some(s));
            l.add_css_class(class);
            l.set_xalign(0.0);
            l.set_wrap(true);
            l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            l.set_lines(lines);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            l.set_max_width_chars(30);
            l
        };
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let from = mk(&note.app, "note-app", 1);
        from.set_hexpand(true);
        head.append(&from);
        head.append(&mk("now", "note-app", 1));
        text.append(&head);
        text.append(&mk(&note.summary, "note-summary", 2));
        if !note.body.is_empty() {
            // Bodies may carry a little markup; show it as plain text.
            let plain = note.body.replace("<b>", "").replace("</b>", "").replace("<i>", "").replace("</i>", "").replace("<u>", "").replace("</u>", "");
            text.append(&mk(&plain, "note-body", 3));
        }
        let id = note.id;
        // The sender's own buttons ("Reply", "Open folder"): pairs of key and label.
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        for pair in actions.chunks_exact(2).filter(|p| p[0] != "default").take(3) {
            let button = gtk::Button::with_label(&pair[1]);
            button.add_css_class("note-action");
            button.set_focusable(false);
            let (me, key) = (self.clone(), pair[0].clone());
            button.connect_clicked(move |_| {
                me.emit("ActionInvoked", (id, key.as_str()).to_variant());
                me.close(id, 2);
            });
            buttons.append(&button);
        }
        if buttons.first_child().is_some() {
            buttons.set_margin_top(6);
            text.append(&buttons);
        }
        row.append(&icon);
        row.append(&text);
        if let Some(path) = mango_ui::notification_picture(&note.icon) {
            let picture = gtk::Picture::for_filename(path);
            picture.set_content_fit(gtk::ContentFit::Cover);
            picture.set_can_shrink(true);
            let frame = gtk::ScrolledWindow::new(); // holds the picture to the thumbnail's size
            frame.set_policy(gtk::PolicyType::External, gtk::PolicyType::External);
            frame.set_size_request(56, 40);
            frame.set_valign(gtk::Align::Center);
            frame.set_child(Some(&picture));
            frame.add_css_class("note-thumb");
            row.append(&frame);
        }

        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("note-close");
        close.set_halign(gtk::Align::Start);
        close.set_valign(gtk::Align::Start);
        close.set_focusable(false);
        close.set_visible(false);

        let card = gtk::Overlay::new();
        card.set_child(Some(&mango_ui::frost_top_right(16.0)));
        card.add_overlay(&row);
        card.set_measure_overlay(&row, true);
        card.add_overlay(&close);
        // The width is set on the content itself, so that wrapped text is measured at the width it is shown in.
        row.set_size_request(330, -1);
        card.set_margin_bottom(8);

        // While the pointer is on it, it shows its close button and does not go away.
        let hovered = Rc::new(std::cell::Cell::new(false));
        let motion = gtk::EventControllerMotion::new();
        {
            let (close, hovered) = (close.clone(), hovered.clone());
            motion.connect_enter(move |_, _, _| {
                hovered.set(true);
                close.set_visible(true);
            });
        }
        {
            let (close, hovered) = (close.clone(), hovered.clone());
            motion.connect_leave(move |_| {
                hovered.set(false);
                close.set_visible(false);
            });
        }
        card.add_controller(motion);
        {
            let me = self.clone();
            close.connect_clicked(move |_| me.close(id, 2));
        }
        let click = gtk::GestureClick::new();
        {
            let (me, has_default) = (self.clone(), actions.iter().any(|a| a == "default"));
            click.connect_released(move |_, _, _, _| {
                if has_default {
                    me.emit("ActionInvoked", (id, "default").to_variant());
                }
                me.close(id, 2);
            });
        }
        row.add_controller(click);

        // Slides in from the edge (drawn only: the window keeps the card's full size from the start).
        card.add_css_class("note-in");
        let holder = card;

        self.list.prepend(&holder);
        self.banners.borrow_mut().push((id, holder.clone().upcast()));
        self.window.set_visible(true);
        self.window.present();

        // They go by themselves (critical ones and ones that ask for no timeout stay).
        let ms = match timeout {
            0 => 0,
            t if t > 0 => t as u32,
            _ => 5000,
        };
        if ms > 0 && !critical {
            let (me, shown) = (self.clone(), holder.downgrade());
            glib::timeout_add_local(Duration::from_millis(ms as u64), move || {
                if hovered.get() {
                    return glib::ControlFlow::Continue;
                }
                // Not if a newer notification has taken its place under the same number.
                if shown.upgrade().is_some_and(|s| s.parent().is_some()) {
                    me.close(id, 1);
                }
                glib::ControlFlow::Break
            });
        }
    }

    fn notify(self: &Rc<Self>, params: glib::Variant) -> u32 {
        let Some((app, replaces, icon, summary, body, actions, hints, timeout)) =
            params.get::<(String, u32, String, String, String, Vec<String>, HashMap<String, glib::Variant>, i32)>()
        else {
            return 0;
        };
        let id = if replaces != 0 {
            replaces
        } else {
            let mut n = self.next_id.borrow_mut();
            *n += 1;
            *n
        };
        let urgency = hints.get("urgency").and_then(|v| v.get::<u8>()).unwrap_or(1);
        let icon = hints.get("image-path").and_then(|v| v.get::<String>()).unwrap_or(icon);
        let app = if app.is_empty() { "Notification".to_string() } else { app };
        let now = glib::real_time() / 1_000_000;
        let note = Note { id, app, time: now, summary, body, icon };
        {
            let mut h = self.history.borrow_mut();
            h.retain(|n| n.id != id);
            h.push(note.clone());
            let extra = h.len().saturating_sub(60);
            h.drain(..extra);
        }
        self.save_history();
        // Transient ones (a volume bar, say) are not kept in the history but are still shown.
        let quiet = *self.focus.borrow() && urgency < 2;
        if *self.banners_on.borrow() && !quiet {
            self.show_banner(&note, &actions, timeout, urgency >= 2);
        }
        id
    }

    /// What the bell asked for.
    fn poll_commands(self: &Rc<Self>) {
        let Some(dir) = run_dir() else { return };
        let file = dir.join("notify-cmd");
        let Ok(text) = std::fs::read_to_string(&file) else { return };
        let _ = std::fs::remove_file(&file);
        for line in text.lines() {
            if line.trim() == "clear" {
                let ids: Vec<u32> = self.history.borrow().iter().map(|n| n.id).collect();
                self.history.borrow_mut().clear();
                for id in ids {
                    self.close(id, 2);
                }
            } else if let Some(id) = line.strip_prefix("dismiss ").and_then(|n| n.trim().parse::<u32>().ok()) {
                self.history.borrow_mut().retain(|n| n.id != id);
                self.close(id, 2);
            }
        }
        self.save_history();
    }
}

fn main() -> glib::ExitCode {
    mango_ui::quiet_gpu();
    let Some(_lock) = mango_core::single_instance("notify") else {
        eprintln!("mango-notify is already running");
        return glib::ExitCode::SUCCESS;
    };
    let app = gtk::Application::builder().application_id("org.mango.notify").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| mango_ui::install_css(CSS));
    app.connect_activate(|app| {
        if !app.windows().is_empty() {
            return;
        }
        let window = gtk::ApplicationWindow::new(app);
        window.add_css_class("mango-notify");
        window.init_layer_shell();
        window.set_namespace(Some("mango-notify"));
        window.set_layer(Layer::Overlay);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Right, true);
        window.set_margin(Edge::Top, 38);
        window.set_margin(Edge::Right, 10);
        window.set_exclusive_zone(-1);
        window.set_keyboard_mode(KeyboardMode::None);
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        window.set_child(Some(&list));
        // A window with nothing in it is never shown; the first banner brings it up.
        let service = Rc::new(Service {
            conn: RefCell::new(None),
            window: window.clone(),
            list,
            banners: RefCell::new(Vec::new()),
            history: RefCell::new(Vec::new()),
            next_id: RefCell::new(0),
            focus: RefCell::new(false),
            banners_on: RefCell::new(true),
        });
        std::mem::forget(window);

        {
            let service = service.clone();
            mango_ui::watch_config(move |c| {
                *service.focus.borrow_mut() = c.focus_active();
                *service.banners_on.borrow_mut() = c.notification_banners;
            });
        }
        {
            // Focus can end by itself at a set time.
            let for_focus = service.clone();
            glib::timeout_add_local(Duration::from_secs(5), move || {
                *for_focus.focus.borrow_mut() = mango_core::Config::load().focus_active();
                glib::ControlFlow::Continue
            });
            let for_cmds = service.clone();
            let slow = std::cell::Cell::new(0u32);
            glib::timeout_add_local(Duration::from_millis(200), move || {
                if mango_core::efficiency::skip(&slow) {
                    return glib::ControlFlow::Continue;
                }
                for_cmds.poll_commands();
                glib::ControlFlow::Continue
            });
        }
        service.save_history();

        let info = gio::DBusNodeInfo::for_xml(XML).expect("interface xml");
        let iface = info.lookup_interface("org.freedesktop.Notifications").expect("interface");
        let on_bus = service.clone();
        let owner = gio::bus_own_name(
            gio::BusType::Session,
            "org.freedesktop.Notifications",
            gio::BusNameOwnerFlags::REPLACE | gio::BusNameOwnerFlags::ALLOW_REPLACEMENT,
            move |conn, _| {
                *on_bus.conn.borrow_mut() = Some(conn.clone());
                let service = on_bus.clone();
                let result = conn
                    .register_object("/org/freedesktop/Notifications", &iface)
                    .method_call(move |_, _, _, _, method, params, invocation| match method {
                        "Notify" => {
                            let id = service.notify(params);
                            invocation.return_value(Some(&(id,).to_variant()));
                        }
                        "CloseNotification" => {
                            if let Some((id,)) = params.get::<(u32,)>() {
                                service.close(id, 3);
                                service.history.borrow_mut().retain(|n| n.id != id);
                                service.save_history();
                            }
                            invocation.return_value(None);
                        }
                        "GetCapabilities" => {
                            invocation.return_value(Some(&(vec!["body", "body-markup", "actions", "icon-static", "persistence"],).to_variant()));
                        }
                        "GetServerInformation" => {
                            invocation.return_value(Some(&("Mango OS", "Mango OS", mango_core::VERSION, "1.2").to_variant()));
                        }
                        other => invocation.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", &format!("no method {other}")),
                    })
                    .build();
                if let Err(e) = result {
                    eprintln!("mango-notify: could not register: {e}");
                }
            },
            |_, _| {},
            |_, name| eprintln!("mango-notify: could not own {name} (is another notification service running?)"),
        );
        std::mem::forget(owner);
    });
    app.run_with_args::<&str>(&[])
}
