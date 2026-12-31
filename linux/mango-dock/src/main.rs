//! mango-dock: the Mango OS Dock.
//!
//! Layout, sizes and magnification follow the Windows Mango OS Dock: 48 px icons that swell to
//! 80 px under the pointer in a cosine wave, a glass plate with an 18 px radius, a name tip
//! above the hovered icon, and a Downloads folder and Trash after a separator.
//!
//! The surface spans the full screen width (anchored left, right and bottom) so icons can
//! grow without resizing it; an input region limits clicks to the Dock area.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gtk4::{self as gtk, cairo, gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, Layer, LayerShell};

mod stack;

const PAD: f64 = 6.0;
const DOT_SPACE: f64 = 5.0;
const BOTTOM_MARGIN: f64 = 6.0;
/// How far up (px) an icon must be dragged to come out of the Dock.
const REMOVE_DRAG: f64 = 70.0;
const TIP_ROOM: f64 = 420.0; // room above the icons for the window preview card
const SIDE: f64 = 9.0; // plate padding left and right of the icons
const WAVE_RANGE: f64 = 3.1; // wave span, in base icon widths
const SEPARATOR_W: f64 = 1.0;
const WAVE_PASSES: usize = 3;
const TIP_ARROW: (i32, i32) = (14, 7);

fn gap() -> f64 {
    (icon() * 0.14).round()
}
fn gap_for(size: f64) -> f64 {
    gap() + (size - icon()).max(0.0) * 0.06
}
/// The surface is sized for the largest magnification (160 px) and never resizes; the plate and
/// icons are positioned inside it from the live settings.
const MAX_MAGNIFIED: f64 = 160.0;
const WINDOW_H: f64 = MAX_MAGNIFIED + PAD * 2.0 + DOT_SPACE + BOTTOM_MARGIN + TIP_ROOM;

thread_local! {
    static LAST_PLATE: Cell<(i32, i32, i32, i32)> = const { Cell::new((i32::MIN, 0, 0, 0)) };
    static LAST_TIP: RefCell<Option<(String, i32, i32, String)>> = const { RefCell::new(None) };
    /// Where the window list card is (x, y, width, height), so the pointer can move onto it without the Dock folding up.
    /// What the card's rows were last built from.
    /// The picture of each window shown in the card, by window id, so a fresh snapshot can be put in when it arrives.
    static THUMBS: RefCell<std::collections::HashMap<u32, gtk::Picture>> = RefCell::new(std::collections::HashMap::new());
    /// When the compositor was last asked for new snapshots.
    static LAST_REQ: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    static LAST_FILL: RefCell<Option<String>> = const { RefCell::new(None) };
    static LAST_CARD: Cell<Option<(f64, f64, f64, f64)>> = const { Cell::new(None) };
    /// Centre of the icon whose card is showing.
    static LAST_CENTER: Cell<f64> = const { Cell::new(0.0) };
    /// (resting icon size, magnified icon size); equal when magnification is off.
    static PARAMS: Cell<(f64, f64)> = const { Cell::new((48.0, 80.0)) };
}
fn icon() -> f64 {
    PARAMS.with(|p| p.get().0)
}
fn magnified() -> f64 {
    PARAMS.with(|p| p.get().1)
}
fn plate_h() -> f64 {
    icon() + PAD * 2.0 + DOT_SPACE
}

const CSS: &str = "
window.mango-dock, window.mango-edge { background: transparent; }
.dock-plate {
    background-image: linear-gradient(to bottom, rgba(255, 255, 255, 0.10), rgba(255, 255, 255, 0.02));
    border: 1px solid @mango_dock_border;
    border-radius: 18px;
    box-shadow: inset 0 1px rgba(255, 255, 255, 0.14), 0 0 0 0.5px rgba(0, 0, 0, 0.28), 0 6px 24px rgba(0, 0, 0, 0.26);
}
.dock-separator { background: @mango_separator; }
.dock-dot { background: @mango_text; border-radius: 2px; min-width: 4px; min-height: 4px; opacity: 0.8; }
.dock-tip { min-height: 0; }
.dock-card {
    background: @mango_tooltip;
    color: @mango_text;
    border: 1px solid @mango_popup_border;
    border-radius: 14px;
    padding: 12px;
    box-shadow: 0 10px 34px rgba(0, 0, 0, 0.36);
    font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif;
    font-size: 13px;
}
.dock-tile { border-radius: 10px; padding: 6px; }
.dock-tile:hover { background: alpha(@mango_text, 0.10); }
.dock-tile.focused { background: alpha(@mango_text, 0.07); }
.dock-tile-title { font-size: 13px; }
picture.dock-thumb { border-radius: 6px; background: alpha(@mango_text, 0.12); }
button.dock-win-close { background: none; border: none; box-shadow: none; padding: 3px 6px; min-height: 0; min-width: 0; border-radius: 8px; color: @mango_secondary; }
button.dock-win-close:hover { background: alpha(@mango_text, 0.14); color: @mango_text; }
button.dock-close-all { color: @mango_secondary; margin-top: 2px; }
button.dock-win.focused { background: alpha(@mango_text, 0.08); font-weight: 600; }
.dock-stack { color: @mango_text; font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif; font-size: 12px; padding: 0 4px 2px 4px; }
.dock-stack-title { font-size: 15px; font-weight: 600; }
button.dock-stack-open { background: alpha(@mango_text, 0.10); border: none; box-shadow: none; border-radius: 6px; padding: 3px 10px 4px 10px; min-height: 0; font-size: 12px; color: @mango_text; }
button.dock-stack-open:hover { background: alpha(@mango_text, 0.18); }
.dock-stack-item { border-radius: 8px; padding: 8px 4px 6px 4px; }
.dock-stack-item:hover { background: alpha(@mango_text, 0.10); }
.dock-stack-name { font-size: 11.5px; }
popover.dock-stack-menu > contents { background: @mango_popup_bg; border: 1px solid @mango_popup_border; border-radius: 8px; padding: 4px; }
popover.dock-stack-menu button { border-radius: 4px; padding: 3px 12px 4px 12px; min-height: 0; color: @mango_text; background: none; box-shadow: none; border: none; }
popover.dock-stack-menu button:hover { background: alpha(@mango_accent, 0.9); color: white; }
.dock-tip {
    background: @mango_tooltip;
    color: @mango_text;
    border: 1px solid @mango_popup_border;
    border-radius: 6px;
    padding: 3px 10px 4px 10px;
    font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif;
    font-size: 13px;
}
";

enum Kind {
    Icon { widget: gtk::Widget, resize: Box<dyn Fn(i32)> },
    Separator { line: gtk::Box },
}

/// One open window, as the compositor lists it.
#[derive(Clone, PartialEq, Debug)]
struct Win {
    id: u32,
    app_id: String,
    minimized: bool,
    focused: bool,
    title: String,
}

fn windows_file() -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join("mango").join("windows"))
}

fn parse_windows(text: &str) -> Vec<Win> {
    text.lines()
        .filter_map(|line| {
            let mut f = line.splitn(5, '\t');
            Some(Win {
                id: f.next()?.parse().ok()?,
                app_id: f.next()?.to_string(),
                minimized: f.next()? == "1",
                focused: f.next()? == "1",
                title: f.next().unwrap_or("").to_string(),
            })
        })
        .collect()
}

/// Names a window's app id may have for an item: its desktop file name, its WM class and the last part of a dotted id.
fn match_keys(id: &str, info: Option<&gio::DesktopAppInfo>) -> Vec<String> {
    let stem = id.trim_end_matches(".desktop").to_lowercase();
    let mut keys = vec![stem.clone()];
    if let Some(last) = stem.rsplit('.').next() {
        keys.push(last.to_string());
    }
    if let Some(class) = info.and_then(|i| i.startup_wm_class()) {
        keys.push(class.to_lowercase());
    }
    keys
}

/// The desktop file for a window's app id, if there is one: by file name first, then by the WM class it declares.
fn desktop_id_for(app_id: &str) -> Option<String> {
    let lower = app_id.to_lowercase();
    let candidates = [format!("{app_id}.desktop"), format!("{lower}.desktop")];
    candidates.into_iter().find(|c| gio::DesktopAppInfo::new(c).is_some()).or_else(|| {
        gio::AppInfo::all().into_iter().filter_map(|a| a.id()).find(|id| {
            let info = gio::DesktopAppInfo::new(id);
            match_keys(id, info.as_ref()).contains(&lower)
        })
        .map(|id| id.to_string())
    })
}

