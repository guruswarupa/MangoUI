//! mango-polkit: the password box that appears when something asks to run as administrator. It registers with polkit as
//! this session's authentication agent and waits; polkit calls it, it asks for the password, and polkit's helper
//! checks it.

mod session;

use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use gtk4::{self as gtk, gio, glib, prelude::*};
use session::Session;

const PATH: &str = "/org/mango/PolkitAgent";
const POLKIT: &str = "org.freedesktop.PolicyKit1";
const AUTHORITY: &str = "/org/freedesktop/PolicyKit1/Authority";
const TRIES: u32 = 3;

const INTERFACE: &str = r#"<node>
  <interface name="org.freedesktop.PolicyKit1.AuthenticationAgent">
    <method name="BeginAuthentication">
      <arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/>
      <arg type="a{ss}" direction="in"/><arg type="s" direction="in"/><arg type="a(sa{sv})" direction="in"/>
    </method>
    <method name="CancelAuthentication"><arg type="s" direction="in"/></method>
  </interface>
</node>"#;

const CSS: &str = "
.pk-card { background: @mango_popup_bg; color: @mango_text; border: 1px solid @mango_popup_border; border-radius: 18px; padding: 26px 30px 20px 30px; box-shadow: 0 24px 70px rgba(0,0,0,0.45); }
.pk-title { font-size: 16px; font-weight: 700; }
.pk-message { font-size: 13px; }
.pk-detail { font-size: 11.5px; opacity: 0.55; }
.pk-error { font-size: 12.5px; color: #FF5F57; font-weight: 600; }
.pk-card passwordentry { min-height: 34px; border-radius: 9px; }
.pk-card button { border-radius: 9px; padding: 6px 18px; }
";

struct Request {
    message: String,
    action: String,
    cookie: String,
    uid: u32,
    reply: gio::DBusMethodInvocation,
}

struct Dialog {
    request: Request,
    window: gtk::ApplicationWindow,
    entry: gtk::PasswordEntry,
    error: gtk::Label,
    unlock: gtk::Button,
    session: Option<Session>,
    tries: u32,
}

#[derive(Default)]
struct Agent {
    open: Option<Dialog>,
    waiting: VecDeque<Request>,
}

type Shared = Rc<RefCell<Agent>>;

/// The user to ask for, from the identities polkit offers: you if you are one of them, else the first.
fn choose_uid(identities: &glib::Variant, own: u32) -> Option<u32> {
    let uids: Vec<u32> = identities
        .iter()
        .filter(|i| i.child_value(0).str() == Some("unix-user"))
        .filter_map(|i| glib::VariantDict::new(Some(&i.child_value(1))).lookup::<u32>("uid").ok().flatten())
        .collect();
    uids.iter().find(|u| **u == own).or_else(|| uids.first()).copied()
}

fn user_name(uid: u32) -> String {
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    passwd
        .lines()
        .map(|l| l.split(':').collect::<Vec<_>>())
        .find(|f| f.len() > 4 && f[2] == uid.to_string())
        .map(|f| f[4].split(',').next().filter(|n| !n.is_empty()).unwrap_or(f[0]).to_string())
        .unwrap_or_else(|| "administrator".into())
}

fn own_uid() -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0)
}

/// Ends the request on screen: tells polkit how it went and shows the next one.
fn finish(app: &gtk::Application, agent: &Shared, ok: bool) {
    let Some(dialog) = agent.borrow_mut().open.take() else { return };
    if let Some(s) = &dialog.session
        && !ok
    {
        s.cancel();
    }
    dialog.window.destroy();
    if ok {
        dialog.request.reply.return_value(None);
    } else {
        dialog.request.reply.return_dbus_error("org.freedesktop.PolicyKit1.Error.Cancelled", "The request was not allowed");
    }
    let next = agent.borrow_mut().waiting.pop_front();
    if let Some(request) = next {
        show(app, agent, request);
    }
}

