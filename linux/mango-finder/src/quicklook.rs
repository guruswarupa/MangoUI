//! Quick Look: Space shows the selected item large, without opening it. The arrow keys move through the folder while it
//! is open, Return opens the item, Space or Esc closes. Pictures, PDFs, video, sound, text, folders and archives have
//! their own view; anything else shows its icon and details.

use std::{
    cell::Cell,
    path::PathBuf,
    process::Command,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};

use super::{Entry, Finder, date_text, fsops, item_icon};

/// The most of a text file, the most pages of a PDF and the most lines of a list that are shown.
const TEXT_BYTES: usize = 64 * 1024;
const PDF_PAGES: u32 = 12;
const LIST_LINES: usize = 300;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Picture,
    Pdf,
    Media,
    Folder,
    Archive,
    Text,
    Other,
}

fn kind_of(e: &Entry) -> Kind {
    let name = e.name.to_lowercase();
    let ends = |list: &[&str]| list.iter().any(|x| name.ends_with(x));
    if e.kind == "Application" || e.used.is_some() || e.kind == "Drive" {
        Kind::Other
    } else if e.is_dir {
        Kind::Folder
    } else if e.ctype.starts_with("image/") {
        Kind::Picture
    } else if e.ctype == "application/pdf" {
        Kind::Pdf
    } else if e.ctype.starts_with("video/") || e.ctype.starts_with("audio/") {
        Kind::Media
    } else if ends(&[".zip", ".tar", ".tar.gz", ".tgz", ".tar.xz", ".tar.zst", ".tar.bz2", ".7z", ".iso", ".deb"]) {
        Kind::Archive
    } else if looks_like_text(&e.path) {
        Kind::Text
    } else {
        Kind::Other
    }
}

/// The start of the file, if it reads as text (by content: many text files have no telling name).
pub(super) fn looks_like_text(path: &str) -> bool {
    read_start(path, 4096).is_some_and(|bytes| !bytes.contains(&0) && std::str::from_utf8(&bytes).map_or_else(|e| e.valid_up_to() + 4 > bytes.len(), |_| true))
}

fn read_start(path: &str, most: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    // Only ordinary files: reading a pipe or a device would wait for ever.
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(most as u64).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// The text of a file, or of its first `most` bytes.
pub(super) fn text_of(path: &str, most: usize) -> String {
    String::from_utf8_lossy(&read_start(path, most).unwrap_or_default()).into_owned()
}

/// Draws the first `pages` pages of a PDF as pictures (`pdftoppm`, from Poppler). Slow: not for the main thread.
pub(super) fn pdf_pages(path: &str, pages: u32) -> Vec<gdk::gdk_pixbuf::Pixbuf> {
    static RUN: AtomicU32 = AtomicU32::new(0);
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("mango-quicklook-{}-{}", std::process::id(), RUN.fetch_add(1, Ordering::Relaxed)));
    if std::fs::create_dir_all(&dir).is_err() {
        return Vec::new();
    }
    let _ = Command::new("pdftoppm").args(["-png", "-r", "96", "-f", "1", "-l", &pages.to_string(), "--"]).arg(path).arg(dir.join("p")).output();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).collect();
    files.sort();
    let drawn = files.iter().filter_map(|f| gdk::gdk_pixbuf::Pixbuf::from_file(f).ok()).collect();
    let _ = std::fs::remove_dir_all(&dir);
    drawn
}

/// What an archive holds, one name to a line.
fn archive_names(path: &str) -> String {
    let out = Command::new("bsdtar").args(["-tf"]).arg(path).output();
    let Ok(out) = out else { return "Cannot read this archive.".into() };
    let names = String::from_utf8_lossy(&out.stdout);
    let mut shown: Vec<&str> = names.lines().take(LIST_LINES).collect();
    if names.lines().count() > LIST_LINES {
        shown.push("\u{2026}");
    }
    if shown.is_empty() { "Cannot read this archive.".into() } else { shown.join("\n") }
}

fn picture(pixbuf: &gdk::gdk_pixbuf::Pixbuf) -> gtk::Picture {
    let picture = gtk::Picture::for_paintable(&gdk::Texture::for_pixbuf(pixbuf));
    picture.set_content_fit(gtk::ContentFit::Contain);
    picture.set_can_shrink(true);
    picture
}

fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(child));
    scroll.set_vexpand(true);
    scroll.set_hexpand(true);
    scroll
}

fn text_view(text: &str) -> gtk::ScrolledWindow {
    let view = gtk::TextView::new();
    view.set_editable(false);
    view.set_cursor_visible(false);
    view.set_monospace(true);
    view.set_left_margin(10);
    view.set_top_margin(8);
    view.buffer().set_text(text);
    scrolled(&view)
}

fn facts(e: &Entry) -> String {
    let mut parts = vec![e.kind.clone()];
    if e.is_dir {
        let n = std::fs::read_dir(&e.path).map(|r| r.count()).unwrap_or(0);
        parts.push(format!("{n} item{}", if n == 1 { "" } else { "s" }));
    } else {
        parts.push(fsops::human_size(e.size));
    }
    if e.modified > 0 {
        parts.push(date_text(e.modified));
    }
    parts.join("  \u{B7}  ")
}