thread_local! {
    static LAST_POS: RefCell<String> = const { RefCell::new(String::new()) };
    /// The Downloads icon was clicked: open or close the stack at the next frame.
    static STACK_TOGGLE: Cell<bool> = const { Cell::new(false) };
    static STACK_OPEN: Cell<bool> = const { Cell::new(false) };
    /// Where the stack is on the Dock surface (x, y, w, h) while it is open.
    static STACK_RECT: Cell<Option<(f64, f64, f64, f64)>> = const { Cell::new(None) };
    static STACK_LEFT: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    /// The item a file drag is over (for the highlight).
    static DROP_HOT: Cell<Option<usize>> = const { Cell::new(None) };
}

thread_local! {
    /// Slide the Dock away when the pointer is not near it (Settings > Dock).
    static AUTOHIDE: Cell<bool> = const { Cell::new(false) };
    /// 0 = fully shown, 1 = fully slid away.
    /// How many pixels the surface is pushed below the screen edge.
    static SLIDE: Cell<f64> = const { Cell::new(0.0) };
    /// The pointer is on the thin strip along the bottom edge of the screen.
    static EDGE_IN: Cell<bool> = const { Cell::new(false) };
    static HIDDEN: Cell<f64> = const { Cell::new(0.0) };
    /// When the pointer was last on the Dock (it hides a moment after).
    static LAST_NEAR: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    /// An icon being dragged out of the Dock: which item and how far it moved.
    static DRAG: RefCell<Option<(usize, f64, f64)>> = const { RefCell::new(None) };
}

thread_local! {
    /// Whether to draw a dot under apps that are open (Settings > Dock).
    static RUNNING_DOTS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    /// Apps that were just started from the Dock and have no window yet: their icons bounce (by name, since when).
    static BOUNCING: RefCell<std::collections::HashMap<String, std::time::Instant>> = RefCell::new(std::collections::HashMap::new());
}

struct Item {
    keys: Vec<String>,
    wins: Vec<Win>,
    dot: Option<gtk::Box>,
    dot_placed: (i32, i32),
    kind: Kind,
    name: String,
    launch: Option<Box<dyn Fn()>>,
    /// The app's desktop id (for the right-click menu); None for All Apps, folders and the Trash.
    desktop: Option<String>,
    /// What a built-in item is: "finder", "downloads" or "trash" (they take dropped files and have their own menus).
    role: &'static str,
    size: f64, // current animated size
    velocity: f64, // of the spring that drives `size`
    px: i32,   // size last applied to the widget
    x: f64,
    top: f64,
    placed: (i32, i32), // position last applied to the widget
}

impl Item {
    fn new(kind: Kind, name: &str, launch: Option<Box<dyn Fn()>>, size: f64) -> Self {
        Item { keys: Vec::new(), wins: Vec::new(), dot: None, dot_placed: (i32::MIN, i32::MIN), kind, name: name.to_string(), launch, desktop: None, role: "", size, velocity: 0.0, px: 0, x: 0.0, top: 0.0, placed: (i32::MIN, i32::MIN) }
    }
    fn base_width(&self) -> f64 {
        match self.kind {
            Kind::Separator { .. } => SEPARATOR_W,
            Kind::Icon { .. } => icon(),
        }
    }
}

/// The name bubble above an icon, with the small pointer under it that macOS draws.
#[derive(Clone)]
struct Tip {
    widget: gtk::Box,
    label: gtk::Label,
}

impl Tip {
    fn new() -> Self {
        let label = gtk::Label::new(None);
        label.add_css_class("dock-tip");
        let arrow = gtk::DrawingArea::new();
        arrow.set_size_request(TIP_ARROW.0, TIP_ARROW.1);
        arrow.set_halign(gtk::Align::Center);
        // Covers the bubble's bottom border, so the two read as one shape.
        arrow.set_margin_top(-1);
        arrow.set_draw_func(|_, cr, w, h| {
            let (w, h) = (w as f64, h as f64);
            let (shade, alpha) = if mango_ui::is_dark() { ((58.0, 58.0, 60.0), 0.94) } else { ((236.0, 236.0, 236.0), 0.94) };
            cr.set_source_rgba(shade.0 / 255.0, shade.1 / 255.0, shade.2 / 255.0, alpha);
            cr.move_to(0.0, 0.0);
            cr.line_to(w, 0.0);
            cr.line_to(w / 2.0, h);
            cr.close_path();
            let _ = cr.fill();
        });
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.append(&label);
        widget.append(&arrow);
        widget.set_visible(false);
        Tip { widget, label }
    }
    fn set_text(&self, text: &str) {
        self.label.set_text(text);
    }
    fn set_visible(&self, on: bool) {
        self.widget.set_visible(on);
    }
    fn size(&self) -> (f64, f64) {
        let (_, w, _, _) = self.widget.measure(gtk::Orientation::Horizontal, -1);
        let (_, h, _, _) = self.widget.measure(gtk::Orientation::Vertical, -1);
        (w as f64, h as f64)
    }
}

#[derive(Default)]
struct Pointer {
    x: Option<f64>,
    y: f64,
}

use mango_ui::{IconWidget, dock_icon};

/// One of the bundled macOS-style icons (Files, All Apps, Downloads, Trash), drawn as they are.
fn picture_icon(file: &str, fallback_icon: &str) -> IconWidget {
    match mango_core::asset(format!("icons/{file}")) {
        Some(path) => {
            // Scaled down once to the biggest size the icon can reach; the big source image is not rescaled every frame.
            let picture = gtk::Picture::new();
            match gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(&path, MAX_MAGNIFIED as i32, MAX_MAGNIFIED as i32, true) {
                Ok(pixbuf) => picture.set_paintable(Some(&gdk::Texture::for_pixbuf(&pixbuf))),
                Err(_) => picture.set_filename(Some(&path)),
            }
            picture.set_can_shrink(true);
            picture.set_content_fit(gtk::ContentFit::Contain);
            picture.set_size_request(icon() as i32, icon() as i32);
            let widget: gtk::Widget = picture.clone().upcast();
            (widget, Box::new(move |s| picture.set_size_request(s, s)))
        }
        None => dock_icon(None, fallback_icon, icon() as i32),
    }
}

fn open_uri(uri: String) -> Box<dyn Fn()> {
    Box::new(move || {
        if let Err(e) = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>) {
            eprintln!("mango-dock: could not open {uri}: {e}");
        }
    })
}

fn push_icon(items: &mut Vec<Item>, fixed: &gtk::Fixed, built: IconWidget, name: &str, launch: Option<Box<dyn Fn()>>) {
    push_icon_keys(items, fixed, built, name, launch, Vec::new());
}

/// Like `push_icon`, for an app whose open windows (matched by `keys`) are shown as dots under it.
fn push_icon_keys(items: &mut Vec<Item>, fixed: &gtk::Fixed, built: IconWidget, name: &str, launch: Option<Box<dyn Fn()>>, keys: Vec<String>) {
    let (widget, resize) = built;
    fixed.put(&widget, 0.0, 0.0);
    let mut item = Item::new(Kind::Icon { widget, resize }, name, launch, icon());
    if !keys.is_empty() {
        let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        dot.add_css_class("dock-dot");
        dot.set_visible(false);
        fixed.put(&dot, 0.0, 0.0);
        item.dot = Some(dot);
    }
    item.keys = keys;
    items.push(item);
}

/// Hands the open windows to the items and sets their running dots.
fn apply_windows(items: &mut [Item], wins: &[Win]) {
    for item in items.iter_mut() {
        item.wins = wins.iter().filter(|w| !w.app_id.is_empty() && item.keys.iter().any(|k| *k == w.app_id.to_lowercase())).cloned().collect();
        if let Some(dot) = &item.dot {
            dot.set_visible(!item.wins.is_empty() && RUNNING_DOTS.with(|d| d.get()));
        }
    }
}

