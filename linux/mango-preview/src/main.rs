//! mango-preview: Preview, the picture viewer. It opens a picture with the others of its folder beside it: arrows move
//! between them, pinch or Ctrl+scroll zooms, drag pans, and the toolbar turns, copies, sets as wallpaper and trashes.

mod canvas;

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use canvas::Canvas;
use gtk4::{self as gtk, gdk, gdk_pixbuf, gio, glib, prelude::*};
use mango_core::media;

const CSS: &str = "
.pv-bar { padding: 6px 10px; border-bottom: 1px solid alpha(@mango_text, 0.10); }
.pv-percent { min-width: 46px; font-size: 12px; opacity: 0.7; }
.pv-side { background: alpha(@mango_text, 0.04); border-right: 1px solid alpha(@mango_text, 0.10); }
.pv-side row { padding: 6px 8px; border-radius: 8px; margin: 2px 6px; }
.pv-side row:selected { background: alpha(@mango_accent, 0.85); color: white; }
.pv-name { font-size: 11px; }
.pv-empty { font-size: 15px; opacity: 0.6; }
.pv-info { padding: 12px; }
";

struct Viewer {
    window: gtk::ApplicationWindow,
    canvas: Canvas,
    files: RefCell<Vec<PathBuf>>,
    at: Cell<usize>,
    /// Counts the pictures asked for, so that a slow one does not replace a later one.
    load: Cell<u64>,
    stack: gtk::Stack,
    side: gtk::ScrolledWindow,
    side_list: gtk::ListBox,
    percent: gtk::Label,
    wants_side: Cell<bool>,
    /// The tools that need a picture.
    tools: RefCell<Vec<gtk::Button>>,
}

impl Viewer {
    fn current(&self) -> Option<PathBuf> {
        self.files.borrow().get(self.at.get()).cloned()
    }

    fn open(self: &Rc<Self>, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let (files, at) = media::playlist(&paths, media::PICTURES);
        *self.files.borrow_mut() = files;
        self.fill_side();
        self.show(at);
    }

