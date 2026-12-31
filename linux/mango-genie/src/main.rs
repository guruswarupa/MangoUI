//! mango-genie: plays the genie effect. The compositor leaves a picture of the window in `mango/genie.ppm` and a line
//! in `mango/genie` (`minimize|restore  seq  x  y  w  h  app_id`); this draws the window being drawn into the Dock icon
//! (or out of it) over the whole screen, a few pixel rows at a time, as macOS does it: first the bottom of the window is
//! pulled down to the icon, so its sides bend into two S-shaped curves, then the window slides down between those
//! curves and disappears into the icon. Restoring plays the same backwards.
//! The Dock leaves the icon positions in `mango/dockpos` (`keys  centre_x  height_above_the_bottom  icon_width`).

use std::{cell::{Cell, RefCell}, path::PathBuf, rc::Rc, time::Duration};

use gtk4::{self as gtk, cairo, gdk, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

const ROWS: usize = 120;
const MINIMIZE_MS: f64 = 520.0;
const RESTORE_MS: f64 = 460.0;
/// The picture rests over the window this long before it moves, until the compositor has taken the window away.
const LEAD_MS: f64 = 80.0;
/// And over the restored window this long, until the compositor has put the window back.
const HOLD_MS: f64 = 140.0;

struct Anim {
    restore: bool,
    image: cairo::ImageSurface,
    /// Window rectangle.
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    /// The icon the window goes into: centre x, centre y, width.
    ix: f64,
    iy: f64,
    iw: f64,
    start: i64,
}

fn run_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("mango"))
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn ease_in_out(t: f64) -> f64 {
    0.5 - 0.5 * (std::f64::consts::PI * t.clamp(0.0, 1.0)).cos()
}

/// Where the Dock icon for this app is: (centre x, height above the bottom of the screen, width). None: unknown.
fn icon_for(app: &str) -> Option<(f64, f64, f64)> {
    let text = std::fs::read_to_string(run_dir()?.join("dockpos")).ok()?;
    let app = app.to_lowercase();
    text.lines().find_map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() >= 3 && f[0].split(',').any(|k| k == app) {
            Some((f[1].parse().ok()?, f[2].parse().ok()?, f.get(3).and_then(|w| w.parse().ok()).unwrap_or(48.0)))
        } else {
            None
        }
    })
}

/// How far the sides have bent (and the bottom has been pulled down), and how far the window has slid into the icon,
/// at progress `p` (0 the window as it is, 1 inside the icon). Sliding starts before the bending is quite done.
fn phases(p: f64) -> (f64, f64) {
    let bend = ease_in_out(p / 0.42);
    let slide = ((p - 0.28) / 0.72).clamp(0.0, 1.0);
    (bend, slide * slide * (1.6 - 0.6 * slide))
}

/// The two sides of the shape at height `y`: the curves stay put on the screen, and the window slides between them.
fn sides(a: &Anim, y: f64, bend: f64) -> (f64, f64) {
    let narrow = ease_in_out((y - a.y) / (a.iy - a.y).max(80.0)) * bend;
    (lerp(a.x, a.ix - a.iw / 2.0, narrow), lerp(a.x + a.w, a.ix + a.iw / 2.0, narrow))
}