fn large_icon(e: &Entry) -> gtk::Box {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
    column.set_vexpand(true);
    column.set_valign(gtk::Align::Center);
    let icon = item_icon(e, 128);
    icon.set_halign(gtk::Align::Center);
    column.append(&icon);
    column
}

/// Fills `stage` with the view of `e`. `current` says whether it is still the item being looked at when slow work ends.
fn show(stage: &gtk::Box, e: &Entry, current: Rc<dyn Fn() -> bool>) {
    while let Some(child) = stage.first_child() {
        // A film or song that is playing stops with the view.
        if let Some(stream) = child.downcast_ref::<gtk::Video>().and_then(|v| v.media_stream()) {
            stream.pause();
        }
        stage.remove(&child);
    }
    match kind_of(e) {
        Kind::Picture => {
            let (stage, e) = (stage.clone(), e.clone());
            let path = e.path.clone();
            glib::spawn_future_local(async move {
                let loaded = gio::spawn_blocking(move || {
                    // Read at no more than the window can show, so that a huge photograph opens quickly.
                    let (_, w, h) = gdk::gdk_pixbuf::Pixbuf::file_info(&path)?;
                    let small = if w > 1600 || h > 1200 { gdk::gdk_pixbuf::Pixbuf::from_file_at_scale(&path, 1600, 1200, true) } else { gdk::gdk_pixbuf::Pixbuf::from_file(&path) };
                    let small = small.ok()?;
                    let turned = small.apply_embedded_orientation().unwrap_or(small);
                    Some((turned.read_pixel_bytes().to_vec(), turned.width(), turned.height(), turned.rowstride(), turned.has_alpha()))
                })
                .await
                .ok()
                .flatten();
                if !current() {
                    return;
                }
                match loaded {
                    Some((bytes, w, h, stride, alpha)) => {
                        let pixbuf = gdk::gdk_pixbuf::Pixbuf::from_bytes(&glib::Bytes::from_owned(bytes), gdk::gdk_pixbuf::Colorspace::Rgb, alpha, 8, w, h, stride);
                        let picture = picture(&pixbuf);
                        picture.set_vexpand(true);
                        stage.append(&picture);
                    }
                    None => stage.append(&large_icon(&e)),
                }
            });
        }
        Kind::Pdf => {
            let waiting = gtk::Label::new(Some("Loading\u{2026}"));
            waiting.set_vexpand(true);
            stage.append(&waiting);
            let (stage, e) = (stage.clone(), e.clone());
            let path = e.path.clone();
            glib::spawn_future_local(async move {
                let pages = gio::spawn_blocking(move || {
                    pdf_pages(&path, PDF_PAGES).into_iter().map(|p| (p.read_pixel_bytes().to_vec(), p.width(), p.height(), p.rowstride(), p.has_alpha())).collect::<Vec<_>>()
                })
                .await
                .unwrap_or_default();
                if !current() {
                    return;
                }
                stage.remove(&waiting);
                if pages.is_empty() {
                    stage.append(&large_icon(&e));
                    return;
                }
                let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
                for (bytes, w, h, stride, alpha) in pages {
                    let pixbuf = gdk::gdk_pixbuf::Pixbuf::from_bytes(&glib::Bytes::from_owned(bytes), gdk::gdk_pixbuf::Colorspace::Rgb, alpha, 8, w, h, stride);
                    let page = picture(&pixbuf);
                    // As wide as the window, and as tall as that makes it.
                    page.set_size_request(-1, (700 * h / w.max(1)).min(1000));
                    column.append(&page);
                }
                stage.append(&scrolled(&column));
            });
        }
        Kind::Media => {
            let video = gtk::Video::for_filename(Some(&e.path));
            video.set_autoplay(true);
            video.set_vexpand(true);
            stage.append(&video);
        }
        Kind::Folder => {
            let mut inside: Vec<(bool, String)> = std::fs::read_dir(&e.path)
                .into_iter()
                .flatten()
                .flatten()
                .map(|f| (f.path().is_dir(), f.file_name().to_string_lossy().into_owned()))
                .filter(|(_, name)| !name.starts_with('.'))
                .collect();
            // Folders first, each group by name.
            inside.sort_by_key(|(dir, name)| (!dir, name.to_lowercase()));
            if inside.is_empty() {
                stage.append(&large_icon(e));
                return;
            }
            let list = gtk::Box::new(gtk::Orientation::Vertical, 2);
            for (dir, name) in inside.into_iter().take(LIST_LINES) {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                row.add_css_class("ql-row");
                let (mime, _) = gio::content_type_guess(Some(&name), None);
                let icon = if dir { gtk::Image::from_icon_name("folder") } else { gtk::Image::from_gicon(&gio::content_type_get_icon(&mime)) };
                icon.set_pixel_size(20);
                row.append(&icon);
                let label = gtk::Label::new(Some(&name));
                label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                label.set_xalign(0.0);
                row.append(&label);
                list.append(&row);
            }
            stage.append(&scrolled(&list));
        }
        Kind::Archive => {
            let view = text_view("Loading\u{2026}");
            stage.append(&view);
            let path = e.path.clone();
            glib::spawn_future_local(async move {
                let names = gio::spawn_blocking(move || archive_names(&path)).await.unwrap_or_default();
                if let Some(text) = view.child().and_downcast::<gtk::TextView>() {
                    text.buffer().set_text(&names);
                }
            });
        }
        Kind::Text => stage.append(&text_view(&text_of(&e.path, TEXT_BYTES))),
        Kind::Other => stage.append(&large_icon(e)),
    }
}