/// Starts one try: a new session with polkit's helper for the request on screen.
fn begin_try(app: &gtk::Application, agent: &Shared) {
    let session = {
        let me = agent.borrow();
        let Some(d) = &me.open else { return };
        Session::new(d.request.uid, &d.request.cookie)
    };
    let Some(session) = session else { return finish(app, agent, false) };
    {
        let weak = Rc::downgrade(agent);
        session.0.connect_local("request", false, move |_| {
            let agent = weak.upgrade()?;
            let me = agent.borrow();
            let d = me.open.as_ref()?;
            d.entry.set_sensitive(true);
            d.entry.grab_focus();
            None
        });
    }
    for signal in ["show-info", "show-error"] {
        let weak = Rc::downgrade(agent);
        session.0.connect_local(signal, false, move |values| {
            let agent = weak.upgrade()?;
            let text = values.get(1)?.get::<String>().ok()?;
            agent.borrow().open.as_ref()?.error.set_text(&text);
            None
        });
    }
    {
        let (weak, app, this) = (Rc::downgrade(agent), app.clone(), session.0.downgrade());
        session.0.connect_local("completed", false, move |values| {
            let agent = weak.upgrade()?;
            let gained = values.get(1)?.get::<bool>().ok()?;
            let again = {
                let mut me = agent.borrow_mut();
                let d = me.open.as_mut()?;
                // an answer from a try that has since been replaced
                if d.session.as_ref().map(|s| s.0.clone()) != this.upgrade() {
                    return None;
                }
                d.tries += 1;
                !gained && d.tries < TRIES
            };
            // Acted on after this signal has been handled: it replaces or drops the session that is emitting it.
            let (agent, app) = (agent.clone(), app.clone());
            glib::idle_add_local_once(move || {
                if !again {
                    return finish(&app, &agent, gained);
                }
                if let Some(d) = &agent.borrow().open {
                    d.error.set_text("That password is not right. Try again.");
                    d.entry.set_text("");
                    d.unlock.set_sensitive(true);
                }
                begin_try(&app, &agent);
            });
            None
        });
    }
    if let Some(d) = agent.borrow_mut().open.as_mut() {
        d.session = Some(session.clone());
    }
    session.initiate();
}

fn show(app: &gtk::Application, agent: &Shared, request: Request) {
    let window = mango_ui::fullscreen_overlay(app, "mango-polkit", true);

    let card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    card.add_css_class("pk-card");
    card.set_halign(gtk::Align::Center);
    card.set_valign(gtk::Align::Center);
    card.set_size_request(340, -1);

    let label = |text: &str, class: &str| {
        let l = gtk::Label::new(Some(text));
        l.add_css_class(class);
        l.set_wrap(true);
        l.set_max_width_chars(40);
        l.set_justify(gtk::Justification::Center);
        l
    };
    card.append(&mango_ui::mango_logo(52, 54));
    card.append(&label("Administrator password", "pk-title"));
    card.append(&label(&request.message, "pk-message"));
    card.append(&label(&request.action, "pk-detail"));
    card.append(&label(&user_name(request.uid), "pk-message"));
    let entry = gtk::PasswordEntry::new();
    entry.set_show_peek_icon(true);
    entry.set_sensitive(false);
    card.append(&entry);
    let error = label("", "pk-error");
    card.append(&error);

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    buttons.set_homogeneous(true);
    let cancel = gtk::Button::with_label("Cancel");
    let unlock = gtk::Button::with_label("Allow");
    unlock.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&unlock);
    card.append(&buttons);
    window.set_child(Some(&card));

    let send: Rc<dyn Fn()> = {
        let (agent, entry, unlock, error) = (Rc::downgrade(agent), entry.clone(), unlock.clone(), error.clone());
        Rc::new(move || {
            let Some(agent) = agent.upgrade() else { return };
            if entry.text().is_empty() || !entry.is_sensitive() {
                return;
            }
            let session = agent.borrow().open.as_ref().and_then(|d| d.session.clone());
            entry.set_sensitive(false);
            unlock.set_sensitive(false);
            error.set_text("");
            if let Some(s) = session {
                s.respond(&entry.text());
            }
        })
    };
    {
        let send = send.clone();
        entry.connect_activate(move |_| send());
    }
    unlock.connect_clicked(move |_| send());
    {
        let (app, agent) = (app.clone(), Rc::downgrade(agent));
        cancel.connect_clicked(move |_| {
            if let Some(a) = agent.upgrade() {
                finish(&app, &a, false);
            }
        });
    }
    {
        // Esc closes the window: the same as Cancel.
        let (app, agent) = (app.clone(), Rc::downgrade(agent));
        window.connect_close_request(move |_| {
            let (app, agent) = (app.clone(), agent.clone());
            glib::idle_add_local_once(move || {
                if let Some(a) = agent.upgrade() {
                    finish(&app, &a, false);
                }
            });
            glib::Propagation::Stop
        });
    }

    agent.borrow_mut().open = Some(Dialog { request, window: window.clone(), entry, error, unlock, session: None, tries: 0 });
    window.present();
    begin_try(app, agent);
}