fn draw(cr: &cairo::Context, a: &Anim, p: f64) {
    let (iw, ih) = (a.image.width() as f64, a.image.height() as f64);
    let (bend, slide) = phases(p);
    let top = lerp(a.y, a.iy, slide);
    // Stretched down to the icon as the sides bend; it keeps that height while it slides.
    let height = lerp(a.h, (a.iy - a.y).max(80.0), bend);
    // What has not yet gone into the icon.
    let shown = if bend > 0.0 { ((a.iy - top) / height).clamp(0.0, 1.0) } else { 1.0 };
    if shown <= 0.0 {
        return;
    }
    let rows: Vec<(f64, f64, f64, f64)> = (0..=ROWS)
        .map(|r| {
            let v = shown * r as f64 / ROWS as f64;
            let y = top + v * height;
            let (left, right) = sides(a, y, bend);
            (left, right, y, v * ih)
        })
        .collect();
    let _ = cr.save();
    // The outline, so the sides are smooth curves and not a staircase of strips.
    for (left, _, y, _) in &rows {
        cr.line_to(*left, *y);
    }
    for (_, right, y, _) in rows.iter().rev() {
        cr.line_to(*right, *y);
    }
    cr.close_path();
    cr.clip();
    cr.set_antialias(cairo::Antialias::None); // no faint seams between the strips
    let pattern = cairo::SurfacePattern::create(&a.image);
    pattern.set_extend(cairo::Extend::Pad);
    pattern.set_filter(cairo::Filter::Bilinear);
    // Each row of the shape is a strip of the window's picture stretched into its place: one pattern, moved for every
    // row, filling a rectangle.
    for pair in rows.windows(2) {
        let ((l0, r0, y0, s0), (l1, r1, y1, s1)) = (pair[0], pair[1]);
        let (left, width, tall) = ((l0 + l1) / 2.0, ((r0 + r1) - (l0 + l1)) / 2.0, (y1 - y0).max(0.01));
        let (kx, ky) = (iw / width.max(0.5), (s1 - s0) / tall);
        pattern.set_matrix(cairo::Matrix::new(kx, 0.0, 0.0, ky, -left * kx, s0 - y0 * ky));
        let _ = cr.set_source(&pattern);
        cr.rectangle(l0.min(l1), y0, r0.max(r1) - l0.min(l1), tall + 1.0);
        let _ = cr.fill();
    }
    let _ = cr.restore();
}

/// The picture as something cairo can draw (made once per animation).
fn to_surface(p: &gtk::gdk_pixbuf::Pixbuf) -> Option<cairo::ImageSurface> {
    let (w, h, n, stride) = (p.width(), p.height(), p.n_channels() as usize, p.rowstride() as usize);
    let mut surface = cairo::ImageSurface::create(cairo::Format::Rgb24, w, h).ok()?;
    let out_stride = surface.stride() as usize;
    let bytes = p.read_pixel_bytes();
    {
        let mut data = surface.data().ok()?;
        for y in 0..h as usize {
            for x in 0..w as usize {
                let i = y * stride + x * n;
                let o = y * out_stride + x * 4;
                // cairo's RGB24 is B, G, R, unused on a little-endian machine.
                data[o] = bytes[i + 2];
                data[o + 1] = bytes[i + 1];
                data[o + 2] = bytes[i];
                data[o + 3] = 255;
            }
        }
    }
    Some(surface)
}