impl Finder {
    /// Selects the item `by` places further on, and returns it.
    fn step_selection(self: &Rc<Self>, by: i32) -> Option<Entry> {
        let count = self.state.borrow().shown.len() as i32;
        if count == 0 {
            return None;
        }
        let at = self.selected_indices().first().map(|i| *i as i32).unwrap_or(0);
        let next = (at + by).clamp(0, count - 1);
        let in_grid = self.stack.visible_child_name().as_deref() == Some("icons");
        if in_grid {
            self.flow.unselect_all();
            if let Some(child) = self.flow.child_at_index(next) {
                self.flow.select_child(&child);
                child.grab_focus();
            }
        } else {
            self.list.unselect_all();
            if let Some(row) = self.list.row_at_index(next) {
                self.list.select_row(Some(&row));
                row.grab_focus();
            }
        }
        self.state.borrow().shown.get(next as usize).cloned()
    }

    pub(super) fn quick_look(self: &Rc<Self>) {
        let Some(first) = self.selected().into_iter().next() else { return };
        let window = gtk::Window::new();
        window.set_transient_for(Some(&self.window));
        window.set_modal(true);
        window.set_default_size(760, 540);
        window.set_decorated(false);
        window.add_css_class("finder");
        window.add_css_class("quicklook");

        window.add_css_class(if mango_ui::is_dark() { "dark" } else { "light" });
        // The name and the close button are in the window's title bar.
        let info = gtk::Label::new(None);
        info.add_css_class("fin-sub");
        info.set_ellipsize(gtk::pango::EllipsizeMode::End);
        info.set_xalign(0.0);
        info.set_hexpand(true);
        let open = gtk::Button::with_label("Open");
        open.add_css_class("ql-open");
        open.set_focusable(false);
        open.set_valign(gtk::Align::Center);
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        header.add_css_class("ql-header");
        header.append(&info);
        header.append(&open);
        let stage = gtk::Box::new(gtk::Orientation::Vertical, 0);
        stage.add_css_class("ql-stage");
        stage.set_vexpand(true);
        let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
        body.append(&header);
        body.append(&stage);
        window.set_child(Some(&body));

        let generation = Rc::new(Cell::new(0u64));
        let fill: Rc<dyn Fn(Entry)> = {
            let (info, stage, open, me) = (info.clone(), stage.clone(), open.clone(), Rc::downgrade(self));
            let window = window.downgrade();
            Rc::new(move |e: Entry| {
                generation.set(generation.get() + 1);
                let (mine, generation, window) = (generation.get(), generation.clone(), window.clone());
                info.set_text(&facts(&e));
                open.set_visible(me.upgrade().is_some_and(|f| !f.in_trash()));
                if let Some(w) = window.upgrade() {
                    w.set_title(Some(&e.name));
                }
                show(&stage, &e, Rc::new(move || generation.get() == mine && window.upgrade().is_some_and(|w| w.is_visible())));
            })
        };
        fill(first);

        let open_it: Rc<dyn Fn()> = {
            let (me, window) = (Rc::downgrade(self), window.downgrade());
            Rc::new(move || {
                let Some(finder) = me.upgrade() else { return };
                if finder.in_trash() {
                    return;
                }
                if let Some(w) = window.upgrade() {
                    w.close();
                }
                finder.open_selected();
            })
        };
        {
            let open_it = open_it.clone();
            open.connect_clicked(move |_| open_it());
        }
        {
            // Stop whatever is playing.
            let stage = stage.clone();
            window.connect_close_request(move |_| {
                while let Some(child) = stage.first_child() {
                    if let Some(stream) = child.downcast_ref::<gtk::Video>().and_then(|v| v.media_stream()) {
                        stream.pause();
                    }
                    stage.remove(&child);
                }
                glib::Propagation::Proceed
            });
        }
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        {
            let (me, window) = (Rc::downgrade(self), window.downgrade());
            keys.connect_key_pressed(move |_, key, _, _| {
                let step = match key {
                    gdk::Key::Escape | gdk::Key::space => {
                        if let Some(w) = window.upgrade() {
                            w.close();
                        }
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::Return | gdk::Key::KP_Enter => {
                        open_it();
                        return glib::Propagation::Stop;
                    }
                    gdk::Key::Left | gdk::Key::Up => -1,
                    gdk::Key::Right | gdk::Key::Down => 1,
                    _ => return glib::Propagation::Proceed,
                };
                if let Some(e) = me.upgrade().and_then(|f| f.step_selection(step)) {
                    fill(e);
                }
                glib::Propagation::Stop
            });
        }
        window.add_controller(keys);
        window.present();
    }
}