/// The apps to show after the pinned ones: every app with an open window that no pinned icon stands for. Each is its desktop
/// file name, or the bare window app id when it has none, so that no window is ever without an icon to bring it back.
/// Apps that were already there keep their places.
fn extra_apps(wins: &[Win], claimed: &[String], previous: &[String], resolve: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut wanted: Vec<String> = Vec::new();
    for w in wins {
        let app = w.app_id.to_lowercase();
        if app.is_empty() || claimed.contains(&app) {
            continue;
        }
        let id = resolve(&w.app_id).unwrap_or_else(|| w.app_id.clone());
        if !wanted.contains(&id) {
            wanted.push(id);
        }
    }
    let mut ordered: Vec<String> = previous.iter().filter(|p| wanted.contains(p)).cloned().collect();
    ordered.extend(wanted.into_iter().filter(|w| !previous.contains(w)));
    ordered
}

/// Name and icon for windows that come with no desktop file.
fn unlisted_app(app_id: &str) -> (String, String) {
    match app_id {
        "org.mango.system" => ("System Settings".into(), "preferences-system".into()),
        "org.mango.activity" => ("Activity Monitor".into(), "utilities-system-monitor".into()),
        _ => {
            let short = app_id.rsplit('.').next().unwrap_or(app_id);
            let mut name = short.to_string();
            if let Some(first) = name.get(..1).map(str::to_uppercase) {
                name.replace_range(..1, &first);
            }
            (name, app_id.to_string())
        }
    }
}

/// Adds the app with this desktop file name; false when there is no such file.
fn push_app(items: &mut Vec<Item>, fixed: &gtk::Fixed, id: &str) -> bool {
    let Some(info) = gio::DesktopAppInfo::new(id) else { return false };
    let info_for_keys = info.clone();
    let name = info.name().to_string();
    let icon = dock_icon(mango_ui::app_icon(info.upcast_ref()), "application-x-executable", icon() as i32);
    let launch: Box<dyn Fn()> = Box::new(move || {
        if let Err(e) = info.launch(&[], None::<&gio::AppLaunchContext>) {
            eprintln!("mango-dock: could not launch {}: {e}", info.name());
        }
    });
    push_icon_keys(items, fixed, icon, &name, Some(launch), match_keys(id, Some(&info_for_keys)));
    if let Some(last) = items.last_mut() {
        last.desktop = Some(id.to_string());
    }
    true
}

fn push_separator(items: &mut Vec<Item>, fixed: &gtk::Fixed) {
    let line = gtk::Box::new(gtk::Orientation::Vertical, 0);
    line.add_css_class("dock-separator");
    line.set_size_request(SEPARATOR_W as i32, (icon() * 0.78) as i32);
    fixed.put(&line, 0.0, 0.0);
    items.push(Item::new(Kind::Separator { line }, "", None, SEPARATOR_W));
}

/// Windows Dock order: Files, All Apps, pinned apps | open apps | Downloads, Trash.
fn build_items(fixed: &gtk::Fixed, dock: &[String], open: &[String], show_all_apps: bool) -> Vec<Item> {
    let mut items = Vec::new();

    // Finder: its own file browser. A click opens it, or hides it when it is the window in front.
    push_icon_keys(
        &mut items,
        fixed,
        picture_icon("explorer.png", "system-file-manager"),
        "Finder",
        Some(Box::new(|| mango_core::spawn_sibling("mango-finder"))),
        vec!["org.mango.finder".to_string()],
    );
    if let Some(last) = items.last_mut() {
        last.role = "finder";
    }
    if show_all_apps {
        push_icon(
            &mut items,
            fixed,
            picture_icon("allapps.png", "view-app-grid"),
            "All Apps",
            Some(Box::new(|| mango_core::spawn_sibling("mango-launcher"))),
        );
    }

    for id in dock {
        push_app(&mut items, fixed, id);
    }

    if !open.is_empty() {
        push_separator(&mut items, fixed);
        for id in open {
            if !push_app(&mut items, fixed, id) {
                let (name, icon_name) = unlisted_app(id);
                let icon = dock_icon(Some(gio::ThemedIcon::from_names(&[&icon_name, "application-x-executable"]).upcast()), "application-x-executable", icon() as i32);
                push_icon_keys(&mut items, fixed, icon, &name, None, vec![id.to_lowercase()]);
            }
        }
    }

    push_separator(&mut items, fixed);

    push_icon(&mut items, fixed, picture_icon("downloads.png", "folder-download"), "Downloads", Some(Box::new(|| STACK_TOGGLE.with(|t| t.set(true)))));
    if let Some(last) = items.last_mut() {
        last.role = "downloads";
    }
    push_icon(&mut items, fixed, picture_icon("bin.png", "user-trash"), "Trash", Some(Box::new(|| mango_core::spawn_sibling_with("mango-finder", &["trash:///"]))));
    if let Some(last) = items.last_mut() {
        last.role = "trash";
    }

    items
}

/// Total width of the row for the given item sizes (no plate padding).
fn row_width(sizes: &[(f64, bool)]) -> f64 {
    let mut total = 0.0;
    for (i, (size, is_sep)) in sizes.iter().enumerate() {
        total += size;
        if i + 1 < sizes.len() {
            total += if *is_sep { gap() } else { gap_for(*size) };
        }
    }
    total
}