fn main() -> glib::ExitCode {
    let Some(_lock) = mango_core::single_instance("genie") else {
        eprintln!("mango-genie is already running");
        return glib::ExitCode::SUCCESS;
    };
    let app = gtk::Application::builder().application_id("org.mango.genie").flags(gtk::gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| {
        if let Some(display) = gdk::Display::default() {
            let css = gtk::CssProvider::new();
            css.load_from_string("window.mango-genie { background: transparent; }");
            gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
    });
    app.connect_activate(|app| {
        if !app.windows().is_empty() {
            return;
        }
        let window = gtk::ApplicationWindow::new(app);
        window.add_css_class("mango-genie");
        window.init_layer_shell();
        window.set_namespace(Some("mango-genie"));
        window.set_layer(Layer::Overlay);
        for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            window.set_anchor(e, true);
        }
        window.set_exclusive_zone(-1);
        window.set_keyboard_mode(KeyboardMode::None);

        let current: Rc<RefCell<Option<Anim>>> = Rc::new(RefCell::new(None));
        let progress = Rc::new(Cell::new(0.0f64));
        let area = gtk::DrawingArea::new();
        {
            let (current, progress) = (current.clone(), progress.clone());
            area.set_draw_func(move |_, cr, _, _| {
                if let Some(a) = current.borrow().as_ref() {
                    draw(cr, a, progress.get());
                }
            });
        }
        window.set_child(Some(&area));
        window.present();
        // The overlay never takes the pointer: its input region is empty.
        {
            let w2 = window.clone();
            glib::idle_add_local_once(move || {
                if let Some(surface) = w2.surface() {
                    surface.set_input_region(&cairo::Region::create());
                }
            });
        }

        // Watch for requests.
        let last_seq = Rc::new(Cell::new(0u32));
        {
            let (current, progress, area, last_seq) = (current.clone(), progress.clone(), area.clone(), last_seq.clone());
            glib::timeout_add_local(Duration::from_millis(12), move || {
                let Some(dir) = run_dir() else { return glib::ControlFlow::Continue };
                let Ok(line) = std::fs::read_to_string(dir.join("genie")) else { return glib::ControlFlow::Continue };
                let f: Vec<&str> = line.trim().split('\t').collect();
                if f.len() < 7 {
                    return glib::ControlFlow::Continue;
                }
                let seq: u32 = f[1].parse().unwrap_or(0);
                if seq == 0 || seq == last_seq.get() {
                    return glib::ControlFlow::Continue;
                }
                last_seq.set(seq);
                let Some(image) = gtk::gdk_pixbuf::Pixbuf::from_file(dir.join("genie.ppm")).ok().and_then(|p| to_surface(&p)) else { return glib::ControlFlow::Continue };
                let n = |i: usize| f[i].parse::<f64>().unwrap_or(0.0);
                let (sw, sh) = (area.width() as f64, area.height() as f64);
                let (ix, from_bottom, icon_width) = icon_for(f[6]).unwrap_or((sw / 2.0, 24.0, 44.0));
                let anim = Anim {
                    restore: f[0] == "restore",
                    image,
                    x: n(2),
                    y: n(3),
                    w: n(4),
                    h: n(5),
                    ix,
                    iy: sh - from_bottom,
                    iw: icon_width,
                    start: glib::monotonic_time(),
                };
                let restore = anim.restore;
                *current.borrow_mut() = Some(anim);
                progress.set(if restore { 1.0 } else { 0.0 });
                area.queue_draw();
                // Frames until it has played.
                let (current, progress) = (current.clone(), progress.clone());
                area.add_tick_callback(move |area, _| {
                    let (start, restore) = match current.borrow().as_ref() {
                        Some(a) => (a.start, a.restore),
                        None => return glib::ControlFlow::Break,
                    };
                    let ms = (glib::monotonic_time() - start) as f64 / 1000.0;
                    // MANGO_GENIE_SLOW=10 plays it ten times slower (for looking at the effect).
                    let slow: f64 = std::env::var("MANGO_GENIE_SLOW").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
                    let (lead, length, hold) = if restore { (0.0, RESTORE_MS, HOLD_MS) } else { (LEAD_MS, MINIMIZE_MS, 0.0) };
                    let t = ((ms - lead) / (slow * length)).clamp(0.0, 1.0);
                    // The easing is in the two stages themselves; restoring is the same played backwards.
                    let p = if restore { 1.0 - t } else { t };
                    progress.set(p);
                    area.queue_draw();
                    if t >= 1.0 && ms >= lead + slow * length + hold {
                        // Done: clear the picture.
                        let (current, area) = (current.clone(), area.clone());
                        glib::idle_add_local_once(move || {
                            *current.borrow_mut() = None;
                            area.queue_draw();
                        });
                        return glib::ControlFlow::Break;
                    }
                    glib::ControlFlow::Continue
                });
                glib::ControlFlow::Continue
            });
        }
        std::mem::forget(window);
    });
    app.run_with_args::<&str>(&[])
}
