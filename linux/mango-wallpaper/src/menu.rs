//! The desktop's right-click menu, after the Windows build's. Mango OS for Linux draws no icons on the desktop, so what is
//! made or pasted goes into the Desktop folder, which is then opened so it can be seen.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use mango_ui::{menu_row, show_popup};

const WIDTH: i32 = 220;

pub fn attach(app: &gtk::Application, window: &gtk::ApplicationWindow) {
    let click = gtk::GestureClick::new();
    click.set_button(3);
    let app = app.clone();
    click.connect_pressed(move |_, _, x, y| main_menu(&app, x, y));
    window.add_controller(click);
}

type Slot = Rc<RefCell<Option<gtk::ApplicationWindow>>>;

fn empty_menu() -> (gtk::Box, Slot, Rc<dyn Fn()>) {
    let slot: Slot = Slot::default();
    let close: Rc<dyn Fn()> = {
        let slot = slot.clone();
        Rc::new(move || {
            if let Some(window) = slot.borrow_mut().take() {
                window.close();
            }
        })
    };
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.add_css_class("menu");
    content.set_width_request(WIDTH);
    (content, slot, close)
}

/// Opens the menu with its corner at the pointer, moved left or up as far as needed to stay on the screen.
fn show_at(app: &gtk::Application, content: &gtk::Box, x: f64, y: f64) -> gtk::ApplicationWindow {
    let (_, width, _, _) = content.measure(gtk::Orientation::Horizontal, -1);
    let (_, height, _, _) = content.measure(gtk::Orientation::Vertical, width.max(WIDTH));
    let screen = gdk::Display::default()
        .and_then(|d| d.monitors().item(0).and_downcast::<gdk::Monitor>())
        .map(|m| m.geometry());
    let (mut left, mut top) = (x as i32, y as i32);
    if let Some(screen) = screen {
        // The padding of the menu is not in the size of a box that is not on the screen yet.
        left = left.min(screen.width() - width.max(WIDTH) - 18).max(8);
        top = top.min(screen.height() - height - 18).max(30);
    }
    show_popup(app, "mango-desktopmenu", content, gtk::Align::Start, gtk::Align::Start, (top, 0, 0, left))
}

fn desktop() -> PathBuf {
    let dir = glib::user_special_dir(glib::UserDirectory::Desktop)
        .filter(|d| *d != glib::home_dir())
        .unwrap_or_else(|| glib::home_dir().join("Desktop"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// `name`, or `name 2`, `name 3` ... : the first that is free in `dir`.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    let mut path = dir.join(name);
    let mut n = 2;
    while path.symlink_metadata().is_ok() {
        path = dir.join(format!("{stem} {n}{extension}"));
        n += 1;
    }
    path
}

fn show_in_finder(dir: &Path) {
    mango_core::spawn_sibling_with("mango-finder", &[&dir.to_string_lossy()]);
}

fn settings(page: &'static str) -> impl Fn() {
    move || mango_core::spawn_sibling_with("mango-system", &["settings", page])
}

fn main_menu(app: &gtk::Application, x: f64, y: f64) {
    let (content, slot, close) = empty_menu();
    let separator = || content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    content.append(&menu_row("New Folder", "", false, &close, || {
        let dir = desktop();
        match std::fs::create_dir(free_path(&dir, "New Folder")) {
            Ok(()) => show_in_finder(&dir),
            Err(e) => eprintln!("mango-wallpaper: could not make a folder: {e}"),
        }
    }));
    content.append(&menu_row("New Text Document", "", false, &close, || {
        let dir = desktop();
        match std::fs::File::create_new(free_path(&dir, "New Text Document.txt")) {
            Ok(_) => show_in_finder(&dir),
            Err(e) => eprintln!("mango-wallpaper: could not make a document: {e}"),
        }
    }));
    separator();

    // Paste keeps the menu open until the clipboard is read: only the window with the keyboard may read it.
    let stay: Rc<dyn Fn()> = Rc::new(|| {});
    let paste = {
        let (slot, close) = (slot.clone(), close.clone());
        menu_row("Paste", "", false, &stay, move || {
            let Some(window) = slot.borrow().clone() else { return };
            let (clipboard, close) = (window.clipboard(), close.clone());
            glib::spawn_future_local(async move {
                let value = clipboard.read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT).await;
                close();
                let Ok(Ok(list)) = value.map(|v| v.get::<gdk::FileList>()) else { return };
                let sources: Vec<PathBuf> = list.files().iter().filter_map(|f| f.path()).collect();
                paste_into_desktop(sources).await;
            });
        })
    };
    paste.set_sensitive(false);
    content.append(&paste);
    separator();

    content.append(&menu_row("Open Desktop Folder", "", false, &close, || show_in_finder(&desktop())));
    content.append(&menu_row("Open in Terminal", "", false, &close, || {
        mango_core::spawn_sibling_with("mango-terminal", &[&desktop().to_string_lossy()]);
    }));
    separator();

    {
        let app = app.clone();
        content.append(&menu_row("Add Widget", "\u{203A}", false, &close, move || {
            // After this click is over, so the new menu does not receive it.
            let app = app.clone();
            glib::idle_add_local_once(move || widget_menu(&app, x, y));
        }));
    }
    content.append(&menu_row("Edit Widgets", "", false, &close, settings("mango:Desktop & Stage")));
    separator();
    content.append(&menu_row("Change Wallpaper\u{2026}", "", false, &close, settings("personalization")));
    content.append(&menu_row("Display Settings\u{2026}", "", false, &close, settings("system")));

    let window = show_at(app, &content, x, y);
    *slot.borrow_mut() = Some(window.clone());
    // The clipboard is known once the menu has the keyboard.
    let clipboard = window.clipboard();
    let update = move |clipboard: &gdk::Clipboard| paste.set_sensitive(clipboard.formats().contains_type(gdk::FileList::static_type()));
    update(&clipboard);
    let handler = clipboard.connect_changed(update);
    let handler = RefCell::new(Some(handler));
    window.connect_unrealize(move |_| {
        if let Some(handler) = handler.borrow_mut().take() {
            clipboard.disconnect(handler);
        }
    });
}

async fn paste_into_desktop(sources: Vec<PathBuf>) {
    let dir = desktop();
    let target = dir.clone();
    let pasted = gio::spawn_blocking(move || {
        let mut pasted = false;
        for source in sources {
            let Some(name) = source.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
            // A folder pasted into itself would be copied for ever.
            if target.starts_with(&source) {
                continue;
            }
            let free = free_path(&target, &name);
            pasted |= std::process::Command::new("cp").arg("-a").arg("--").arg(&source).arg(&free).status().is_ok_and(|s| s.success());
        }
        pasted
    })
    .await
    .unwrap_or(false);
    if pasted {
        show_in_finder(&dir);
    }
}

fn widget_menu(app: &gtk::Application, x: f64, y: f64) {
    let (content, slot, close) = empty_menu();
    for kind in mango_core::widgets::KINDS {
        let name = match kind {
            "Stats" => "System Stats",
            "Year" => "Year Progress",
            "SpeedTest" => "Speed Test",
            other => other,
        };
        content.append(&menu_row(name, "", false, &close, move || {
            mango_core::widgets::add(kind, "Small");
            let mut config = mango_core::Config::load();
            if !config.widgets_enabled {
                config.widgets_enabled = true;
                let _ = config.save();
            }
        }));
    }
    *slot.borrow_mut() = Some(show_at(app, &content, x, y));
}