fn build(app: &gtk::Application) {
    let window = gtk::ApplicationWindow::new(app);
    window.add_css_class("mango-dock");

    window.init_layer_shell();
    window.set_namespace(Some("mango-dock"));
    window.set_layer(Layer::Top);
    for edge in [Edge::Left, Edge::Right, Edge::Bottom] {
        window.set_anchor(edge, true);
    }
    window.set_exclusive_zone(0);
    window.set_default_size(-1, WINDOW_H as i32);

    let fixed = gtk::Fixed::new();
    fixed.set_height_request(WINDOW_H as i32);

    // The plate is frosted glass with a lit rim on top.
    let plate_radius = Rc::new(Cell::new(18.0));
    let glass = mango_ui::frost_dock(plate_radius.clone());
    let rim = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    rim.add_css_class("dock-plate");
    let plate = gtk::Overlay::new();
    plate.set_child(Some(&glass));
    plate.add_overlay(&rim);
    fixed.put(&plate, 0.0, 0.0);

    let items: Rc<RefCell<Vec<Item>>> = Rc::new(RefCell::new(Vec::new()));
    let last_width = Rc::new(RefCell::new(0));

    let tip = Tip::new();
    fixed.put(&tip.widget, 0.0, 0.0);

    // The card that lists an app's open windows when the pointer is over its icon.
    let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
    card.add_css_class("dock-card");
    card.set_visible(false);
    fixed.put(&card, 0.0, 0.0);

    let pointer = Rc::new(RefCell::new(Pointer::default()));

    // Pointer tracking.
    let motion = gtk::EventControllerMotion::new();
    {
        let pointer = pointer.clone();
        motion.connect_motion(move |_, x, y| {
            let mut p = pointer.borrow_mut();
            p.x = Some(x);
            p.y = y;
        });
    }
    {
        let pointer = pointer.clone();
        motion.connect_leave(move |_| pointer.borrow_mut().x = None);
    }
    fixed.add_controller(motion);

    // Clicks launch the hovered item.
    let click = gtk::GestureClick::new();
    {
        let items = items.clone();
        click.connect_released(move |_, _, x, y| {
            let items = items.borrow();
            if let Some(i) = hovered(&items, x, y) {
                let it = &items[i];
                // An app that already has a window, as in the Windows taskbar: a click on its icon hides the window in front,
                // and brings it back when it is hidden (or behind others).
                if !it.wins.is_empty() && (it.role.is_empty() || it.role == "finder") {
                    let showing: Vec<String> = it.wins.iter().filter(|w| !w.minimized).map(|w| w.id.to_string()).collect();
                    if it.wins.iter().any(|w| w.focused && !w.minimized) {
                        send_command(format!("minimize {}", showing.join(" ")));
                    } else if let Some(w) = it.wins.iter().find(|w| w.minimized).or(it.wins.first()) {
                        send_command(format!("focus {}", w.id));
                    }
                    return;
                }
                if let Some(launch) = &it.launch {
                    launch();
                    // Apps (not All Apps, the Trash ...) bounce until their window shows.
                    if it.desktop.is_some() {
                        BOUNCING.with(|b| b.borrow_mut().insert(it.name.clone(), std::time::Instant::now()));
                    }
                }
            }
        });
    }
    fixed.add_controller(click);

    // The config the Dock follows (declared early: the menus and the drag use it).
    let config_now: Rc<RefCell<mango_core::Config>> = Rc::new(RefCell::new(mango_core::Config::default()));

    // Right-click an app: open it, keep it in the Dock or take it out, quit it, change its icon.
    let secondary = gtk::GestureClick::new();
    secondary.set_button(3);
    {
        let items = items.clone();
        let app = app.clone();
        let config_now = config_now.clone();
        secondary.connect_pressed(move |_, _, x, y| {
            let items = items.borrow();
            let Some(i) = hovered(&items, x, y) else { return };
            match items[i].role {
                "finder" => {
                    mango_ui::simple_menu(&app, vec![("Open".into(), Box::new(|| mango_core::spawn_sibling("mango-finder")))]);
                    return;
                }
                "downloads" => {
                    let mut rows: Vec<(String, Box<dyn Fn()>)> = vec![(
                        "Open".into(),
                        Box::new(|| {
                            if let Some(d) = stack::downloads_dir() {
                                mango_core::spawn_sibling_with("mango-finder", &[&d.to_string_lossy()]);
                            }
                        }),
                    )];
                    if let Some(dir) = stack::downloads_dir() {
                        for (name, path) in stack::recent(&dir, 6) {
                            rows.push((name, Box::new(move || {
                                let _ = gio::AppInfo::launch_default_for_uri(&gio::File::for_path(&path).uri(), None::<&gio::AppLaunchContext>);
                            })));
                        }
                    }
                    mango_ui::simple_menu(&app, rows);
                    return;
                }
                "trash" => {
                    mango_ui::simple_menu(
                        &app,
                        vec![
                            ("Open".into(), Box::new(|| mango_core::spawn_sibling_with("mango-finder", &["trash:///"]))),
                            ("Empty Trash".into(), Box::new(stack::empty_trash)),
                        ],
                    );
                    return;
                }
                _ => {}
            }
            let Some(id) = items[i].desktop.clone() else {
                if !items[i].wins.is_empty() {
                    let ids: Vec<String> = items[i].wins.iter().map(|w| w.id.to_string()).collect();
                    mango_ui::simple_menu(&app, vec![("Quit".into(), Box::new(move || send_command(format!("close {}", ids.join(" ")))))]);
                }
                return;
            };
            let mut extra: Vec<(String, Box<dyn Fn()>)> = Vec::new();
            let open_id = id.clone();
            extra.push((
                "Open".into(),
                Box::new(move || {
                    if let Some(info) = gio::DesktopAppInfo::new(&open_id) {
                        let _ = info.launch(&[], None::<&gio::AppLaunchContext>);
                    }
                }),
            ));
            let pinned = config_now.borrow().dock.contains(&id);
            let pin_id = id.clone();
            extra.push((
                if pinned { "Remove from Dock".into() } else { "Keep in Dock".into() },
                Box::new(move || {
                    let mut c = mango_core::Config::load();
                    if pinned {
                        c.dock.retain(|d| *d != pin_id);
                    } else if !c.dock.contains(&pin_id) {
                        c.dock.push(pin_id.clone());
                    }
                    let _ = c.save();
                }),
            ));
            if !items[i].wins.is_empty() {
                let ids: Vec<String> = items[i].wins.iter().map(|w| w.id.to_string()).collect();
                let label = if ids.len() > 1 { "Quit (close all windows)" } else { "Quit" };
                extra.push((label.into(), Box::new(move || send_command(format!("close {}", ids.join(" "))))));
            }
            mango_ui::app_icon_menu(&app, &id, &items[i].name, extra);
        });
    }
    fixed.add_controller(secondary);

    // Drag a pinned icon up and off the Dock to take it out (it shows "Remove" while it is far enough).
    let drag = gtk::GestureDrag::new();
    let drag_item: Rc<Cell<Option<usize>>> = Rc::new(Cell::new(None));
    {
        let (items, config_now, drag_item) = (items.clone(), config_now.clone(), drag_item.clone());
        drag.connect_drag_begin(move |_, x, y| {
            let items = items.borrow();
            let pickable = hovered(&items, x, y).filter(|i| items[*i].desktop.as_ref().is_some_and(|d| config_now.borrow().dock.contains(d)));
            drag_item.set(pickable);
        });
    }
    {
        let (items, drag_item, tip, fixed) = (items.clone(), drag_item.clone(), tip.clone(), fixed.clone());
        drag.connect_drag_update(move |g, dx, dy| {
            let Some(i) = drag_item.get() else { return };
            if dx.abs() < 8.0 && dy.abs() < 8.0 && DRAG.with(|d| d.borrow().is_none()) {
                return;
            }
            g.set_state(gtk::EventSequenceState::Claimed);
            DRAG.with(|d| *d.borrow_mut() = Some((i, dx, dy)));
            let items = items.borrow();
            if dy < -REMOVE_DRAG {
                tip.set_text("Remove");
                tip.set_visible(true);
                let (w, h) = tip.size();
                fixed.move_(&tip.widget, (items[i].x + items[i].size / 2.0 - w / 2.0 + dx).max(4.0).round(), (items[i].top + dy - h - 2.0).max(2.0).round());
            } else {
                tip.set_visible(false);
            }
        });
    }
    {
        let (items, drag_item, tip) = (items.clone(), drag_item.clone(), tip.clone());
        drag.connect_drag_end(move |_, _, dy| {
            let picked = drag_item.take();
            let was_dragging = DRAG.with(|d| d.borrow_mut().take()).is_some();
            tip.set_visible(false);
            if let (Some(i), true) = (picked, was_dragging) {
                if dy < -REMOVE_DRAG {
                    if let Some(id) = items.borrow().get(i).and_then(|it| it.desktop.clone()) {
                        let mut c = mango_core::Config::load();
                        c.dock.retain(|d| *d != id);
                        let _ = c.save();
                    }
                }
            }
        });
    }
    fixed.add_controller(drag);

    // Follow Settings live: sizes, magnification, corner radius, pinned apps. Apps that are open but not pinned
    // get an icon too, after the pinned ones.
    let extras: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let windows: Rc<RefCell<Vec<Win>>> = Rc::new(RefCell::new(Vec::new()));
    let rebuild: Rc<dyn Fn()> = {
        let (items, fixed, last_width, config_now, extras, windows) =
            (items.clone(), fixed.clone(), last_width.clone(), config_now.clone(), extras.clone(), windows.clone());
        Rc::new(move || {
            // Remove the old widgets, then create the new set.
            for old in items.borrow().iter() {
                match &old.kind {
                    Kind::Icon { widget, .. } => fixed.remove(widget),
                    Kind::Separator { line } => fixed.remove(line),
                }
                if let Some(dot) = &old.dot {
                    fixed.remove(dot);
                }
            }
            let config = config_now.borrow();
            RUNNING_DOTS.with(|d| d.set(config.dock_running_dots));
            AUTOHIDE.with(|d| d.set(config.dock_autohide));
            let mut built = build_items(&fixed, &config.dock, &extras.borrow(), config.dock_show_all_apps);
            apply_windows(&mut built, &windows.borrow());
            *items.borrow_mut() = built;
            *last_width.borrow_mut() = 0; // recompute the input region
        })
    };
    {
        let (config_now, rebuild) = (config_now.clone(), rebuild.clone());
        let radius = gtk::CssProvider::new();
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&display, &radius, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
        mango_ui::watch_config(move |config| {
            let rest = config.dock_icon_size;
            let big = if config.dock_magnification { config.dock_magnified_size.min(MAX_MAGNIFIED) } else { rest };
            PARAMS.with(|p| p.set((rest, big.max(rest))));
            radius.load_from_string(&format!(".dock-plate {{ border-radius: {}px; }}", config.dock_corner_radius));
            plate_radius.set(config.dock_corner_radius);
            glass.queue_draw();
            *config_now.borrow_mut() = config;
            rebuild();
        });
    }

    // The compositor lists the open windows in a file; dots and the hover card follow it.
    {
        let (items, windows, extras, rebuild) = (items.clone(), windows.clone(), extras.clone(), rebuild.clone());
        let config_now = config_now.clone();
        let refresh = Rc::new(move || {
            let text = windows_file().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
            let wins = parse_windows(&text);
            if *windows.borrow() == wins {
                return;
            }
            *windows.borrow_mut() = wins.clone();
            apply_windows(&mut items.borrow_mut(), &wins);
            // Open apps that are not pinned get their own icon. What the pinned and built-in icons already stand for:
            let pinned = config_now.borrow().dock.clone();
            let claimed: Vec<String> = items.borrow().iter().filter(|i| i.role == "finder" || i.desktop.as_ref().is_some_and(|d| pinned.contains(d))).flat_map(|i| i.keys.clone()).collect();
            let wanted = extra_apps(&wins, &claimed, &extras.borrow(), desktop_id_for);
            if *extras.borrow() != wanted {
                *extras.borrow_mut() = wanted;
                rebuild();
            }
        });
        // Snapshots arrive as files; put each into its tile as it lands.
        if let Some(dir) = thumbs_dir() {
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(monitor) = gio::File::for_path(&dir).monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
                monitor.connect_changed(move |_, file, _, _| {
                    let name = file.basename().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if let Some(id) = name.strip_suffix(".ppm").and_then(|n| n.parse::<u32>().ok()) {
                        load_thumb(id);
                    }
                });
                std::mem::forget(monitor);
            }
        }
        refresh();
        if let Some(dir) = windows_file().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(monitor) = gio::File::for_path(&dir).monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
                monitor.connect_changed(move |_, file, _, _| {
                    if file.basename().is_some_and(|n| n.as_os_str() == "windows") {
                        refresh();
                    }
                });
                std::mem::forget(monitor);
            }
        }
    }

    // The Downloads stack: a frosted grid that pops out of the Downloads icon.
    let (stack_content, stack_refill) = stack::build(Rc::new(|| {
        STACK_OPEN.with(|o| o.set(false));
        STACK_RECT.with(|r| r.set(None));
    }));
    let stack_holder = gtk::Overlay::new();
    stack_holder.set_child(Some(&mango_ui::frost_bottom(14.0)));
    stack_holder.add_overlay(&stack_content);
    stack_holder.set_measure_overlay(&stack_content, true);
    stack_holder.set_visible(false);
    fixed.put(&stack_holder, 0.0, 0.0);

    // Files dropped on the Dock: onto the Trash to throw them away, onto Downloads to put them there, onto an app to open them with it.
    let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
    {
        let (items, pointer, tip, fixed) = (items.clone(), pointer.clone(), tip.clone(), fixed.clone());
        target.connect_motion(move |_, x, y| {
            {
                let mut p = pointer.borrow_mut();
                p.x = Some(x);
                p.y = y;
            }
            LAST_NEAR.with(|l| l.set(Some(std::time::Instant::now())));
            let items = items.borrow();
            let hit = hovered(&items, x, y).filter(|i| matches!(items[*i].role, "trash" | "downloads") || items[*i].desktop.is_some());
            if DROP_HOT.with(|h| h.replace(hit)) != hit {
                for (i, it) in items.iter().enumerate() {
                    if let Kind::Icon { widget, .. } = &it.kind {
                        widget.set_opacity(if Some(i) == hit { 0.6 } else { 1.0 });
                    }
                }
                match hit {
                    Some(i) => {
                        let text = match items[i].role {
                            "trash" => "Move to Trash".to_string(),
                            "downloads" => "Move to Downloads".to_string(),
                            _ => format!("Open with {}", items[i].name),
                        };
                        tip.set_text(&text);
                        tip.set_visible(true);
                        let (w, h) = tip.size();
                        fixed.move_(&tip.widget, (items[i].x + items[i].size / 2.0 - w / 2.0).max(4.0).round(), (items[i].top - h - 6.0).max(2.0).round());
                    }
                    None => tip.set_visible(false),
                }
            }
            match hit.map(|i| items[i].role) {
                Some("trash") | Some("downloads") => gdk::DragAction::MOVE,
                Some(_) => gdk::DragAction::COPY,
                None => gdk::DragAction::empty(),
            }
        });
    }
    {
        let (items, pointer, tip) = (items.clone(), pointer.clone(), tip.clone());
        target.connect_leave(move |_| {
            pointer.borrow_mut().x = None;
            DROP_HOT.with(|h| h.set(None));
            tip.set_visible(false);
            for it in items.borrow().iter() {
                if let Kind::Icon { widget, .. } = &it.kind {
                    widget.set_opacity(1.0);
                }
            }
        });
    }
    {
        let (items, tip) = (items.clone(), tip.clone());
        target.connect_drop(move |_, value, _, _| {
            let Ok(list) = value.get::<gdk::FileList>() else { return false };
            let files = list.files();
            let items = items.borrow();
            let Some(i) = DROP_HOT.with(|h| h.take()) else { return false };
            for it in items.iter() {
                if let Kind::Icon { widget, .. } = &it.kind {
                    widget.set_opacity(1.0);
                }
            }
            tip.set_visible(false);
            let Some(it) = items.get(i) else { return false };
            match it.role {
                "trash" => {
                    for f in &files {
                        let _ = f.trash(gio::Cancellable::NONE);
                    }
                }
                "downloads" => {
                    if let Some(dir) = stack::downloads_dir() {
                        stack::move_into(&files, &dir);
                    }
                }
                _ => {
                    if let Some(info) = it.desktop.as_ref().and_then(|id| gio::DesktopAppInfo::new(id)) {
                        let _ = info.launch(&files, None::<&gio::AppLaunchContext>);
                    }
                }
            }
            true
        });
    }
    fixed.add_controller(target);

    // Animate and lay out every frame.
    {
        let items = items.clone();
        let pointer = pointer.clone();
        let plate = plate.clone();
        let tip = tip.clone();
        let card = card.clone();
        let window = window.clone();
        let card_region: Cell<Option<(i32, i32, i32, i32)>> = Cell::new(None);
        let last_frame = Cell::new(0i64);
        let was_hidden = Cell::new(false);
        let last_slide = Cell::new(0i32);
        fixed.add_tick_callback(move |fixed, clock| {
            // Ease by elapsed time, not per frame: when frames are slow (software rendering) the icons still
            // reach their size in the same fraction of a second instead of crawling.
            let now = clock.frame_time();
            let dt_ms = if last_frame.get() == 0 { 16.7 } else { ((now - last_frame.get()) as f64 / 1000.0).clamp(1.0, 200.0) };
            last_frame.set(now);
            let width = fixed.width();
            if width <= 0 {
                return glib::ControlFlow::Continue;
            }
            let shown = layout(fixed, &items, &pointer, &plate, &tip, &card, width as f64, dt_ms);
            // The Downloads stack: opened by a click on the icon, closed again when the pointer has left it for a moment.
            if STACK_TOGGLE.with(|t| t.take()) {
                if STACK_OPEN.with(|o| o.get()) {
                    STACK_OPEN.with(|o| o.set(false));
                    STACK_RECT.with(|r| r.set(None));
                } else {
                    stack_refill();
                    STACK_OPEN.with(|o| o.set(true));
                    STACK_LEFT.with(|l| l.set(None));
                    card.set_visible(false);
                }
            }
            if STACK_OPEN.with(|o| o.get()) {
                let list = items.borrow();
                if let Some(it) = list.iter().find(|i| i.role == "downloads") {
                    stack_holder.set_visible(true);
                    let (_, w, _, _) = stack_holder.measure(gtk::Orientation::Horizontal, -1);
                    let (_, h, _, _) = stack_holder.measure(gtk::Orientation::Vertical, -1);
                    let cx = (it.x + it.size / 2.0 - w as f64 / 2.0).clamp(4.0, (width as f64 - w as f64 - 4.0).max(4.0)).round();
                    let cy = (it.top - h as f64 - 10.0).round().max(2.0);
                    let rect = (cx, cy, w as f64, h as f64);
                    if STACK_RECT.with(|r| r.replace(Some(rect))) != Some(rect) {
                        fixed.move_(&stack_holder, cx, cy);
                    }
                    let p = pointer.borrow();
                    let inside = p.x.is_some_and(|px| px >= cx - 8.0 && px <= cx + w as f64 + 8.0 && p.y >= cy - 8.0 && p.y <= it.top + it.size + 14.0 && p.y >= cy - 8.0)
                        || stack::DRAGGING.with(|d| d.get());
                    drop(p);
                    if inside {
                        STACK_LEFT.with(|l| l.set(None));
                    } else if STACK_LEFT.with(|l| l.get()).is_none() {
                        STACK_LEFT.with(|l| l.set(Some(std::time::Instant::now())));
                    } else if STACK_LEFT.with(|l| l.get()).is_some_and(|t| t.elapsed() > Duration::from_millis(900)) {
                        STACK_OPEN.with(|o| o.set(false));
                        STACK_RECT.with(|r| r.set(None));
                    }
                }
            } else if stack_holder.is_visible() {
                stack_holder.set_visible(false);
            }
            let stack_rect = STACK_RECT.with(|r| r.get()).map(|(x, y, w, h)| (x as i32, y as i32, w as i32, h as i32));
            let shown = match (shown, stack_rect) {
                (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.min(b.1), (a.0 + a.2).max(b.0 + b.2) - a.0.min(b.0), (a.1 + a.3).max(b.1 + b.3) - a.1.min(b.1))),
                (a, b) => a.or(b),
            };
            let slide = SLIDE.with(|d| d.get()).round() as i32;
            if slide != last_slide.get() {
                window.set_margin(Edge::Bottom, -slide);
                last_slide.set(slide);
            }
            let hidden_now = dock_hidden();
            if *last_width.borrow() != width || card_region.get() != shown || was_hidden.get() != hidden_now {
                *last_width.borrow_mut() = width;
                card_region.set(shown);
                was_hidden.set(hidden_now);
                set_input_region(&window, width as f64, &items.borrow(), shown);
            }
            glib::ControlFlow::Continue
        });
    }

    window.set_child(Some(&fixed));
    window.present();

    // A thin invisible strip along the bottom edge of the screen: with auto-hide on, the pointer reaching it brings the Dock back.
    let edge = gtk::ApplicationWindow::new(app);
    edge.add_css_class("mango-edge");
    edge.init_layer_shell();
    edge.set_namespace(Some("mango-dock-edge"));
    edge.set_layer(Layer::Top);
    for e in [Edge::Left, Edge::Right, Edge::Bottom] {
        edge.set_anchor(e, true);
    }
    edge.set_exclusive_zone(0);
    edge.set_default_size(-1, 3);
    let strip = gtk::Box::new(gtk::Orientation::Vertical, 0);
    strip.set_height_request(3);
    edge.set_child(Some(&strip));
    let near = gtk::EventControllerMotion::new();
    near.connect_enter(|_, _, _| EDGE_IN.with(|e| e.set(true)));
    near.connect_leave(|_| EDGE_IN.with(|e| e.set(false)));
    edge.add_controller(near);
    edge.present();
    edge.set_visible(false);
    // Shown only while auto-hide is on.
    let slow = std::cell::Cell::new(0u32);
    glib::timeout_add_local(Duration::from_millis(250), move || {
        if mango_core::efficiency::skip(&slow) {
            return glib::ControlFlow::Continue;
        }
        let on = AUTOHIDE.with(|a| a.get());
        if edge.is_visible() != on {
            edge.set_visible(on);
        }
        glib::ControlFlow::Continue
    });
}