    fn show(self: &Rc<Self>, at: usize) {
        let count = self.files.borrow().len();
        let Some(path) = self.files.borrow().get(at.min(count.saturating_sub(1))).cloned() else {
            self.stack.set_visible_child_name("empty");
            self.window.set_title(Some("Preview"));
            self.side.set_visible(false);
            self.tools.borrow().iter().for_each(|b| b.set_sensitive(false));
            return;
        };
        self.at.set(at.min(count - 1));
        self.load.set(self.load.get() + 1);
        let mine = self.load.get();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.window.set_title(Some(&if count > 1 { format!("{name} \u{2014} {} of {count}", self.at.get() + 1) } else { name }));
        self.tools.borrow().iter().for_each(|b| b.set_sensitive(true));
        self.side.set_visible(self.wants_side.get() && count > 1);
        if let Some(row) = self.side_list.row_at_index(self.at.get() as i32) {
            self.side_list.select_row(Some(&row));
            row.grab_focus();
        }
        if media::is_one_of(&path, &["gif"]) {
            self.animate(&path, mine);
            return;
        }
        let me = self.clone();
        glib::spawn_future_local(async move {
            let decoded = gio::spawn_blocking(move || {
                let pixbuf = gdk_pixbuf::Pixbuf::from_file(&path).ok()?;
                let upright = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
                Some((upright.read_pixel_bytes().to_vec(), upright.width(), upright.height(), upright.rowstride(), upright.has_alpha()))
            })
            .await
            .ok()
            .flatten();
            if me.load.get() != mine {
                return;
            }
            match decoded {
                Some((bytes, w, h, stride, alpha)) => {
                    let format = if alpha { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
                    let texture = gdk::MemoryTexture::new(w, h, format, &glib::Bytes::from_owned(bytes), stride as usize);
                    me.canvas.set_texture(Some(texture.upcast()), false);
                    me.stack.set_visible_child_name("picture");
                }
                None => {
                    me.canvas.set_texture(None, false);
                    me.stack.set_visible_child_name("broken");
                }
            }
            me.update_percent();
        });
    }

    /// A moving GIF, frame after frame.
    fn animate(self: &Rc<Self>, path: &std::path::Path, mine: u64) {
        let Ok(animation) = gdk_pixbuf::PixbufAnimation::from_file(path) else {
            self.stack.set_visible_child_name("broken");
            return;
        };
        let frames = animation.iter(None);
        self.canvas.set_texture(Some(gdk::Texture::for_pixbuf(&frames.pixbuf())), false);
        self.stack.set_visible_child_name("picture");
        self.update_percent();
        if animation.is_static_image() {
            return;
        }
        fn next(me: Rc<Viewer>, frames: gdk_pixbuf::PixbufAnimationIter, mine: u64) {
            let wait = frames.delay_time().unwrap_or(Duration::from_millis(100)).max(Duration::from_millis(20));
            glib::timeout_add_local_once(wait, move || {
                if me.load.get() != mine {
                    return;
                }
                if frames.advance(std::time::SystemTime::now()) {
                    me.canvas.set_texture(Some(gdk::Texture::for_pixbuf(&frames.pixbuf())), true);
                }
                next(me, frames, mine);
            });
        }
        next(self.clone(), frames, mine);
    }

    fn step(self: &Rc<Self>, by: i32) {
        let count = self.files.borrow().len() as i32;
        if count > 1 {
            self.show((self.at.get() as i32 + by).rem_euclid(count) as usize);
        }
    }

    fn update_percent(&self) {
        let text = if self.canvas.texture().is_some() { format!("{:.0}%", self.canvas.scale() * 100.0) } else { String::new() };
        self.percent.set_text(&text);
    }

    fn zoom(&self, factor: f64) {
        self.canvas.zoom_to(self.canvas.scale() * factor, None);
        self.update_percent();
    }

    fn fit(&self) {
        self.canvas.zoom_to_fit();
        self.update_percent();
    }

    fn actual(&self) {
        self.canvas.zoom_to(1.0, None);
        self.update_percent();
    }

    fn fill_side(&self) {
        while let Some(child) = self.side_list.first_child() {
            self.side_list.remove(&child);
        }
        let files = self.files.borrow();
        for path in files.iter() {
            let column = gtk::Box::new(gtk::Orientation::Vertical, 3);
            let (kind, _) = gio::content_type_guess(Some(path), None);
            let thumb = mango_ui::file_thumb(&path.to_string_lossy(), &kind, None, 84);
            thumb.set_halign(gtk::Align::Center);
            column.append(&thumb);
            let name = gtk::Label::new(path.file_name().map(|n| n.to_string_lossy()).as_deref());
            name.add_css_class("pv-name");
            name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            name.set_max_width_chars(12);
            column.append(&name);
            self.side_list.append(&column);
        }
    }

    fn copy(&self) {
        if let Some(texture) = self.canvas.texture() {
            self.window.clipboard().set_texture(&texture);
        }
    }

    fn trash(self: &Rc<Self>) {
        let Some(path) = self.current() else { return };
        if let Err(e) = gio::File::for_path(&path).trash(None::<&gio::Cancellable>) {
            eprintln!("mango-preview: could not move {} to the Trash: {e}", path.display());
            return;
        }
        self.files.borrow_mut().remove(self.at.get());
        self.fill_side();
        self.show(self.at.get());
    }

    fn set_wallpaper(&self) {
        let Some(path) = self.current() else { return };
        let mut config = mango_core::Config::load();
        config.wallpaper = Some(std::fs::canonicalize(&path).unwrap_or(path));
        if let Err(e) = config.save() {
            eprintln!("mango-preview: could not set the wallpaper: {e}");
        }
    }

    fn info(&self, from: &gtk::Button) {
        let Some(path) = self.current() else { return };
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let mut lines = vec![path.file_name().unwrap_or_default().to_string_lossy().into_owned()];
        if let Some(texture) = self.canvas.texture() {
            lines.push(format!("{} \u{D7} {} pixels", texture.width(), texture.height()));
        }
        lines.push(glib::format_size(size).to_string());
        if let Some(folder) = path.parent() {
            lines.push(folder.display().to_string());
        }
        let label = gtk::Label::new(Some(&lines.join("\n")));
        label.add_css_class("pv-info");
        label.set_xalign(0.0);
        label.set_selectable(true);
        label.set_wrap(true);
        label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        label.set_max_width_chars(36);
        let popover = gtk::Popover::new();
        popover.set_child(Some(&label));
        popover.set_parent(from);
        popover.connect_closed(|p| p.unparent());
        popover.popup();
    }

    fn full_screen(&self) {
        if self.window.is_fullscreen() {
            self.window.unfullscreen();
        } else {
            self.window.fullscreen();
        }
    }

    fn choose(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Pictures"));
        filter.add_mime_type("image/*");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder().title("Open").filters(&filters).build();
        let me = self.clone();
        dialog.open_multiple(Some(&self.window), None::<&gio::Cancellable>, move |result| {
            let Ok(list) = result else { return };
            let paths = (0..list.n_items()).filter_map(|i| list.item(i).and_downcast::<gio::File>().and_then(|f| f.path())).collect();
            me.open(paths);
        });
    }

    fn key(self: &Rc<Self>, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        match key {
            gdk::Key::o | gdk::Key::O if ctrl => self.choose(),
            gdk::Key::w | gdk::Key::W if ctrl => self.window.close(),
            gdk::Key::c | gdk::Key::C if ctrl => self.copy(),
            gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => self.zoom(1.25),
            gdk::Key::minus | gdk::Key::KP_Subtract => self.zoom(0.8),
            gdk::Key::_0 => self.fit(),
            gdk::Key::_1 => self.actual(),
            gdk::Key::r | gdk::Key::R if ctrl => self.canvas.turn(1),
            gdk::Key::l | gdk::Key::L if ctrl => self.canvas.turn(-1),
            gdk::Key::Right | gdk::Key::Down | gdk::Key::space | gdk::Key::Page_Down => self.step(1),
            gdk::Key::Left | gdk::Key::Up | gdk::Key::BackSpace | gdk::Key::Page_Up => self.step(-1),
            gdk::Key::f | gdk::Key::F | gdk::Key::F11 => self.full_screen(),
            gdk::Key::Delete => self.trash(),
            gdk::Key::Escape if self.window.is_fullscreen() => self.window.unfullscreen(),
            gdk::Key::Escape => self.window.close(),
            _ => return false,
        }
        true
    }
}

fn build(app: &gtk::Application, paths: Vec<PathBuf>) {
    let window = gtk::ApplicationWindow::new(app);
    window.set_default_size(900, 620);
    window.set_decorated(false);
    window.set_title(Some("Preview"));
    mango_ui::follow_theme(&window);

    let canvas = Canvas::new();
    let broken = gtk::Label::new(Some("This picture cannot be shown."));
    broken.add_css_class("pv-empty");
    let choose = gtk::Button::with_label("Open a Picture\u{2026}");
    choose.set_halign(gtk::Align::Center);
    choose.set_valign(gtk::Align::Center);
    let stack = gtk::Stack::new();
    stack.add_named(&choose, Some("empty"));
    stack.add_named(&canvas, Some("picture"));
    stack.add_named(&broken, Some("broken"));
    stack.set_hexpand(true);
    stack.set_vexpand(true);

    let side_list = gtk::ListBox::new();
    let side = gtk::ScrolledWindow::new();
    side.add_css_class("pv-side");
    side.set_hscrollbar_policy(gtk::PolicyType::Never);
    side.set_width_request(130);
    side.set_child(Some(&side_list));
    side.set_visible(false);

    let percent = gtk::Label::new(None);
    percent.add_css_class("pv-percent");

    let viewer = Rc::new(Viewer {
        window: window.clone(),
        canvas: canvas.clone(),
        files: Default::default(),
        at: Cell::new(0),
        load: Cell::new(0),
        stack: stack.clone(),
        side: side.clone(),
        side_list: side_list.clone(),
        percent: percent.clone(),
        wants_side: Cell::new(true),
        tools: Default::default(),
    });

    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    bar.add_css_class("pv-bar");
    let tool = |icon: &str, tip: &str, run: Box<dyn Fn(&Rc<Viewer>, &gtk::Button)>| {
        let button = gtk::Button::from_icon_name(icon);
        button.add_css_class("tool");
        button.set_focusable(false);
        button.set_tooltip_text(Some(tip));
        let me = viewer.clone();
        button.connect_clicked(move |b| run(&me, b));
        bar.append(&button);
        viewer.tools.borrow_mut().push(button);
    };
    tool("view-dual-symbolic", "Thumbnails", Box::new(|v, _| {
        v.wants_side.set(!v.wants_side.get());
        v.side.set_visible(v.wants_side.get() && v.files.borrow().len() > 1);
    }));
    tool("go-previous-symbolic", "Previous (Left)", Box::new(|v, _| v.step(-1)));
    tool("go-next-symbolic", "Next (Right)", Box::new(|v, _| v.step(1)));
    let gap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    gap.set_hexpand(true);
    bar.append(&gap);
    tool("zoom-out-symbolic", "Zoom Out (-)", Box::new(|v, _| v.zoom(0.8)));
    bar.append(&percent);
    tool("zoom-in-symbolic", "Zoom In (+)", Box::new(|v, _| v.zoom(1.25)));
    tool("zoom-fit-best-symbolic", "Fit (0)", Box::new(|v, _| v.fit()));
    tool("object-rotate-right-symbolic", "Rotate (Ctrl+R)", Box::new(|v, _| {
        v.canvas.turn(1);
        v.update_percent();
    }));
    tool("edit-copy-symbolic", "Copy (Ctrl+C)", Box::new(|v, _| v.copy()));
    tool("preferences-desktop-wallpaper-symbolic", "Set as Wallpaper", Box::new(|v, _| v.set_wallpaper()));
    tool("dialog-information-symbolic", "Info", Box::new(|v, b| v.info(b)));
    tool("user-trash-symbolic", "Move to Trash (Delete)", Box::new(|v, _| v.trash()));
    tool("view-fullscreen-symbolic", "Full Screen (F)", Box::new(|v, _| v.full_screen()));
    viewer.tools.borrow().iter().for_each(|b| b.set_sensitive(false));

    let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.append(&side);
    body.append(&stack);
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.append(&bar);
    column.append(&body);
    window.set_child(Some(&column));
    // Full screen is the picture alone.
    {
        let (bar, viewer) = (bar.clone(), viewer.clone());
        window.connect_fullscreened_notify(move |w| {
            bar.set_visible(!w.is_fullscreen());
            viewer.side.set_visible(!w.is_fullscreen() && viewer.wants_side.get() && viewer.files.borrow().len() > 1);
        });
    }

    {
        let viewer = viewer.clone();
        choose.connect_clicked(move |_| viewer.choose());
    }
    {
        let viewer = viewer.clone();
        side_list.connect_row_activated(move |_, row| viewer.show(row.index() as usize));
    }
    // Zoom by pinching, or Ctrl+scroll, about the pointer; drag to move; double-click for actual size and back.
    let pointer = Rc::new(Cell::new((0.0, 0.0)));
    let motion = gtk::EventControllerMotion::new();
    {
        let pointer = pointer.clone();
        motion.connect_motion(move |_, x, y| pointer.set((x, y)));
    }
    canvas.add_controller(motion);
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    {
        let (viewer, pointer) = (viewer.clone(), pointer.clone());
        scroll.connect_scroll(move |controller, dx, dy| {
            if controller.current_event_state().contains(gdk::ModifierType::CONTROL_MASK) {
                viewer.canvas.zoom_to(viewer.canvas.scale() * (1.0 - dy * 0.1).clamp(0.5, 1.5), Some(pointer.get()));
                viewer.update_percent();
            } else {
                let (x, y) = viewer.canvas.offset();
                viewer.canvas.pan_to(x - dx * 40.0, y - dy * 40.0);
            }
            glib::Propagation::Stop
        });
    }
    canvas.add_controller(scroll);
    let pinch = gtk::GestureZoom::new();
    let began = Rc::new(Cell::new(1.0));
    {
        let (viewer, began) = (viewer.clone(), began.clone());
        pinch.connect_begin(move |_, _| began.set(viewer.canvas.scale()));
    }
    {
        let viewer = viewer.clone();
        pinch.connect_scale_changed(move |g, scale| {
            viewer.canvas.zoom_to(began.get() * scale, g.bounding_box_center());
            viewer.update_percent();
        });
    }
    canvas.add_controller(pinch);
    let drag = gtk::GestureDrag::new();
    let from = Rc::new(Cell::new((0.0, 0.0)));
    {
        let (canvas, from) = (canvas.clone(), from.clone());
        drag.connect_drag_begin(move |_, _, _| from.set(canvas.offset()));
    }
    {
        let canvas = canvas.clone();
        drag.connect_drag_update(move |_, x, y| canvas.pan_to(from.get().0 + x, from.get().1 + y));
    }
    canvas.add_controller(drag);
    let click = gtk::GestureClick::new();
    {
        let viewer = viewer.clone();
        click.connect_pressed(move |_, presses, x, y| {
            if presses == 2 {
                if viewer.canvas.fits() {
                    viewer.canvas.zoom_to(1.0, Some((x, y)));
                } else {
                    viewer.canvas.zoom_to_fit();
                }
                viewer.update_percent();
            }
        });
    }
    canvas.add_controller(click);
    // The percentage follows the window's size while the picture is fitted to it.
    {
        let viewer = viewer.clone();
        canvas.add_tick_callback(move |_, _| {
            if viewer.canvas.fits() {
                viewer.update_percent();
            }
            glib::ControlFlow::Continue
        });
    }

    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    {
        let viewer = viewer.clone();
        drop.connect_drop(move |_, value, _, _| {
            let Ok(list) = value.get::<gdk::FileList>() else { return false };
            viewer.open(list.files().iter().filter_map(|f| f.path()).collect());
            true
        });
    }
    window.add_controller(drop);
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let viewer = viewer.clone();
        keys.connect_key_pressed(move |_, key, _, mods| if viewer.key(key, mods) { glib::Propagation::Stop } else { glib::Propagation::Proceed });
    }
    window.add_controller(keys);

    stack.set_visible_child_name("empty");
    viewer.open(paths);
    window.present();
}

fn main() -> glib::ExitCode {
    mango_ui::quiet_gpu();
    // Paths and `file://` addresses.
    let paths: Vec<PathBuf> = std::env::args_os().skip(1).filter_map(|a| gio::File::for_commandline_arg(a).path()).collect();
    let app = gtk::Application::builder().application_id("org.mango.preview").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| mango_ui::install_css(&format!("{}{CSS}", mango_ui::VIEWER_CSS)));
    app.connect_activate(move |app| build(app, paths.clone()));
    app.run_with_args::<&str>(&[])
}