/// The login session polkit should send its questions for.
fn session_id() -> String {
    std::env::var("XDG_SESSION_ID").unwrap_or_else(|_| std::fs::read_to_string("/proc/self/sessionid").unwrap_or_default().trim().to_string())
}

fn register(app: &gtk::Application) -> Result<(), glib::Error> {
    let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)?;
    let agent: Shared = Shared::default();
    let interface = gio::DBusNodeInfo::for_xml(INTERFACE)?.interfaces()[0].clone();
    let app2 = app.clone();
    bus.register_object(PATH, &interface)
        .method_call(move |connection, sender, _, _, method, params, invocation| {
            // Only polkit itself may make this box appear.
            let owner = connection
                .call_sync(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", "org.freedesktop.DBus", "GetNameOwner", Some(&(POLKIT,).to_variant()), None, gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE)
                .ok()
                .and_then(|v| v.child_value(0).str().map(String::from));
            if sender.is_none() || owner.as_deref() != sender {
                return invocation.return_dbus_error("org.freedesktop.DBus.Error.AccessDenied", "Only polkit may ask");
            }
            let text = |i: usize| params.child_value(i).str().unwrap_or("").to_string();
            if method == "CancelAuthentication" {
                let cookie = text(0);
                invocation.return_value(None);
                let waiting = {
                    let mut me = agent.borrow_mut();
                    let i = me.waiting.iter().position(|r| r.cookie == cookie);
                    i.and_then(|i| me.waiting.remove(i))
                };
                if let Some(r) = waiting {
                    r.reply.return_dbus_error("org.freedesktop.PolicyKit1.Error.Cancelled", "Cancelled");
                } else if agent.borrow().open.as_ref().is_some_and(|d| d.request.cookie == cookie) {
                    finish(&app2, &agent, false);
                }
                return;
            }
            let Some(uid) = choose_uid(&params.child_value(5), own_uid()) else {
                return invocation.return_dbus_error("org.freedesktop.PolicyKit1.Error.Failed", "No user can allow this");
            };
            let request = Request { action: text(0), message: text(1), cookie: text(4), uid, reply: invocation };
            if agent.borrow().open.is_some() {
                agent.borrow_mut().waiting.push_back(request);
            } else {
                show(&app2, &agent, request);
            }
        })
        .build()?;

    let mut details = std::collections::HashMap::new();
    details.insert("session-id".to_string(), session_id().to_variant());
    let locale = std::env::var("LANG").unwrap_or_else(|_| "en_US.UTF-8".into());
    bus.call_sync(
        Some(POLKIT),
        AUTHORITY,
        "org.freedesktop.PolicyKit1.Authority",
        "RegisterAuthenticationAgent",
        Some(&(("unix-session", details), locale.as_str(), PATH).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        5000,
        gio::Cancellable::NONE,
    )?;
    // The shared connection closes when its last reference goes, and polkit then forgets the agent.
    std::mem::forget(bus);
    Ok(())
}

fn main() -> glib::ExitCode {
    mango_ui::quiet_gpu();
    let Some(_lock) = mango_core::single_instance("polkit") else { return glib::ExitCode::SUCCESS };
    let app = gtk::Application::builder().application_id("org.mango.polkit").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|app| {
        mango_ui::install_css(CSS);
        mango_ui::watch_config(|_| {});
        std::mem::forget(app.hold());
        if let Err(e) = register(app) {
            eprintln!("mango-polkit: could not register with polkit: {e}");
            std::process::exit(1); // quit() does nothing this early
        }
    });
    app.connect_activate(|_| {});
    app.run_with_args::<&str>(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn you_are_asked_for_if_you_may_allow_it() {
        let one = |uid: u32| {
            let d = glib::VariantDict::new(None);
            d.insert("uid", uid);
            glib::Variant::tuple_from_iter(["unix-user".to_variant(), d.end()])
        };
        let list = glib::Variant::array_from_iter_with_type(one(0).type_(), [one(0), one(1000)]);
        assert_eq!(choose_uid(&list, 1000), Some(1000));
        assert_eq!(choose_uid(&list, 1001), Some(0));
    }
}