/// Which item is under (x, y), if the point is inside an item's column.
fn hovered(items: &[Item], x: f64, y: f64) -> Option<usize> {
    for (i, it) in items.iter().enumerate() {
        if matches!(it.kind, Kind::Separator { .. }) {
            continue;
        }
        let half_gap = gap_for(it.size) / 2.0;
        if x >= it.x - half_gap && x < it.x + it.size + half_gap && y >= it.top - 6.0 {
            return Some(i);
        }
    }
    None
}

/// The size every item should grow to with the pointer at `mouse_x`: the Windows Dock's cosine wave. It is solved over a few
/// passes against the *magnified* row, so the icon right under the pointer reaches full size even near the ends.
fn wave_sizes(separators: &[bool], mouse_x: Option<f64>, width: f64) -> Vec<f64> {
    let (base, big, gap) = (icon(), magnified(), gap());
    let mut sizes: Vec<f64> = separators.iter().map(|sep| if *sep { SEPARATOR_W } else { base }).collect();
    let Some(mouse) = mouse_x.filter(|_| big > base) else { return sizes };
    for _ in 0..WAVE_PASSES {
        let row: Vec<(f64, bool)> = sizes.iter().copied().zip(separators.iter().copied()).collect();
        let mut x = (width - row_width(&row)) / 2.0;
        let centers: Vec<f64> = row
            .iter()
            .map(|(size, sep)| {
                let center = x + size / 2.0;
                x += size + if *sep { gap } else { gap_for(*size) };
                center
            })
            .collect();
        for ((size, sep), center) in sizes.iter_mut().zip(separators).zip(centers) {
            if *sep {
                continue;
            }
            let d = (mouse - center).abs() / (base + gap);
            *size = if d < WAVE_RANGE { base + (big - base) * (0.5 * (1.0 + (std::f64::consts::PI * d / WAVE_RANGE).cos())).powf(1.15) } else { base };
        }
    }
    sizes
}

/// One step of a critically damped spring: starts and stops smoothly, yet reacts fast. Returns (value, velocity).
fn spring(value: f64, velocity: f64, target: f64, smooth: f64, dt: f64) -> (f64, f64) {
    let omega = 2.0 / smooth;
    let k = omega * dt;
    let decay = 1.0 / (1.0 + k + 0.48 * k * k + 0.235 * k * k * k);
    let change = value - target;
    let temp = (velocity + omega * change) * dt;
    let velocity = (velocity - omega * temp) * decay;
    let next = target + (change + temp) * decay;
    if (target - next).abs() < 0.08 && velocity.abs() < 0.6 {
        (target, 0.0)
    } else {
        (next, velocity)
    }
}

fn layout(
    fixed: &gtk::Fixed,
    items: &Rc<RefCell<Vec<Item>>>,
    pointer: &Rc<RefCell<Pointer>>,
    plate: &gtk::Overlay,
    tip: &Tip,
    card: &gtk::Box,
    width: f64,
    dt_ms: f64,
) -> Option<(i32, i32, i32, i32)> {
    let mut items = items.borrow_mut();
    let (mouse_x, mouse_y) = {
        let p = pointer.borrow();
        (p.x, p.y)
    };
    // The "hover zone" keeps the Dock magnified while the pointer is over it or the swollen icons.
    let zone_top = WINDOW_H - BOTTOM_MARGIN - (magnified() + PAD * 2.0 + DOT_SPACE) - 8.0;
    // The pointer on the window card (or the gap between it and the icon) counts as still being on the icon.
    let over_card = LAST_CARD.with(|c| c.get()).zip(mouse_x).is_some_and(|((cx, cy, cw, ch), mx)| {
        mx >= cx - 6.0 && mx <= cx + cw + 6.0 && mouse_y >= cy - 6.0 && mouse_y <= cy + ch + 16.0
    });
    let (mouse_x, mouse_y) = if over_card { (Some(LAST_CENTER.with(|c| c.get())), WINDOW_H - 1.0) } else { (mouse_x.filter(|_| mouse_y >= zone_top), mouse_y) };

    // Auto-hide: the whole Dock slides down out of the surface a moment after the pointer leaves it.
    let dragging = DRAG.with(|d| d.borrow().is_some()) || STACK_OPEN.with(|o| o.get());
    if mouse_x.is_some() || dragging || EDGE_IN.with(|e| e.get()) {
        LAST_NEAR.with(|l| l.set(Some(std::time::Instant::now())));
    }
    let want_hidden = AUTOHIDE.with(|a| a.get()) && !dragging && LAST_NEAR.with(|l| l.get()).is_none_or(|t| t.elapsed() > Duration::from_millis(450));
    let hidden = HIDDEN.with(|h| {
        let target = if want_hidden { 1.0 } else { 0.0 };
        let mut v = h.get();
        let ease = 1.0 - (-dt_ms / 70.0).exp();
        v += (target - v) * ease;
        if (target - v).abs() < 0.005 {
            v = target;
        }
        h.set(v);
        v
    });
    // The surface itself slides down off the screen (a negative bottom margin); the layout inside stays put.
    SLIDE.with(|d| d.set(hidden * slide_max()));

    // Resting layout.
    let rest: Vec<(f64, bool)> = items.iter().map(|it| (it.base_width(), matches!(it.kind, Kind::Separator { .. }))).collect();
    let rest_total = row_width(&rest);
    let mut cx = (width - rest_total) / 2.0;
    let mut centers = Vec::with_capacity(items.len());
    for (size, is_sep) in &rest {
        centers.push(cx + size / 2.0);
        cx += size + if *is_sep { gap() } else { gap_for(*size) };
    }

    // Where each app's icon rests, for the genie (written only when it changes).
    {
        let from_bottom = BOTTOM_MARGIN + PAD + DOT_SPACE + icon() / 2.0;
        let mut text = String::new();
        for (i, it) in items.iter().enumerate() {
            if it.keys.is_empty() {
                continue;
            }
            text.push_str(&format!("{}\t{:.0}\t{:.0}\t{:.0}\n", it.keys.join(","), centers[i], from_bottom, icon()));
        }
        if LAST_POS.with(|p| p.borrow().as_str() != text.as_str()) {
            if let Some(dir) = windows_file().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
                let _ = std::fs::write(dir.join("dockpos"), &text);
            }
            LAST_POS.with(|p| *p.borrow_mut() = text);
        }
    }

    // Spring each icon towards its size under the pointer.
    let separators: Vec<bool> = items.iter().map(|it| matches!(it.kind, Kind::Separator { .. })).collect();
    // No magnification while an icon is being dragged out.
    let targets = wave_sizes(&separators, mouse_x.filter(|_| DRAG.with(|d| d.borrow().is_none())), width);
    let smooth = if mouse_x.is_some() { 0.032 } else { 0.055 }; // crisp tracking while hovering, soft settle on leave
    for (it, target) in items.iter_mut().zip(targets) {
        if matches!(it.kind, Kind::Icon { .. }) {
            (it.size, it.velocity) = spring(it.size, it.velocity, target, smooth, dt_ms.min(50.0) / 1000.0);
        }
    }

    // Final positions, centred on the screen, icons bottom-aligned inside the plate.
    let sizes: Vec<(f64, bool)> = items.iter().map(|it| (it.size, matches!(it.kind, Kind::Separator { .. }))).collect();
    let total = row_width(&sizes);
    let mut x = (width - total) / 2.0;
    let plate_bottom = WINDOW_H - BOTTOM_MARGIN;
    let drag = DRAG.with(|d| d.borrow().clone());
    for (idx, it) in items.iter_mut().enumerate() {
        it.x = x;
        match &it.kind {
            Kind::Icon { widget, resize } => {
                it.top = plate_bottom - PAD - DOT_SPACE - it.size;
                // Even steps: half as many re-layouts while the icons swell, and the eye cannot tell.
                let px = ((it.size / 2.0).round() * 2.0) as i32;
                if px != it.px {
                    resize(px);
                    it.px = px;
                }
                // A launching app hops up and down until its window is there (or a few seconds have passed).
                let lift = BOUNCING.with(|b| {
                    let mut map = b.borrow_mut();
                    match map.get(&it.name).map(|t| t.elapsed().as_secs_f64()) {
                        Some(t) if it.wins.is_empty() && t < 6.0 => 22.0 * (std::f64::consts::PI * t / 0.6).sin().abs() * (1.0 - t / 6.0),
                        Some(_) => {
                            map.remove(&it.name);
                            0.0
                        }
                        None => 0.0,
                    }
                });
                let mut at = (it.x.round() as i32, (it.top - lift).round() as i32);
                if let Some((di, dx, dy)) = drag {
                    if di == idx {
                        at = ((it.x + dx).round() as i32, (it.top + dy).round() as i32);
                    }
                }
                if at != it.placed {
                    fixed.move_(widget, at.0 as f64, at.1 as f64);
                    it.placed = at;
                }
                if let Some(dot) = &it.dot {
                    let dot_at = ((it.x + it.size / 2.0 - 2.0).round() as i32, (plate_bottom - PAD - DOT_SPACE + 3.0).round() as i32);
                    if dot_at != it.dot_placed {
                        fixed.move_(dot, dot_at.0 as f64, dot_at.1 as f64);
                        it.dot_placed = dot_at;
                    }
                }
                x += it.size + gap_for(it.size);
            }
            Kind::Separator { line } => {
                it.top = plate_bottom - PAD - DOT_SPACE - icon() * 0.89;
                let at = (it.x.round() as i32, it.top.round() as i32);
                if at != it.placed {
                    fixed.move_(line, at.0 as f64, at.1 as f64);
                    it.placed = at;
                }
                x += SEPARATOR_W + gap();
            }
        }
    }

    // The plate follows the row (touched only when it actually changed).
    let plate_w = (total + SIDE * 2.0).round() as i32;
    let plate_at = (((width - total) / 2.0 - SIDE).round() as i32, (plate_bottom - plate_h()).round() as i32, plate_w, plate_h() as i32);
    if LAST_PLATE.with(|p| p.replace(plate_at)) != plate_at {
        plate.set_size_request(plate_w, plate_h() as i32);
        fixed.move_(plate, plate_at.0 as f64, plate_at.1 as f64);
        // The glass shows the wallpaper behind wherever it now is.
        if let Some(glass) = plate.child() {
            glass.queue_draw();
        }
    }

    // Above the hovered icon: its name, or a card listing its open windows.
    let hover = mouse_x.and_then(|mx| hovered(&items, mx, mouse_y));
    let center = hover.map(|i| (items[i].x + items[i].size / 2.0).round());
    if let Some(c) = center {
        LAST_CENTER.with(|l| l.set(c));
    }
    match (hover, center) {
        (Some(i), Some(center)) if !items[i].wins.is_empty() => {
            // The window card. Its rows are rebuilt only when the windows change, never while the icons swell.
            if LAST_TIP.with(|t| t.borrow_mut().take()).is_some() {
                tip.set_visible(false);
            }
            let it = &items[i];
            let sig = format!("{}|{}", it.name, it.wins.iter().map(|w| format!("{}:{}:{}:{};", w.id, w.minimized as u8, w.focused as u8, w.title)).collect::<String>());
            // Shown before it is rebuilt and measured: a hidden widget measures as zero, and one rebuilt while hidden
            // can keep the width of the cards it held before.
            card.set_visible(true);
            if LAST_FILL.with(|f| f.borrow().as_deref() != Some(sig.as_str())) {
                fill_card(card, &it.name, &it.wins);
                LAST_FILL.with(|f| *f.borrow_mut() = Some(sig));
            }
            // Fresh snapshots about once a second while the card is open.
            if LAST_REQ.with(|r| r.get()).is_none_or(|t| t.elapsed() > Duration::from_millis(1100)) {
                request_thumbs(&it.wins.iter().take(4).map(|w| w.id).collect::<Vec<_>>());
            }
            let (_, w, _, _) = card.measure(gtk::Orientation::Horizontal, -1);
            let (_, h, _, _) = card.measure(gtk::Orientation::Vertical, -1);
            let cx = (center - w as f64 / 2.0).clamp(4.0, (width - w as f64 - 4.0).max(4.0)).round();
            let cy = (it.top - h as f64 - 8.0).round().max(2.0);
            let rect = (cx, cy, w as f64, h as f64);
            if std::env::var_os("MANGO_DEBUG").is_some() && LAST_CARD.with(|c| c.get()) != Some(rect) {
                eprintln!("dock card: rect {rect:?}, icon top {:.0}, center {center:.0}, surface height {WINDOW_H}", it.top);
            }
            if LAST_CARD.with(|c| c.replace(Some(rect))) != Some(rect) {
                fixed.move_(card, cx, cy);
            }
            card.set_visible(true);
        }
        (Some(i), Some(center)) => {
            // No windows: just the name.
            card.set_visible(false);
            LAST_CARD.with(|c| c.set(None));
            LAST_FILL.with(|f| *f.borrow_mut() = None);
            let wanted = Some((items[i].name.clone(), center as i32, items[i].top.round() as i32, String::new()));
            if LAST_TIP.with(|t| t.replace(wanted.clone())) != wanted {
                tip.set_text(&items[i].name);
                tip.set_visible(true);
                let (w, h) = tip.size();
                let tx = (center - w / 2.0).clamp(4.0, width - w - 4.0);
                fixed.move_(&tip.widget, tx.round(), (items[i].top - h - 6.0).round());
            }
        }
        _ => {
            if LAST_TIP.with(|t| t.borrow_mut().take()).is_some() {
                tip.set_visible(false);
            }
            card.set_visible(false);
            LAST_CARD.with(|c| c.set(None));
            LAST_FILL.with(|f| *f.borrow_mut() = None);
        }
    }
    LAST_CARD.with(|c| c.get()).map(|(x, y, w, h)| (x as i32, y as i32, w as i32, h as i32))
}

/// Whether the Dock is (nearly) slid away, so only a thin strip at the screen edge takes the pointer.
/// The most the Dock slides: its whole plate and margin, so nothing but the transparent top of the surface stays on screen.
fn slide_max() -> f64 {
    plate_h() + BOTTOM_MARGIN + 6.0
}

fn dock_hidden() -> bool {
    HIDDEN.with(|h| h.get()) > 0.5
}

fn send_command(text: String) {
    if let Some(dir) = windows_file().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        let _ = std::fs::write(dir.join("cmd"), text);
    }
}

fn thumbs_dir() -> Option<std::path::PathBuf> {
    windows_file().and_then(|p| p.parent().map(|d| d.join("thumbs")))
}

/// Puts the latest snapshot of window `id` (if the compositor has made one) into its preview picture.
fn load_thumb(id: u32) {
    let Some(file) = thumbs_dir().map(|d| d.join(format!("{id}.ppm"))) else { return };
    let Ok(pixbuf) = gtk::gdk_pixbuf::Pixbuf::from_file(&file) else { return };
    THUMBS.with(|t| {
        if let Some(picture) = t.borrow().get(&id) {
            picture.set_paintable(Some(&gdk::Texture::for_pixbuf(&pixbuf)));
            picture.set_size_request(pixbuf.width(), pixbuf.height());
        }
    });
}

/// Asks the compositor for fresh snapshots of these windows.
fn request_thumbs(ids: &[u32]) {
    if ids.is_empty() {
        return;
    }
    send_command(format!("thumb {}", ids.iter().map(u32::to_string).collect::<Vec<_>>().join(" ")));
    LAST_REQ.with(|r| r.set(Some(std::time::Instant::now())));
}

/// Rebuilds the card: one preview tile per open window, side by side. A tile has the window's title, a ✕ to
/// close it, and a picture of its contents; clicking the tile brings the window to the front.
fn fill_card(card: &gtk::Box, name: &str, wins: &[Win]) {
    while let Some(child) = card.first_child() {
        card.remove(&child);
    }
    THUMBS.with(|t| t.borrow_mut().clear());
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    for win in wins.iter().take(4) {
        let id = win.id;
        let text = if win.title.is_empty() { name.to_string() } else { win.title.clone() };

        let title = gtk::Label::new(Some(&if win.minimized { format!("{text} (minimized)") } else { text }));
        title.add_css_class("dock-tile-title");
        title.set_xalign(0.0);
        title.set_hexpand(true);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_width_chars(18);
        title.set_max_width_chars(30);

        let close = gtk::Button::from_icon_name("window-close-symbolic");
        close.add_css_class("dock-win-close");
        close.set_focusable(false);
        close.set_tooltip_text(Some("Close this window"));
        close.connect_clicked(move |_| send_command(format!("close {id}")));

        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        head.append(&title);
        head.append(&close);

        let picture = gtk::Picture::new();
        picture.add_css_class("dock-thumb");
        picture.set_size_request(240, 150);
        picture.set_can_shrink(false);
        picture.set_content_fit(gtk::ContentFit::Fill);
        THUMBS.with(|t| t.borrow_mut().insert(id, picture.clone()));

        let tile = gtk::Box::new(gtk::Orientation::Vertical, 8);
        tile.add_css_class("dock-tile");
        if win.focused {
            tile.add_css_class("focused");
        }
        tile.append(&head);
        tile.append(&picture);
        let click = gtk::GestureClick::new();
        click.connect_released(move |_, _, _, _| send_command(format!("open {id}")));
        tile.add_controller(click);
        row.append(&tile);
        load_thumb(id); // an older snapshot at once, if there is one
    }
    card.append(&row);
    LAST_REQ.with(|r| r.set(None));
    request_thumbs(&wins.iter().take(4).map(|w| w.id).collect::<Vec<_>>());
}

/// Restrict input to the Dock band so the transparent rest of the surface does not eat clicks.
fn set_input_region(window: &gtk::ApplicationWindow, width: f64, items: &[Item], card: Option<(i32, i32, i32, i32)>) {
    let Some(surface) = window.surface() else { return };
    // Widest the row can get: every icon at rest plus the extra from the magnification wave.
    let rest: Vec<(f64, bool)> = items.iter().map(|it| (it.base_width(), matches!(it.kind, Kind::Separator { .. }))).collect();
    let half = (row_width(&rest) / 2.0 + (magnified() - icon()) * 3.0 + SIDE + 24.0).min(width / 2.0);
    let mut top = (WINDOW_H - BOTTOM_MARGIN - (magnified() + PAD * 2.0 + DOT_SPACE) - 8.0).max(0.0);
    let mut half = half;
    if dock_hidden() {
        // Slid away: only a few pixels along the bottom edge listen for the pointer.
        top = WINDOW_H - slide_max() - 3.0;
        half = width / 2.0;
    }
    let rect = cairo::RectangleInt::new(
        (width / 2.0 - half) as i32,
        top as i32,
        (half * 2.0) as i32,
        (if dock_hidden() { 3.0 } else { WINDOW_H - top }) as i32,
    );
    let region = cairo::Region::create_rectangle(&rect);
    if let Some((x, y, w, h)) = card {
        // The window card sits above the icons, so it needs its own part of the input region.
        let _ = region.union_rectangle(&cairo::RectangleInt::new(x - 4, y - 4, w + 8, h + 16));
    }
    surface.set_input_region(&region);
}

fn main() -> glib::ExitCode {
    mango_ui::quiet_gpu();
    let Some(_lock) = mango_core::single_instance("dock") else {
        eprintln!("mango-dock is already running");
        return glib::ExitCode::SUCCESS;
    };
    let app = gtk::Application::builder().application_id("org.mango.dock").build();
    app.connect_startup(|_| {
        if let (Some(settings), Some(display)) = (gtk::Settings::default(), gdk::Display::default()) {
            // Prefer a full-colour icon theme when one is installed.
            let theme = gtk::IconTheme::for_display(&display);
            for name in ["Papirus-Dark", "Papirus", "Adwaita"] {
                if theme.search_path().iter().any(|p| p.join(name).exists()) {
                    settings.set_gtk_icon_theme_name(Some(name));
                    break;
                }
            }
        }
        mango_ui::install_css(CSS);
    });
    app.connect_activate(build);
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(app_id: &str) -> Win {
        Win { id: 1, app_id: app_id.into(), minimized: false, focused: false, title: String::new() }
    }

    #[test]
    fn every_open_app_gets_an_icon_and_keeps_its_place() {
        let wins = [win("org.mango.system"), win("Brave-browser"), win("code"), win("code")];
        let claimed = vec!["brave-browser".to_string()];
        let resolve = |a: &str| (a == "code").then(|| "code.desktop".to_string());
        let got = extra_apps(&wins, &claimed, &["code.desktop".into(), "gone.desktop".into()], resolve);
        assert_eq!(got, ["code.desktop", "org.mango.system"]);
    }

    #[test]
    fn the_icon_under_the_pointer_reaches_full_size_even_at_the_end() {
        PARAMS.with(|p| p.set((48.0, 80.0)));
        let separators = [false, false, false, false, false, true, false];
        let width = 1280.0;
        let rest: Vec<(f64, bool)> = separators.iter().map(|s| (if *s { SEPARATOR_W } else { 48.0 }, *s)).collect();
        let first_center = (width - row_width(&rest)) / 2.0 + 24.0;
        let sizes = wave_sizes(&separators, Some(first_center - 20.0), width);
        assert!(sizes[0] > 79.0, "{sizes:?}");
        assert_eq!(sizes[6], 48.0);
        assert_eq!(wave_sizes(&separators, None, width)[0], 48.0);
    }
}
