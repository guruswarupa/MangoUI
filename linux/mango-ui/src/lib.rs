//! Shared GTK pieces for the Mango OS desktop programs: the theme engine (dark and light), base
//! styles, Fluent glyph labels, the mango logo, app-icon tiles and full-screen overlay windows
//! (launcher, menus, panels).
//!
//! Colours are GTK named colours (`@mango_text`, `@mango_popup_bg`, ...) defined per theme from the
//! Windows Mango OS's own palette, so every program's CSS stays theme-neutral and the whole desktop
//! switches at once when Settings changes the theme.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::{self as gtk, cairo, gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

pub const FONT_UI: &str = "'Inter', 'Noto Sans', 'Segoe UI', sans-serif";

/// Fluent System Icons code points shared by the programs (MIT licensed font).
pub mod g {
    pub const CHEVRON_UP: char = '\u{F2B6}';
    pub const CHEVRON_DOWN: char = '\u{F2A3}';
    pub const CHEVRON_LEFT: char = '\u{F2AA}';
    pub const CHEVRON_RIGHT: char = '\u{F2B0}';
    pub const CLIPBOARD: char = '\u{F2D5}';
    pub const BRIGHTNESS: char = '\u{E1F7}';
    pub const BATTERY: char = '\u{E143}';
    pub const WIFI: char = '\u{F8AC}';
    pub const WIFI_OFF: char = '\u{EE59}';
    pub const BLUETOOTH: char = '\u{F1DE}';
    pub const BLUETOOTH_OFF: char = '\u{E153}';
    pub const VOLUME: char = '\u{EB42}';
    pub const MUTE: char = '\u{EB4A}';
    pub const BELL: char = '\u{F114}';
    pub const SEARCH: char = '\u{F68F}';
    pub const DARK_THEME: char = '\u{E452}';
    pub const MOON: char = '\u{F87D}';
    pub const STAGE: char = '\u{F8BC}';
    pub const CAST: char = '\u{F26C}';
    pub const MUSIC: char = '\u{E851}';
    pub const PREVIOUS: char = '\u{F628}';
    pub const PLAY: char = '\u{F605}';
    pub const PAUSE: char = '\u{F5A1}';
    pub const NEXT: char = '\u{F569}';
    pub const PIN: char = '\u{F601}';
    pub const DISMISS: char = '\u{F369}';
    pub const CHECK: char = '\u{F294}';
    pub const TOGGLES: char = '\u{ED95}';
    pub const REFRESH: char = '\u{F190}';
    pub const SETTINGS: char = '\u{F6A9}';
    pub const TERMINAL: char = '\u{EE6F}';
}

// ---- theme -----------------------------------------------------------------------------------

/// One theme's colours. Values come from the Windows Mango OS's `ThemeManager`.
struct Palette {
    text: &'static str,
    secondary: &'static str,
    bar_bg: &'static str,
    bar_line: &'static str,
    popup_bg: &'static str,
    popup_border: &'static str,
    separator: &'static str,
    hover: &'static str,
    pressed: &'static str,
    window: &'static str,
    card: &'static str,
    sidebar: &'static str,
    field: &'static str,
    tile: &'static str,
    glass: &'static str,
    slider_track: &'static str,
    slider_fill: &'static str,
    dock_top: &'static str,
    dock_bottom: &'static str,
    dock_border: &'static str,
    tooltip: &'static str,
    dim: &'static str,
    accent: &'static str,
}

const DARK: Palette = Palette {
    text: "#F5F5F7",
    secondary: "rgba(235, 235, 245, 0.60)",
    bar_bg: "rgba(28, 28, 30, 0.784)",
    bar_line: "rgba(255, 255, 255, 0.11)",
    popup_bg: "rgba(56, 56, 64, 0.82)",
    popup_border: "rgba(255, 255, 255, 0.24)",
    separator: "rgba(255, 255, 255, 0.19)",
    hover: "rgba(255, 255, 255, 0.165)",
    pressed: "rgba(255, 255, 255, 0.25)",
    window: "#1E1E20",
    card: "#2A2A2D",
    sidebar: "#262628",
    field: "rgba(255, 255, 255, 0.15)",
    tile: "rgba(255, 255, 255, 0.12)",
    glass: "rgba(58, 58, 66, 0.90)",
    slider_track: "rgba(255, 255, 255, 0.34)",
    slider_fill: "rgba(255, 255, 255, 0.97)",
    dock_top: "rgba(44, 44, 52, 0.86)",
    dock_bottom: "rgba(27, 27, 33, 0.82)",
    dock_border: "rgba(255, 255, 255, 0.19)",
    tooltip: "rgba(58, 58, 60, 0.94)",
    dim: "rgba(20, 20, 26, 0.78)",
    accent: "#0A84FF",
};

const LIGHT: Palette = Palette {
    text: "#1D1D1F",
    secondary: "rgba(60, 60, 67, 0.62)",
    bar_bg: "rgba(242, 242, 244, 0.753)",
    bar_line: "rgba(0, 0, 0, 0.13)",
    popup_bg: "rgba(246, 246, 248, 0.95)",
    popup_border: "rgba(0, 0, 0, 0.10)",
    separator: "rgba(0, 0, 0, 0.13)",
    hover: "rgba(0, 0, 0, 0.11)",
    pressed: "rgba(0, 0, 0, 0.17)",
    window: "#F2F2F4",
    card: "#FFFFFF",
    sidebar: "#E8E8EB",
    field: "rgba(0, 0, 0, 0.08)",
    tile: "rgba(0, 0, 0, 0.055)",
    glass: "rgba(248, 248, 250, 0.94)",
    slider_track: "rgba(0, 0, 0, 0.20)",
    slider_fill: "rgba(255, 255, 255, 1.0)",
    dock_top: "rgba(250, 250, 252, 0.86)",
    dock_bottom: "rgba(236, 237, 243, 0.85)",
    dock_border: "rgba(255, 255, 255, 0.77)",
    tooltip: "rgba(236, 236, 236, 0.94)",
    dim: "rgba(240, 240, 245, 0.78)",
    accent: "#0A84FF",
};

thread_local! {
    static IS_DARK: Cell<bool> = const { Cell::new(true) };
    static EXTRA_CSS: RefCell<String> = const { RefCell::new(String::new()) };
    static PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static DRAWINGS: RefCell<Vec<glib::WeakRef<gtk::DrawingArea>>> = const { RefCell::new(Vec::new()) };
    static OPEN_POPUP: RefCell<Option<gtk::ApplicationWindow>> = const { RefCell::new(None) };
}

pub fn is_dark() -> bool {
    IS_DARK.with(Cell::get)
}

/// The text colour of the current theme as cairo RGB.
pub fn text_rgb() -> (f64, f64, f64) {
    if is_dark() { (0.961, 0.961, 0.969) } else { (0.114, 0.114, 0.122) }
}

/// Custom-drawn widgets register here so a theme switch redraws them.
pub fn register_drawing(area: &gtk::DrawingArea) {
    DRAWINGS.with(|d| d.borrow_mut().push(area.downgrade()));
}

fn palette_css(p: &Palette) -> String {
    let accent = ACCENT.with(|a| a.borrow().clone());
    let accent = if accent.is_empty() { p.accent.to_string() } else { accent };
    format!(
        "@define-color mango_text {};\n@define-color mango_secondary {};\n@define-color mango_bar_bg {};\n@define-color mango_bar_line {};\n\
         @define-color mango_popup_bg {};\n@define-color mango_popup_border {};\n@define-color mango_separator {};\n\
         @define-color mango_hover {};\n@define-color mango_pressed {};\n@define-color mango_window {};\n@define-color mango_card {};\n\
         @define-color mango_sidebar {};\n@define-color mango_field {};\n@define-color mango_tile {};\n@define-color mango_glass {};\n\
         @define-color mango_slider_track {};\n@define-color mango_slider_fill {};\n@define-color mango_dock_top {};\n\
         @define-color mango_dock_bottom {};\n@define-color mango_dock_border {};\n@define-color mango_tooltip {};\n\
         @define-color mango_dim {};\n@define-color mango_accent {};\n",
        p.text, p.secondary, p.bar_bg, p.bar_line, p.popup_bg, p.popup_border, p.separator, p.hover, p.pressed, p.window,
        p.card, p.sidebar, p.field, p.tile, p.glass, p.slider_track, p.slider_fill, p.dock_top, p.dock_bottom, p.dock_border,
        p.tooltip, p.dim, accent
    )
}

/// Styles every Mango OS program shares, written against the named colours.
fn base_css() -> String {
    format!(
        "
.glyph {{ font-family: 'FluentSystemIcons-Regular'; font-weight: normal; color: @mango_text; text-shadow: 0 0 0.6px @mango_text; }}
.g14 {{ font-size: 14px; }} .g15 {{ font-size: 15px; }} .g16 {{ font-size: 16px; }} .g17 {{ font-size: 17px; }}
.g18 {{ font-size: 18px; }} .g19 {{ font-size: 19px; }} .g20 {{ font-size: 20px; }} .g22 {{ font-size: 22px; }}

window.mango-overlay {{ background: transparent; }}
window.mango-overlay.dim {{ background: @mango_dim; }}

.mango-popup {{
    background: @mango_popup_bg;
    color: @mango_text;
    border: 1px solid @mango_popup_border;
    border-radius: 12px;
    padding: 8px;
    box-shadow: 0 14px 44px rgba(0, 0, 0, 0.42), 0 2px 6px rgba(0, 0, 0, 0.18);
    font-family: {FONT_UI};
    font-size: 13px;
}}
/* macOS-style menu: compact rows, small radius */
.mango-popup.menu {{ border-radius: 8px; padding: 5px 5px; }}
.mango-popup.frosted {{ background: transparent; }}
.mango-popup button.menu-item {{
    background: none; border: none; box-shadow: none; outline: none;
    color: @mango_text; padding: 3px 12px 4px 6px; border-radius: 5px; min-height: 0;
}}
.mango-popup button.menu-item:hover  {{ background: @mango_accent; color: white; }}
.mango-popup button.menu-item:disabled {{ opacity: 0.4; }}
.menu-shortcut {{ opacity: 0.55; font-size: 12px; margin-left: 28px; }}
.mango-popup button.menu-item:hover .menu-shortcut {{ opacity: 0.85; }}
.mango-popup separator {{ background: @mango_separator; min-height: 1px; margin: 5px 7px; }}
.mango-popup label.info {{ padding: 2px 12px; }}
.mango-popup label.info-title {{ font-weight: 600; font-size: 14px; padding: 6px 12px 6px 12px; }}
.mango-popup label.secondary {{ color: @mango_secondary; }}
.cal-title {{ font-weight: 700; font-size: 17px; }}
.cal-weekday {{ font-size: 11px; color: @mango_secondary; padding: 2px 0; }}
button.cal-cell {{ background: none; border: none; box-shadow: none; padding: 1px 0; min-height: 0; min-width: 0; border-radius: 12px; }}
button.cal-cell:hover .cal-num {{ background: alpha(@mango_text, 0.10); }}
.cal-num {{ min-width: 30px; min-height: 30px; font-size: 13px; border-radius: 15px; }}
.cal-num.other {{ color: alpha(@mango_text, 0.35); }}
.cal-num.sel {{ background: alpha(@mango_text, 0.16); }}
.cal-num.today {{ background: @mango_accent; color: white; font-weight: bold; }}
.cal-dot {{ background: @mango_accent; border-radius: 2px; min-width: 4px; min-height: 4px; }}
button.cal-nav {{ background: none; border: none; box-shadow: none; padding: 4px 8px; min-height: 0; min-width: 0; border-radius: 8px; }}
button.cal-nav:hover {{ background: @mango_hover; }}
button.cal-link {{ background: none; border: none; box-shadow: none; padding: 4px 8px; min-height: 0; min-width: 0; border-radius: 8px; font-size: 12.5px; font-weight: 600; color: @mango_text; }}
button.cal-link:hover {{ background: @mango_hover; }}
button.cal-accent {{ background: @mango_accent; color: white; border: none; box-shadow: none; padding: 6px 14px; min-height: 0; border-radius: 8px; font-weight: 600; }}
button.cal-accent:hover {{ background: alpha(@mango_accent, 0.85); }}
.cal-list-title {{ font-size: 12px; font-weight: 600; color: @mango_secondary; letter-spacing: 0.5px; }}
.cal-day-head {{ font-size: 12.5px; font-weight: 600; }}
.cal-bar {{ background: @mango_accent; border-radius: 2px; }}
.cal-ev-title {{ font-size: 13px; font-weight: 600; }}
.cal-ev-time {{ font-size: 11.5px; color: @mango_secondary; }}
.cal-ev-place {{ font-size: 11.5px; color: alpha(@mango_text, 0.5); }}
.cal-foot {{ font-size: 11.5px; color: alpha(@mango_text, 0.55); }}
.cal-field-label {{ font-size: 11px; color: @mango_secondary; margin-top: 4px; }}
entry.cal-entry {{ background: @mango_field; color: @mango_text; border: 1px solid @mango_popup_border; border-radius: 8px; min-height: 0; padding: 6px 8px; box-shadow: none; outline: none; }}
entry.cal-entry:focus-within {{ border-color: alpha(@mango_text, 0.38); }}
.clip-tabs {{ background: alpha(@mango_text, 0.10); border-radius: 9px; padding: 2px; }}
button.clip-tab {{ background: none; border: none; box-shadow: none; border-radius: 7px; padding: 4px 0; min-height: 0; font-size: 13px; color: @mango_text; }}
button.clip-tab:hover {{ background: alpha(@mango_text, 0.08); }}
button.clip-tab.active {{ background: @mango_accent; color: white; font-weight: 600; }}
button.clip-row {{ background: none; border: none; box-shadow: none; border-radius: 9px; padding: 6px 8px; min-height: 0; color: @mango_text; }}
button.clip-row.selected {{ background: @mango_accent; color: white; }}
.clip-title {{ font-size: 13.5px; }}
.clip-hint {{ font-size: 12px; color: @mango_secondary; margin-left: 6px; }}
button.clip-row.selected .clip-hint {{ color: rgba(255, 255, 255, 0.85); }}
button.clip-row.selected .glyph {{ color: white; text-shadow: none; }}
button.clip-row.pinned .clip-title {{ font-weight: 600; }}
button.clip-act {{ background: none; border: none; box-shadow: none; padding: 2px 5px; min-height: 0; min-width: 0; border-radius: 6px; }}
button.clip-act:hover {{ background: rgba(255, 255, 255, 0.25); }}
picture.clip-thumb {{ border-radius: 6px; background: alpha(@mango_text, 0.12); }}
.bat-percent {{ font-size: 22px; font-weight: 700; }}
.bat-sub {{ font-size: 12.5px; color: @mango_secondary; }}
.bat-panel {{ padding: 8px 6px 4px 6px; }}
.kv-row {{ padding: 7px 4px; font-size: 13px; }}
.kv-value {{ color: @mango_secondary; }}
.media-panel {{ padding: 8px 6px 4px 6px; }}
picture.media-art {{ background: alpha(@mango_text, 0.14); border-radius: 8px; }}
.media-title {{ font-size: 14px; font-weight: 700; }}
.media-artist {{ font-size: 12px; color: @mango_secondary; }}
.media-time {{ font-size: 11px; color: @mango_secondary; }}
scale.mango-seek {{ min-height: 6px; margin: 0; padding: 0; }}
scale.mango-seek trough {{ min-height: 4px; border-radius: 2px; background: alpha(@mango_text, 0.2); border: none; margin: 0; padding: 0; }}
scale.mango-seek highlight {{ min-height: 4px; border-radius: 2px; background: alpha(@mango_text, 0.72); border: none; }}
scale.mango-seek slider {{ min-width: 10px; min-height: 10px; margin: -3px 0; border-radius: 5px; background: @mango_text; border: none; box-shadow: none; opacity: 0.0; }}
scale.mango-seek:hover slider {{ opacity: 1.0; }}
button.media-play {{ background: alpha(@mango_text, 0.14); border: none; box-shadow: none; padding: 0; min-width: 38px; min-height: 38px; border-radius: 19px; }}
button.media-play:hover {{ background: alpha(@mango_text, 0.22); }}
button.media-skip {{ background: none; border: none; box-shadow: none; padding: 5px; min-height: 0; min-width: 0; border-radius: 22px; opacity: 0.55; }}
button.media-skip:hover {{ background: @mango_hover; opacity: 1.0; }}
.cc-empty {{ color: @mango_secondary; font-size: 12px; }}

/* A panel made of separate floating cards (Control Center): no outer container. */
.mango-flow {{ background: none; border: none; box-shadow: none; padding: 0; }}
.mango-flow .cc-card {{
    background: @mango_glass;
    border: 1px solid @mango_popup_border;
    border-radius: 26px;
    padding: 10px 14px;
    box-shadow: 0 6px 22px rgba(0, 0, 0, 0.28), 0 1px 3px rgba(0, 0, 0, 0.18);
}}
.mango-flow .cc-card.cc-tile {{ border-radius: 24px; padding: 10px 2px; }}
.mango-flow .cc-pill {{
    background: @mango_glass;
    color: @mango_text;
    border: 1px solid @mango_popup_border;
    border-radius: 20px;
    padding: 5px 20px;
    min-height: 0;
    box-shadow: 0 6px 22px rgba(0, 0, 0, 0.28), 0 1px 3px rgba(0, 0, 0, 0.18);
    font-weight: 500;
}}
.mango-flow .cc-pill:hover {{ background: alpha(@mango_glass, 1.0); border-color: alpha(@mango_text, 0.3); }}

.notif-group {{ font-size: 12px; font-weight: 600; color: @mango_secondary; padding: 3px 4px 0 4px; }}
.notif-card {{ background: @mango_tile; border-radius: 14px; padding: 9px 11px; }}
button.notif-clear {{ min-height: 0; padding: 4px 12px; border-radius: 12px; border: none; box-shadow: none; background: @mango_tile; color: @mango_text; font-size: 12px; }}
button.notif-clear:hover {{ background: @mango_hover; }}
button.notif-close {{ min-height: 18px; min-width: 18px; padding: 0; border-radius: 10px; border: 1px solid alpha(@mango_text, 0.2); box-shadow: 0 1px 4px rgba(0, 0, 0, 0.3); background: @mango_popup_bg; color: @mango_text; -gtk-icon-size: 11px; }}

/* The Control Center itself is compact, with the Windows one's sizes. */
.cc-center .cc-card {{ border-radius: 18px; padding: 8px 10px; }}
.cc-center .cc-card.cc-tile {{ border-radius: 16px; padding: 8px 1px; }}
.cc-center .cc-title {{ font-size: 12px; }}
.cc-center .cc-sub {{ font-size: 11px; }}
.cc-center .cc-tile-title {{ font-size: 10.5px; }}
.cc-center button.cc-transport {{ padding: 5px 6px; }}

/* Control Center style cards */
.cc-card {{ background: @mango_tile; border-radius: 20px; padding: 8px 12px; }}
.cc-title {{ font-weight: 600; font-size: 13px; }}
.cc-tile {{ padding: 8px 2px; border-radius: 18px; }}
.cc-art {{ background: alpha(@mango_text, 0.18); border-radius: 10px; min-width: 40px; min-height: 40px; }}
button.cc-round {{ background: alpha(@mango_text, 0.24); border: none; box-shadow: none; padding: 0; min-width: 30px; min-height: 30px; border-radius: 15px; }}
button.cc-round:hover {{ background: alpha(@mango_text, 0.34); }}
.cc-tile-title {{ font-weight: 600; font-size: 11.5px; }}
.cc-sub {{ font-size: 12px; color: @mango_secondary; }}
.cc-circle {{ background: alpha(@mango_text, 0.16); border-radius: 15px; min-width: 30px; min-height: 30px; }}
.cc-circle.on {{ background: @mango_accent; }}
.cc-circle.on .glyph {{ color: white; }}
button.cc-button {{ background: none; border: none; box-shadow: none; padding: 0; min-height: 0; min-width: 0; border-radius: 12px; }}
button.cc-button:hover {{ background: @mango_hover; }}
button.cc-transport {{ background: none; border: none; box-shadow: none; padding: 5px 9px; min-height: 0; min-width: 0; border-radius: 9px; }}
button.cc-transport:hover {{ background: @mango_hover; }}
scale.mango-scale {{ min-height: 26px; margin: 0; padding: 0; }}
scale.mango-scale trough {{ margin: 0; padding: 0; min-height: 26px; border-radius: 13px; background: @mango_slider_track; border: none; }}
scale.mango-scale highlight {{ background: @mango_slider_fill; border-radius: 13px; border: none; min-height: 26px; box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.07); }}
/* the slider's own icon sits on the light fill, so it is always dark */
.pill-glyph {{ color: #3A3A3C; text-shadow: none; }}
.section-title {{ font-weight: 600; font-size: 14px; padding: 6px 8px 4px 8px; }}
.app-row-name {{ font-size: 13px; }}
scale.mango-scale slider {{ min-width: 26px; min-height: 26px; margin: 0; border-radius: 13px; background: white; border: none; box-shadow: 0 1px 3px rgba(0, 0, 0, 0.30); }}
scale.mango-scale:disabled {{ opacity: 0.45; }}
.mango-search {{ background: @mango_field; color: @mango_text; border: 1px solid @mango_popup_border; border-radius: 9px; min-height: 0; padding: 7px 10px; outline: none; box-shadow: none; }}
.mango-search:focus-within {{ border-color: alpha(@mango_text, 0.38); outline: none; box-shadow: none; }}
.mango-search text {{ color: @mango_text; }}
.clip-row {{ border-radius: 8px; padding: 7px 10px; }}
.clip-row:hover {{ background: @mango_hover; }}
.clip-row.selected {{ background: @mango_accent; color: white; }}
.clip-row.selected .cc-sub {{ color: rgba(255, 255, 255, 0.8); }}
"
    )
}

fn apply_theme_css() {
    let Some(display) = gdk::Display::default() else { return };
    PROVIDER.with(|slot| {
        if let Some(old) = slot.borrow_mut().take() {
            gtk::style_context_remove_provider_for_display(&display, &old);
        }
        let palette = if is_dark() { &DARK } else { &LIGHT };
        let css = EXTRA_CSS.with(|e| format!("{}{}{}", palette_css(palette), base_css(), e.borrow()));
        let provider = gtk::CssProvider::new();
        provider.load_from_string(&css);
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        *slot.borrow_mut() = Some(provider);
    });
    if let Some(settings) = gtk::Settings::default() {
        // Window frames (title bars) and built-in widgets follow the theme.
        settings.set_gtk_application_prefer_dark_theme(is_dark());
    }
    DRAWINGS.with(|d| {
        d.borrow_mut().retain(|w| w.upgrade().is_some());
        for area in d.borrow().iter().filter_map(|w| w.upgrade()) {
            area.queue_draw();
        }
    });
}

/// Loads the shared styles plus the calling program's own CSS (written with `@mango_*` colours).
pub fn install_css(extra: &str) {
    EXTRA_CSS.with(|e| *e.borrow_mut() = extra.to_string());
    apply_theme_css();
    start_translation();
}

/// Uses the icon theme chosen in System Settings (empty keeps whatever the program picked).
pub fn apply_icon_theme(name: &str) {
    if name.is_empty() {
        return;
    }
    if let Some(settings) = gtk::Settings::default() {
        if settings.gtk_icon_theme_name().as_deref() != Some(name) {
            settings.set_gtk_icon_theme_name(Some(name));
        }
    }
}

thread_local! {
    static ACCENT: RefCell<String> = const { RefCell::new(String::new()) };
    static FROSTED: Cell<bool> = const { Cell::new(true) };
}

/// Switches the accent colour (a name from `mango_core::ACCENTS`) now. Does nothing if it is already in effect.
pub fn set_accent(name: &str) {
    let hex = mango_core::accent_hex(name).to_string();
    if ACCENT.with(|a| a.replace(hex.clone())) != hex {
        apply_theme_css();
    }
}

/// Switches the theme now. Does nothing if it is already in effect.
pub fn set_dark(dark: bool) {
    if IS_DARK.with(|d| d.replace(dark)) != dark {
        apply_theme_css();
    }
}

thread_local! {
    static APP_ICONS: RefCell<Option<std::collections::BTreeMap<String, std::path::PathBuf>>> = const { RefCell::new(None) };
}

/// The icon to show for an app: the picture the person chose for it (Choose Icon, macOSicons), else its own.
pub fn app_icon(info: &gio::AppInfo) -> Option<gio::Icon> {
    let id = info.id()?;
    let chosen = APP_ICONS.with(|m| m.borrow_mut().get_or_insert_with(|| mango_core::Config::load().app_icons).get(id.as_str()).cloned());
    match chosen.filter(|p| p.is_file()) {
        Some(path) => Some(gio::FileIcon::new(&gio::File::for_path(path)).upcast()),
        None => info.icon(),
    }
}

/// Saves (or, with `None`, forgets) the picture chosen for one app. Every program follows through the config file.
pub fn set_app_icon(id: &str, file: Option<&std::path::Path>) {
    let mut config = mango_core::Config::load();
    match file {
        Some(f) => {
            config.app_icons.insert(id.to_string(), f.to_path_buf());
        }
        None => {
            config.app_icons.remove(id);
        }
    }
    let _ = config.save();
}

/// The right-click menu for an app icon (Dock, All Apps): choose a picture, search macOSicons, or go back to the app's own icon.
pub fn app_icon_menu(app: &gtk::Application, id: &str, name: &str, extra: Vec<(String, Box<dyn Fn()>)>) {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.add_css_class("menu");
    let window: Rc<RefCell<Option<gtk::ApplicationWindow>>> = Rc::new(RefCell::new(None));
    let close = {
        let window = window.clone();
        move || {
            if let Some(w) = window.borrow().as_ref() {
                w.close();
            }
        }
    };
    let add = |text: &str, run: Box<dyn Fn()>| {
        let close = close.clone();
        content.append(&menu_item(text, move || {
            close();
            run();
        }));
    };
    for (text, run) in extra {
        add(&text, run);
    }
    let (id1, id2, id3) = (id.to_string(), id.to_string(), id.to_string());
    let name_s = name.to_string();
    add("Choose Icon\u{2026}", Box::new(move || mango_core::spawn_sibling_with("mango-system", &["pickicon", &id1])));
    add("macOS Icon\u{2026}", Box::new(move || mango_core::spawn_sibling_with("mango-system", &["macicon", &id2])));
    let has = mango_core::Config::load().app_icons.contains_key(id);
    if has {
        add(&format!("Use {name_s}'s Own Icon"), Box::new(move || set_app_icon(&id3, None)));
    }
    let popup = show_popup(app, "mango-appicon", &content, gtk::Align::Center, gtk::Align::End, (0, 0, 110, 0));
    *window.borrow_mut() = Some(popup);
}

// The wallpaper last seen, to notice a change.
thread_local! {
    static LAST_WALLPAPER: RefCell<Option<(Option<std::path::PathBuf>, Option<std::time::SystemTime>)>> = const { RefCell::new(None) };
}

/// A new wallpaper (or the same file replaced) makes every frosted surface blur the new picture.
fn refresh_frost_if_wallpaper_changed(config: &mango_core::Config) {
    let now = (
        config.wallpaper.clone(),
        config.wallpaper.as_ref().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok()),
    );
    let changed = LAST_WALLPAPER.with(|l| {
        let mut last = l.borrow_mut();
        let changed = last.as_ref().is_some_and(|old| *old != now);
        *last = Some(now);
        changed
    });
    if changed {
        FROST_SOURCE.with(|f| *f.borrow_mut() = None);
        DRAWINGS.with(|d| {
            for area in d.borrow().iter().filter_map(|w| w.upgrade()) {
                area.queue_draw();
            }
        });
    }
}

/// Calls `on_change` with the current config now, and again every time the config file changes
/// (Settings saves it), so every program follows the user's choices live. The theme is applied
/// first, so `on_change` already sees the right colours.
pub fn watch_config(on_change: impl Fn(mango_core::Config) + 'static) {
    let load_and_notify = move |on_change: &dyn Fn(mango_core::Config)| {
        let config = mango_core::Config::load();
        if FROSTED.with(|f| f.replace(config.frosted_glass)) != config.frosted_glass {
            DRAWINGS.with(|d| {
                for area in d.borrow().iter().filter_map(|w| w.upgrade()) {
                    area.queue_draw();
                }
            });
        }
        ACCENT.with(|a| {
            let hex = mango_core::accent_hex(&config.accent).to_string();
            if *a.borrow() != hex {
                *a.borrow_mut() = hex;
                // set_dark below redraws when the theme changes; otherwise do it here
                if is_dark() == config.theme.is_dark() {
                    apply_theme_css();
                }
            }
        });
        set_dark(config.theme.is_dark());
        apply_icon_theme(&config.icon_theme);
        mango_core::loc::set(&config.language);
        refresh_frost_if_wallpaper_changed(&config);
        APP_ICONS.with(|m| *m.borrow_mut() = Some(config.app_icons.clone()));
        on_change(config);
    };
    load_and_notify(&on_change);

    let path = mango_core::Config::path();
    let Some(dir) = path.parent() else { return };
    let _ = std::fs::create_dir_all(dir);
    let name = path.file_name().map(|n| n.to_os_string());

    let monitor = match gio::File::for_path(dir).monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, None::<&gio::Cancellable>) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("mango: cannot watch {}: {e}", dir.display());
            return;
        }
    };
    monitor.connect_changed(move |_, file, other, event| {
        use gio::FileMonitorEvent::{ChangesDoneHint, Created, Deleted, MovedIn, Renamed};
        let touched = |f: &gio::File| f.basename().map(|b| Some(b.into_os_string()) == name).unwrap_or(false);
        let relevant = matches!(event, ChangesDoneHint | Created | Deleted | MovedIn | Renamed) && (touched(file) || other.is_some_and(touched));
        if relevant {
            load_and_notify(&on_change);
        }
    });
    // The watch lives as long as the program.
    std::mem::forget(monitor);
}

// ---- widgets ---------------------------------------------------------------------------------

/// A glyph from the Fluent System Icons font, `size` px.
pub fn glyph(ch: char, size: u32) -> gtk::Label {
    let label = gtk::Label::new(Some(&ch.to_string()));
    label.set_css_classes(&["glyph", &format!("g{size}")]);
    label
}

/// The Mango OS mark: a mango with its stem and leaf, drawn in the theme's text colour.
/// Keep in step with MangoLogo.cs in the Windows edition.
pub fn mango_logo(width: i32, height: i32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().content_width(width).content_height(height).build();
    area.set_halign(gtk::Align::Center);
    area.set_valign(gtk::Align::Center);
    area.set_draw_func(move |_, cr, w, h| {
        // Uniform scale, centred, so the mango never stretches with its widget.
        let s = w.min(h) as f64 / 16.0;
        cr.translate((w as f64 - 16.0 * s) / 2.0, (h as f64 - 16.0 * s) / 2.0);
        cr.scale(s, s);
        let rgb = text_rgb();
        cr.set_source_rgb(rgb.0, rgb.1, rgb.2);

        // The body, then the leaf, then the stem, on a 120-unit grid fitted to the 16x16 box.
        cr.translate(8.0, 8.0);
        cr.scale(16.0 / 107.0, 16.0 / 107.0);
        cr.translate(-53.5, -61.5);
        cr.move_to(47.0, 31.0);
        cr.curve_to(66.0, 31.0, 84.0, 45.0, 85.0, 66.0);
        cr.curve_to(86.0, 90.0, 66.0, 111.0, 37.0, 113.0);
        cr.curve_to(22.0, 114.0, 11.0, 109.0, 11.0, 98.0);
        cr.curve_to(11.0, 89.0, 23.0, 81.0, 22.0, 71.0);
        cr.curve_to(21.0, 63.0, 15.0, 61.0, 16.0, 53.0);
        cr.curve_to(18.0, 39.0, 32.0, 31.0, 47.0, 31.0);
        cr.close_path();
        let _ = cr.fill();
        cr.move_to(53.0, 27.0);
        cr.curve_to(56.0, 10.0, 72.0, 1.0, 96.0, 13.0);
        cr.curve_to(89.0, 30.0, 71.0, 33.0, 53.0, 27.0);
        cr.close_path();
        let _ = cr.fill();
        cr.set_line_width(5.5);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.move_to(47.5, 33.0);
        cr.curve_to(48.0, 24.0, 46.5, 17.0, 44.0, 12.0);
        let _ = cr.stroke();
    });
    register_drawing(&area);
    area
}

pub type IconWidget = (gtk::Widget, Box<dyn Fn(i32)>);

/// An app's own icon at exactly `size` px, with nothing drawn behind it (All Apps, like Launchpad).
pub fn plain_icon(icon: Option<gio::Icon>, fallback: &str, size: i32) -> gtk::Image {
    let image = gtk::Image::new();
    match icon {
        Some(icon) => image.set_from_gicon(&icon),
        None => image.set_icon_name(Some(fallback)),
    }
    image.set_pixel_size(size);
    image
}

/// An app's own icon for the Dock, with nothing behind it. It is looked up once at the biggest size it can
/// reach and then only scaled, so the swelling animation stays cheap. Returns the widget and a resize function.
pub fn dock_icon(icon: Option<gio::Icon>, fallback: &str, size: i32) -> IconWidget {
    let picture = gtk::Picture::new();
    picture.set_can_shrink(true);
    picture.set_content_fit(gtk::ContentFit::Contain);
    if let Some(display) = gdk::Display::default() {
        let theme = gtk::IconTheme::for_display(&display);
        let flags = gtk::IconLookupFlags::empty();
        let paintable = match &icon {
            Some(icon) => theme.lookup_by_gicon(icon, 160, 1, gtk::TextDirection::None, flags),
            None => theme.lookup_icon(fallback, &[], 160, 1, gtk::TextDirection::None, flags),
        };
        picture.set_paintable(Some(&paintable));
    }
    let resize = {
        let picture = picture.clone();
        move |s: i32| picture.set_size_request(s, s)
    };
    resize(size);
    (picture.upcast(), Box::new(resize))
}

/// An app icon on the Big Sur style tile the Windows Dock draws: a rounded square (90 % of the
/// slot, 22.5 % corner radius) with a vertical gradient and a faint edge, icon at 68 %.
/// Returns the widget and a function that resizes it to a square of the given pixel size.
pub fn tile_icon(icon: Option<gio::Icon>, fallback: &str, size: i32) -> IconWidget {
    let overlay = gtk::Overlay::new();
    let area = gtk::DrawingArea::new();
    area.set_draw_func(|_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        let tile = w.min(h) * 0.9;
        let (x, y, r) = ((w - tile) / 2.0, (h - tile) / 2.0, tile * 0.225);
        use std::f64::consts::{FRAC_PI_2, PI};
        cr.new_sub_path();
        cr.arc(x + tile - r, y + r, r, -FRAC_PI_2, 0.0);
        cr.arc(x + tile - r, y + tile - r, r, 0.0, FRAC_PI_2);
        cr.arc(x + r, y + tile - r, r, FRAC_PI_2, PI);
        cr.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
        cr.close_path();
        let gradient = cairo::LinearGradient::new(0.0, y, 0.0, y + tile);
        let c = |v: u32| v as f64 / 255.0;
        if is_dark() {
            gradient.add_color_stop_rgb(0.0, c(0x3E), c(0x3F), c(0x46));
            gradient.add_color_stop_rgb(1.0, c(0x1E), c(0x1F), c(0x24));
        } else {
            gradient.add_color_stop_rgb(0.0, 1.0, 1.0, 1.0);
            gradient.add_color_stop_rgb(1.0, c(0xDD), c(0xDF), c(0xE6));
        }
        let _ = cr.set_source(&gradient);
        let _ = cr.fill_preserve();
        if is_dark() {
            cr.set_source_rgba(1.0, 1.0, 1.0, 40.0 / 255.0);
        } else {
            cr.set_source_rgba(0.0, 0.0, 0.0, 60.0 / 255.0);
        }
        cr.set_line_width((w / 128.0).max(1.0));
        let _ = cr.stroke();
    });
    register_drawing(&area);
    overlay.set_child(Some(&area));

    // The icon is looked up once, at the biggest size it can get, and then only scaled. Asking the theme for a
    // new size on every animation frame (which re-draws the SVG each time) made the Dock lag.
    let image = gtk::Picture::new();
    image.set_halign(gtk::Align::Center);
    image.set_valign(gtk::Align::Center);
    image.set_can_shrink(true);
    image.set_content_fit(gtk::ContentFit::Contain);
    if let Some(display) = gdk::Display::default() {
        let theme = gtk::IconTheme::for_display(&display);
        let flags = gtk::IconLookupFlags::empty();
        let paintable = match &icon {
            Some(icon) => theme.lookup_by_gicon(icon, 112, 1, gtk::TextDirection::None, flags),
            None => theme.lookup_icon(fallback, &[], 112, 1, gtk::TextDirection::None, flags),
        };
        image.set_paintable(Some(&paintable));
    }
    overlay.add_overlay(&image);

    let resize = {
        let overlay = overlay.clone();
        let image = image.clone();
        move |s: i32| {
            overlay.set_size_request(s, s);
            let inner = ((s as f64) * 0.9 * 0.68).round() as i32;
            image.set_size_request(inner, inner);
        }
    };
    resize(size);
    (overlay.upcast(), Box::new(resize))
}

/// A window covering the whole screen on the overlay layer, taking the keyboard exclusively.
/// `dim` darkens the screen behind it (launcher); otherwise it is invisible (menus).
pub fn fullscreen_overlay(app: &gtk::Application, namespace: &str, dim: bool) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::new(app);
    window.add_css_class("mango-overlay");
    if dim {
        window.add_css_class("dim");
    }
    window.init_layer_shell();
    window.set_namespace(Some(namespace));
    window.set_layer(Layer::Overlay);
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        window.set_anchor(edge, true);
    }
    window.set_exclusive_zone(-1);
    window.set_keyboard_mode(KeyboardMode::Exclusive);

    // Escape closes it.
    let keys = gtk::EventControllerKey::new();
    {
        let window = window.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                window.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(keys);
    window
}

/// Shows `content` as a popup panel (menu, calendar, ...) positioned with `halign`/`valign`
/// and a margin from the screen edges. Clicking anywhere outside it, or pressing Escape, closes it.
/// Returns the window so the panel can close itself.
pub fn show_popup(
    app: &gtk::Application,
    namespace: &str,
    content: &impl IsA<gtk::Widget>,
    halign: gtk::Align,
    valign: gtk::Align,
    margin: (i32, i32, i32, i32), // top, right, bottom, left
) -> gtk::ApplicationWindow {
    let window = popup_window(app, namespace, content, halign, valign, margin);
    window.present();
    window
}

/// [`show_popup`] without showing it yet, for a program that keeps its panel ready.
pub fn popup_window(
    app: &gtk::Application,
    namespace: &str,
    content: &impl IsA<gtk::Widget>,
    halign: gtk::Align,
    valign: gtk::Align,
    margin: (i32, i32, i32, i32), // top, right, bottom, left
) -> gtk::ApplicationWindow {
    // Only one panel is open at a time: opening another closes the previous one.
    if let Some(previous) = OPEN_POPUP.with(|p| p.borrow_mut().take()) {
        previous.close();
    }
    // A popup opened later may follow a wallpaper change: read it again.
    FROST_SOURCE.with(|f| *f.borrow_mut() = None);
    let window = fullscreen_overlay(app, namespace, false);
    OPEN_POPUP.with(|p| *p.borrow_mut() = Some(window.clone()));
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    if !content.has_css_class("mango-flow") {
        content.add_css_class("mango-popup");
    }
    if content.has_css_class("mango-flow") {
        content.set_halign(halign);
        content.set_valign(valign);
        content.set_margin_top(margin.0);
        content.set_margin_end(margin.1);
        content.set_margin_bottom(margin.2);
        content.set_margin_start(margin.3);
        root.append(content);
    } else {
        // Frosted glass under the content; the holder is what is placed on the screen.
        content.add_css_class("frosted");
        let radius = if content.has_css_class("menu") { 8.0 } else { 12.0 };
        let holder = gtk::Overlay::new();
        holder.set_child(Some(&frost_area(radius)));
        holder.add_overlay(content);
        holder.set_measure_overlay(content, true);
        holder.set_halign(halign);
        holder.set_valign(valign);
        holder.set_margin_top(margin.0);
        holder.set_margin_end(margin.1);
        holder.set_margin_bottom(margin.2);
        holder.set_margin_start(margin.3);
        root.append(&holder);
    }

    let click = gtk::GestureClick::new();
    click.set_button(0); // a right-click outside closes a menu too
    {
        let window = window.clone();
        let root_widget: gtk::Widget = root.clone().upcast();
        click.connect_pressed(move |_, _, x, y| {
            if root_widget.pick(x, y, gtk::PickFlags::DEFAULT).is_some_and(|w| w == root_widget) {
                window.close();
            }
        });
    }
    root.add_controller(click);
    window.set_child(Some(&root));
    window
}


// ---- frosted glass ------------------------------------------------------------------------------
//
// The popups of the Windows build are acrylic: your wallpaper, blurred, under a tint of the theme. There is no
// blur in the compositor, so each popup paints the part of a blurred copy of the wallpaper that lies behind it.

thread_local! {
    static FROST_SOURCE: RefCell<Option<Option<gtk::gdk_pixbuf::Pixbuf>>> = const { RefCell::new(None) };
}

/// The wallpaper as a tiny picture (scaling it back up smoothly is the blur). None means the built-in gradient.
fn frost_source() -> Option<gtk::gdk_pixbuf::Pixbuf> {
    FROST_SOURCE.with(|s| {
        s.borrow_mut()
            .get_or_insert_with(|| {
                let path = mango_core::Config::load().wallpaper.filter(|p| p.is_file())?;
                let small = small_picture(&path, 192)?;
                Some(box_blur(&small, 7, 3))
            })
            .clone()
    })
}

/// A small copy of a large picture, at most `size` pixels each way. Decoding a 6K wallpaper takes around half a second and
/// every program that draws glass needs one, so the copy is kept in the cache folder and only the first has to make it.
pub fn small_picture(path: &std::path::Path, size: i32) -> Option<gtk::gdk_pixbuf::Pixbuf> {
    use gtk::gdk_pixbuf::Pixbuf;
    let kept = small_picture_cache(path, size, &glib::user_cache_dir().join("mango"));
    if let Some(found) = kept.as_ref().and_then(|k| Pixbuf::from_file(k).ok()) {
        return Some(found);
    }
    let small = Pixbuf::from_file_at_scale(path, size, size, true).ok()?;
    if let Some(kept) = kept {
        // Written aside and renamed, so another program never reads half a file.
        let part = kept.with_extension(format!("part{}", std::process::id()));
        if kept.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && small.savev(&part, "png", &[]).is_ok() {
            let _ = std::fs::rename(&part, &kept);
        }
    }
    Some(small)
}

/// Where the small copy of `path` is kept. The name changes with the file's size and date, so a replaced picture gets a new copy.
fn small_picture_cache(path: &std::path::Path, size: i32, cache: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::hash::{Hash, Hasher};
    let meta = std::fs::metadata(path).ok()?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    (path, meta.len(), meta.modified().ok()).hash(&mut hash);
    Some(cache.join(format!("small-{:016x}-{size}.png", hash.finish())))
}

/// A smooth blur (repeated box blur) of a small picture, so that stretching it to the screen shows no blocks or streaks.
fn box_blur(src: &gtk::gdk_pixbuf::Pixbuf, radius: usize, passes: usize) -> gtk::gdk_pixbuf::Pixbuf {
    let (w, h) = (src.width() as usize, src.height() as usize);
    let (n, stride) = (src.n_channels() as usize, src.rowstride() as usize);
    let ch = n.min(3);
    // Work on plain floats-in-bytes: one row-major buffer of w*h*3.
    let mut a = vec![0f32; w * h * 3];
    let bytes = src.read_pixel_bytes();
    for y in 0..h {
        for x in 0..w {
            for c in 0..3 {
                a[(y * w + x) * 3 + c] = bytes[y * stride + x * n + c.min(ch - 1)] as f32;
            }
        }
    }
    let mut b = a.clone();
    for _ in 0..passes {
        // Horizontal, edges clamped.
        for y in 0..h {
            for c in 0..3 {
                for x in 0..w {
                    let mut sum = 0.0;
                    for k in -(radius as isize)..=(radius as isize) {
                        let xx = (x as isize + k).clamp(0, w as isize - 1) as usize;
                        sum += a[(y * w + xx) * 3 + c];
                    }
                    b[(y * w + x) * 3 + c] = sum / (2 * radius + 1) as f32;
                }
            }
        }
        // Vertical.
        for x in 0..w {
            for c in 0..3 {
                for y in 0..h {
                    let mut sum = 0.0;
                    for k in -(radius as isize)..=(radius as isize) {
                        let yy = (y as isize + k).clamp(0, h as isize - 1) as usize;
                        sum += b[(yy * w + x) * 3 + c];
                    }
                    a[(y * w + x) * 3 + c] = sum / (2 * radius + 1) as f32;
                }
            }
        }
    }
    let out = gtk::gdk_pixbuf::Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, w as i32, h as i32).expect("pixbuf");
    let ostride = out.rowstride() as usize;
    let pixels: Vec<u8> = {
        let mut v = vec![0u8; ostride * h];
        for y in 0..h {
            for x in 0..w {
                for c in 0..3 {
                    v[y * ostride + x * 3 + c] = a[(y * w + x) * 3 + c].round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        v
    };
    gtk::gdk_pixbuf::Pixbuf::from_bytes(&gtk::glib::Bytes::from_owned(pixels), gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, w as i32, h as i32, ostride as i32)
}

/// Paints the blurred wallpaper over the whole screen (`sw` x `sh`), as the wallpaper program lays it out.
pub fn paint_blurred_wallpaper(cr: &cairo::Context, sw: f64, sh: f64) {
    match frost_source() {
        Some(pixbuf) => {
            let (pw, ph) = (pixbuf.width() as f64, pixbuf.height() as f64);
            let scale = (sw / pw).max(sh / ph);
            let _ = cr.save();
            cr.translate((sw - pw * scale) / 2.0, (sh - ph * scale) / 2.0);
            cr.scale(scale, scale);
            cr.set_source_pixbuf(&pixbuf, 0.0, 0.0);
            let source = cr.source();
            source.set_filter(cairo::Filter::Bilinear);
            source.set_extend(cairo::Extend::Pad);
            let _ = cr.paint();
            let _ = cr.restore();
        }
        None => {
            // The built-in wallpaper: a 165 degree gradient, laid out as CSS does.
            let (dx, dy) = (165f64.to_radians().sin(), -165f64.to_radians().cos());
            let len = sw * dx.abs() + sh * dy.abs();
            let (cx, cy) = (sw / 2.0, sh / 2.0);
            let g = cairo::LinearGradient::new(cx - dx * len / 2.0, cy - dy * len / 2.0, cx + dx * len / 2.0, cy + dy * len / 2.0);
            for (at, (r, gr, b)) in [(0.0, (0x1b, 0x2a, 0x4e)), (0.32, (0x2f, 0x4f, 0x86)), (0.62, (0x8a, 0x5a, 0x8c)), (0.85, (0xe0, 0x87, 0x5f)), (1.0, (0xf4, 0xc2, 0x7a))] {
                g.add_color_stop_rgb(at, r as f64 / 255.0, gr as f64 / 255.0, b as f64 / 255.0);
            }
            let _ = cr.set_source(&g);
            let _ = cr.paint();
        }
    }
}

/// A rounded-rectangle drawing area that shows the blurred wallpaper behind it, under the theme's tint.
pub fn frost_area(radius: f64) -> gtk::DrawingArea {
    frost_with(radius, 0.60, 0.64, 0.5)
}

/// For ordinary windows (System Settings, About This PC, the welcome tour): the same glass, a little denser in the light
/// theme so that dark text reads easily.
pub fn frost_window(radius: f64) -> gtk::DrawingArea {
    frost_with(radius, 0.50, 0.62, 0.5)
}

/// For All Apps: the whole screen as blurred wallpaper, opaque enough to hide the menu bar behind it.
pub fn frost_launchpad() -> gtk::DrawingArea {
    frost_with(0.0, 0.50, 0.46, 0.5)
}

/// For things that pop out of the Dock: glass for a surface pinned to the bottom edge of the screen.
pub fn frost_bottom(radius: f64) -> gtk::DrawingArea {
    frost_with(radius, 0.60, 0.64, 1.0)
}

/// The Dock's plate: more see-through than other glass, with a corner radius that follows Settings.
pub fn frost_dock(radius: Rc<Cell<f64>>) -> gtk::DrawingArea {
    frost_live(radius, 0.42, 0.36, 0.5, 1.0)
}

/// For banners in the top right corner of the screen.
pub fn frost_top_right(radius: f64) -> gtk::DrawingArea {
    frost_at(radius, 0.70, 0.74, 1.0, 0.0)
}

/// For the menu bar: glass along the top edge of the screen.
pub fn frost_bar() -> gtk::DrawingArea {
    frost_with(0.0, 0.58, 0.66, 0.0)
}

/// `dark` and `light` are how much tint covers the blurred wallpaper (more tint, less see-through).
/// `anchor` is where the surface sits on the screen: 0 for the top edge (the bar), 1 for the bottom edge (the Dock), 0.5 for the middle.
fn frost_with(radius: f64, dark: f64, light: f64, anchor: f64) -> gtk::DrawingArea {
    frost_at(radius, dark, light, 0.5, anchor)
}

/// Like `frost_with`, for a surface that is also not in the middle from left to right (`anchor_x`: 0 left, 1 right).
fn frost_at(radius: f64, dark: f64, light: f64, anchor_x: f64, anchor: f64) -> gtk::DrawingArea {
    frost_live(Rc::new(Cell::new(radius)), dark, light, anchor_x, anchor)
}

fn frost_live(radius: Rc<Cell<f64>>, dark: f64, light: f64, anchor_x: f64, anchor: f64) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_hexpand(true);
    area.set_vexpand(true);
    let weak = area.downgrade();
    area.set_draw_func(move |_, cr, w, h| {
        let Some(area) = weak.upgrade() else { return };
        let Some(root) = area.root().map(|r| r.upcast::<gtk::Widget>()) else { return };
        let Some(bounds) = area.compute_bounds(&root) else { return };
        let (w, h) = (w as f64, h as f64);
        let radius = radius.get().min(h / 2.0).min(w / 2.0);
        use std::f64::consts::{FRAC_PI_2, PI};
        cr.new_sub_path();
        cr.arc(w - radius, radius, radius, -FRAC_PI_2, 0.0);
        cr.arc(w - radius, h - radius, radius, 0.0, FRAC_PI_2);
        cr.arc(radius, h - radius, radius, FRAC_PI_2, PI);
        cr.arc(radius, radius, radius, PI, 3.0 * FRAC_PI_2);
        cr.close_path();
        cr.clip();
        // Frosted glass off: a plain, nearly solid colour instead of the blurred wallpaper.
        if !FROSTED.with(Cell::get) {
            let (r, g, b) = if is_dark() { (0.11, 0.11, 0.135) } else { (0.97, 0.97, 0.98) };
            cr.set_source_rgba(r, g, b, if is_dark() { 0.94 } else { 0.95 });
            let _ = cr.paint();
            return;
        }
        // The wallpaper as it is on the whole screen, shifted so this area shows the part behind it.
        let _ = cr.save();
        // A full-screen window shows exactly what is behind it; a smaller one is taken to sit in the middle of the screen.
        let (sw, sh) = gdk::Display::default()
            .and_then(|d| d.monitors().item(0))
            .and_then(|m| m.downcast::<gdk::Monitor>().ok())
            .map(|m| (m.geometry().width() as f64, m.geometry().height() as f64))
            .unwrap_or((root.width() as f64, root.height() as f64));
        let (rw, rh) = (root.width() as f64, root.height() as f64);
        let down = (sh - rh) * anchor;
        cr.translate(-(bounds.x() as f64 + (sw - rw) * anchor_x), -(bounds.y() as f64 + down));
        paint_blurred_wallpaper(cr, sw, sh);
        let _ = cr.restore();
        let (r, g, b, a) = if is_dark() { (0.11, 0.11, 0.135, dark) } else { (0.97, 0.97, 0.98, light) };
        cr.set_source_rgba(r, g, b, a);
        let _ = cr.paint();
    });
    register_drawing(&area);
    area
}

/// A menu row for popups.
pub fn menu_item(text: &str, on_click: impl Fn() + 'static) -> gtk::Button {
    let label = gtk::Label::new(Some(text));
    label.set_halign(gtk::Align::Start);
    let button = gtk::Button::new();
    button.add_css_class("menu-item");
    button.set_focusable(false);
    button.set_child(Some(&label));
    button.connect_clicked(move |_| on_click());
    button
}

/// A row of a context menu, as in the Windows build: a narrow column for the check mark, the name, then a shortcut or a
/// detail on the right. `close` runs before the action.
pub fn menu_row(text: &str, shortcut: &str, checked: bool, close: &Rc<dyn Fn()>, action: impl Fn() + 'static) -> gtk::Button {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let gutter = gtk::Label::new(checked.then_some("\u{2713}"));
    gutter.set_xalign(0.0);
    gutter.set_width_request(18);
    line.append(&gutter);
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_hexpand(true);
    line.append(&label);
    if !shortcut.is_empty() {
        let keys = gtk::Label::new(Some(shortcut));
        keys.add_css_class("menu-shortcut");
        // Signal bars are block characters, which fill the whole line at the text's size.
        if shortcut.contains('\u{2582}') {
            keys.add_css_class("signal");
        }
        line.append(&keys);
    }
    let button = gtk::Button::new();
    button.add_css_class("menu-item");
    button.set_focusable(false);
    button.set_child(Some(&line));
    let close = close.clone();
    button.connect_clicked(move |_| {
        close();
        action();
    });
    button
}

/// The apps worth showing in All Apps, search and the Dock picker: what `should_show` allows, minus
/// the helpers and tools that are not apps people open (Foot's server and client, Qt developer tools,
/// Avahi, settings panes of other desktops, programs that need a terminal) and repeated names.
pub fn user_apps() -> Vec<gio::AppInfo> {
    let mut seen = std::collections::HashSet::new();
    let mut apps: Vec<gio::AppInfo> = gio::AppInfo::all().into_iter().filter(|a| is_real_app(a)).collect();
    apps.retain(|a| seen.insert(a.name().to_lowercase()));
    apps
}

/// Desktop entries that are plumbing, not apps, by id prefix.
const NOT_APPS: &[&str] = &[
    "foot-server", "footclient", "foot.", "avahi", "bssh", "bvnc", "qv4l2", "qvidcap", "qdbusviewer", "designer", "assistant", "linguist",
    "xfce4-about", "xfce4-settings", "thunar-bulk-rename", "thunar-settings", "org.freedesktop.", "nm-connection-editor", "xdg-desktop-portal",
    "gtk-lshw", "lstopo", "cups", "system-config-printer", "org.gtk.", "org.gnome.Settings", "mimeinfo", "uuctl", "jconsole", "jshell",
];

pub fn is_real_app(app: &gio::AppInfo) -> bool {
    if !app.should_show() {
        return false;
    }
    let id = app.id().map(|i| i.to_string().to_lowercase()).unwrap_or_default();
    if NOT_APPS.iter().any(|p| id.starts_with(p)) {
        return false;
    }
    if let Some(desktop) = app.downcast_ref::<gio::DesktopAppInfo>() {
        if desktop.boolean("Terminal") {
            return false;
        }
        let categories = desktop.categories().map(|c| c.to_string()).unwrap_or_default();
        let has = |name: &str| categories.split(';').any(|c| c == name);
        if has("DesktopSettings") || has("X-XFCE-SettingsDialog") || has("Screensaver") || (has("Qt") && has("Development")) || has("TerminalEmulator") && !id.starts_with("org.mango.") {
            return false;
        }
    }
    true
}

// ---- file pictures ----------------------------------------------------------------------------

thread_local! {
    static THUMBS: RefCell<std::collections::HashMap<(String, i32), gdk::Texture>> = RefCell::new(std::collections::HashMap::new());
}

/// A picture of an image file at `size` px, read and scaled off the main thread. None when it cannot be read.
fn load_scaled(path: &str, size: i32) -> Option<(i32, i32, usize, bool, Vec<u8>)> {
    let pixbuf = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(path, size * 2, size * 2, true).ok()?;
    let pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    Some((pixbuf.width(), pixbuf.height(), pixbuf.rowstride() as usize, pixbuf.has_alpha(), pixbuf.read_pixel_bytes().to_vec()))
}

/// What a file looks like in a grid: a real picture for images (made in the background, so a folder of big
/// photos still opens at once), the system's thumbnail if there is one (`hint`), else the icon of its type.
pub fn file_thumb(path: &str, ctype: &str, hint: Option<&str>, size: i32) -> gtk::Widget {
    // A GtkImage scales its picture to exactly `size`, however big the picture is.
    let frame = |size: i32| {
        let img = gtk::Image::new();
        img.set_pixel_size(size);
        img
    };
    if ctype.starts_with("image/") {
        let img = frame(size);
        let key = (path.to_string(), size);
        if let Some(t) = THUMBS.with(|t| t.borrow().get(&key).cloned()) {
            img.set_paintable(Some(&t));
            return img.upcast();
        }
        let (weak, path) = (img.downgrade(), path.to_string());
        glib::spawn_future_local(async move {
            let p2 = path.clone();
            let Ok(Some((w, h, stride, alpha, bytes))) = gio::spawn_blocking(move || load_scaled(&p2, size)).await else { return };
            let format = if alpha { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
            let texture: gdk::Texture = gdk::MemoryTexture::new(w, h, format, &glib::Bytes::from_owned(bytes), stride).upcast();
            THUMBS.with(|t| {
                let mut t = t.borrow_mut();
                if t.len() > 400 {
                    t.clear();
                }
                t.insert((path, size), texture.clone());
            });
            if let Some(img) = weak.upgrade() {
                img.set_paintable(Some(&texture));
            }
        });
        return img.upcast();
    }
    if let Some(hint) = hint.filter(|h| std::path::Path::new(h).is_file()) {
        let img = frame(size);
        img.set_from_file(Some(hint));
        img.set_pixel_size(size);
        return img.upcast();
    }
    let icon = if ctype.is_empty() { None } else { Some(gio::content_type_get_icon(ctype)) };
    plain_icon(icon, "text-x-generic", size).upcast()
}

/// A small menu above the Dock (for Downloads, Trash and Finder): rows that each run something.
pub fn simple_menu(app: &gtk::Application, rows: Vec<(String, Box<dyn Fn()>)>) {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.add_css_class("menu");
    let window: Rc<RefCell<Option<gtk::ApplicationWindow>>> = Rc::new(RefCell::new(None));
    for (text, run) in rows {
        let window = window.clone();
        content.append(&menu_item(&text, move || {
            if let Some(w) = window.borrow().as_ref() {
                w.close();
            }
            run();
        }));
    }
    let popup = show_popup(app, "mango-dockmenu", &content, gtk::Align::Center, gtk::Align::End, (0, 0, 110, 0));
    *window.borrow_mut() = Some(popup);
}

// ---- translation --------------------------------------------------------------------------------

/// Every window's text, in the chosen language. A timer looks over the open windows a couple of times a second and
/// translates the text it finds (labels, buttons, tool tips, field hints, titles), so a program does not have to
/// do anything: it writes English. What each piece of text was in English is remembered, so changing the language
/// again (or back to English) works on windows that are already open.
fn start_translation() {
    thread_local! {
        static STARTED: Cell<bool> = const { Cell::new(false) };
    }
    if STARTED.with(|s| s.replace(true)) {
        return;
    }
    mango_core::loc::set(&mango_core::Config::load().language);
    glib::timeout_add_local(std::time::Duration::from_millis(600), || {
        let code = mango_core::loc::current();
        let rtl = mango_core::loc::is_rtl();
        gtk::Widget::set_default_direction(if rtl { gtk::TextDirection::Rtl } else { gtk::TextDirection::Ltr });
        // English with nothing translated before: nothing to do.
        if code == "en" && !TRANSLATED_ANY.with(|t| t.get()) {
            return glib::ControlFlow::Continue;
        }
        for window in gtk::Window::list_toplevels() {
            translate_tree(window.upcast_ref());
        }
        glib::ControlFlow::Continue
    });
}

thread_local! {
    static TRANSLATED_ANY: Cell<bool> = const { Cell::new(false) };
}

/// (what it was in English, what it was changed to)
type Seen = (String, String);

/// The English text for `current` (what is shown now) and what to show in the chosen language, or None if nothing changes.
fn retranslate(widget: &impl IsA<glib::Object>, key: &'static str, current: &str) -> Option<String> {
    if current.trim().is_empty() {
        return None;
    }
    // SAFETY: the data under `key` is only ever a `Seen`, stored right here.
    let seen: Option<Seen> = unsafe { widget.as_ref().data::<Seen>(key).map(|p| p.as_ref().clone()) };
    let english = match seen {
        Some((english, shown)) if shown == current => english,
        _ => current.to_string(),
    };
    let wanted = mango_core::loc::tr(&english);
    if wanted != english {
        TRANSLATED_ANY.with(|t| t.set(true));
    }
    let known = unsafe { widget.as_ref().data::<Seen>(key).is_some() };
    if wanted == current && !known {
        return None;
    }
    unsafe { widget.as_ref().set_data::<Seen>(key, (english, wanted.clone())) };
    (wanted != current).then_some(wanted)
}

fn translate_tree(w: &gtk::Widget) {
    if let Some(label) = w.downcast_ref::<gtk::Label>() {
        if !label.uses_markup() {
            if let Some(t) = retranslate(label, "mango-tr-text", &label.text()) {
                label.set_text(&t);
            }
        }
    } else if let Some(entry) = w.downcast_ref::<gtk::Entry>() {
        if let Some(hint) = entry.placeholder_text() {
            if let Some(t) = retranslate(entry, "mango-tr-hint", &hint) {
                entry.set_placeholder_text(Some(&t));
            }
        }
    } else if let Some(window) = w.downcast_ref::<gtk::Window>() {
        if let Some(title) = window.title() {
            if let Some(t) = retranslate(window, "mango-tr-title", &title) {
                window.set_title(Some(&t));
            }
        }
    }
    if let Some(tip) = w.tooltip_text() {
        if let Some(t) = retranslate(w, "mango-tr-tip", &tip) {
            w.set_tooltip_text(Some(&t));
        }
    }
    // Pop-up menus hang off buttons; they are looked at too.
    if let Some(menu) = w.downcast_ref::<gtk::MenuButton>() {
        if let Some(p) = menu.popover() {
            translate_tree(p.upcast_ref());
        }
    }
    if let Some(p) = w.downcast_ref::<gtk::Popover>() {
        if let Some(child) = p.child() {
            translate_tree(&child);
        }
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        translate_tree(&c);
        child = c.next_sibling();
    }
}

/// The accent colours as round swatches; the chosen one has a ring. Choosing one saves it and applies it at once.
pub fn accent_swatches() -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let current = Rc::new(RefCell::new(mango_core::Config::load().accent));
    let areas: Rc<RefCell<Vec<gtk::DrawingArea>>> = Rc::default();
    for (name, hex) in mango_core::ACCENTS {
        let area = gtk::DrawingArea::new();
        area.set_content_width(26);
        area.set_content_height(26);
        let rgba = gdk::RGBA::parse(hex).unwrap_or(gdk::RGBA::BLUE);
        {
            let current = Rc::clone(&current);
            area.set_draw_func(move |_, cr, w, h| {
                let (w, h) = (w as f64, h as f64);
                cr.set_source_rgba(rgba.red() as f64, rgba.green() as f64, rgba.blue() as f64, 1.0);
                cr.arc(w / 2.0, h / 2.0, w / 2.0 - 4.0, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
                if current.borrow().eq_ignore_ascii_case(name) {
                    let (tr, tg, tb) = text_rgb();
                    cr.set_source_rgba(tr, tg, tb, 0.9);
                    cr.set_line_width(2.0);
                    cr.arc(w / 2.0, h / 2.0, w / 2.0 - 1.5, 0.0, std::f64::consts::TAU);
                    let _ = cr.stroke();
                }
            });
        }
        register_drawing(&area);
        let button = gtk::Button::new();
        button.set_child(Some(&area));
        button.add_css_class("flat");
        button.set_tooltip_text(Some(name));
        button.set_focusable(false);
        {
            let (current, areas) = (Rc::clone(&current), Rc::clone(&areas));
            button.connect_clicked(move |_| {
                *current.borrow_mut() = name.to_string();
                let mut c = mango_core::Config::load();
                c.accent = name.to_string();
                let _ = c.save();
                set_accent(name);
                for a in areas.borrow().iter() {
                    a.queue_draw();
                }
            });
        }
        areas.borrow_mut().push(area);
        row.append(&button);
    }
    row
}

// ---- programs that stay running ----------------------------------------------------------------
// All Apps and Search take most of a second to start, nearly all of it GTK and the graphics driver. So they start once, keep
// their window built and hidden, and only show it when asked.

thread_local! {
    static TOGGLE: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Catches the signal another run sends. Call first thing in `main`: until then the signal would end the program.
pub fn listen_for_toggle() {
    const SIGUSR1: i32 = 10;
    glib::unix_signal_add_local(SIGUSR1, || {
        if let Some(toggle) = TOGGLE.with(|t| t.borrow().clone()) {
            toggle();
        }
        glib::ControlFlow::Continue
    });
}

/// Keeps `window` for the life of the program: closing only hides it (after `reset`), and the signal shows or hides it. It is
/// shown now unless the program was started with `--daemon`. When the apps, the settings, the screen or the program itself
/// change, it starts itself afresh while hidden.
pub fn stay_resident(app: &gtk::Application, window: &gtk::ApplicationWindow, focus: &impl IsA<gtk::Widget>, reset: impl Fn() + 'static) {
    std::mem::forget(app.hold());
    let stale = Rc::new(Cell::new(false));

    let changed: Rc<dyn Fn()> = {
        let (stale, window) = (stale.clone(), window.downgrade());
        Rc::new(move || {
            if stale.replace(true) {
                return;
            }
            // A moment for the change to finish (a package installs many files).
            let window = window.clone();
            glib::timeout_add_local_once(std::time::Duration::from_secs(1), move || {
                if window.upgrade().is_some_and(|w| !w.is_visible()) {
                    restart_hidden();
                }
            });
        })
    };
    let on_change = changed.clone();
    let apps = gio::AppInfoMonitor::get();
    apps.connect_changed(move |_| on_change());
    std::mem::forget(apps);
    let first = Cell::new(true);
    let on_change = changed.clone();
    watch_config(move |_| {
        if !first.replace(false) {
            on_change();
        }
    });
    if let Some(display) = gdk::Display::default() {
        let on_change = changed.clone();
        display.monitors().connect_items_changed(move |_, _, _, _| on_change());
    }

    let on_close = stale.clone();
    window.connect_close_request(move |w| {
        w.set_visible(false);
        reset();
        if on_close.get() || std::fs::read_link("/proc/self/exe").is_ok_and(|p| p.to_string_lossy().ends_with(" (deleted)")) {
            restart_hidden();
        }
        glib::Propagation::Stop
    });

    let focus = focus.clone().upcast::<gtk::Widget>();
    let show: Rc<dyn Fn()> = {
        let (window, focus) = (window.clone(), focus.clone());
        Rc::new(move || {
            window.present();
            focus.grab_focus();
        })
    };
    let toggle = {
        let (window, show) = (window.clone(), show.clone());
        move || if window.is_visible() { window.close() } else { show() }
    };
    TOGGLE.with(|t| *t.borrow_mut() = Some(Rc::new(toggle)));

    if std::env::args().any(|a| a == "--daemon") {
        // Loads the graphics driver now, not at the first press.
        gtk::prelude::WidgetExt::realize(window);
    } else {
        show();
    }
}

/// Replaces this process with a new hidden copy of the same program.
fn restart_hidden() {
    use std::os::unix::process::CommandExt;
    let Some(program) = std::env::args_os().next() else { return };
    let error = std::process::Command::new(program).arg("--daemon").exec();
    eprintln!("mango: could not restart: {error}");
}

// ---- two graphics chips ------------------------------------------------------------------------

const EGL_VENDORS: &str = "__EGL_VENDOR_LIBRARY_FILENAMES";
/// Set beside it, to tell Mango OS's own setting from one the person made.
const OURS: &str = "MANGO_QUIET_GPU";

/// On a laptop with NVIDIA's driver beside the chip that drives the screen, GTK loads both and wakes the NVIDIA one, which adds
/// about a second to every program's start. Mango OS's own programs only need Mesa. Call first thing in `main`, before GTK.
pub fn quiet_gpu() {
    const MESA: &str = "/usr/share/glvnd/egl_vendor.d/50_mesa.json";
    let other_chip_drives_the_screen = || {
        let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap_or_default();
        std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().any(|card| {
            let device = card.path().join("device");
            read(device.join("boot_vga")).trim() == "1" && read(device.join("vendor")).trim() != "0x10de"
        })
    };
    let exists = |p: &str| std::path::Path::new(p).exists();
    // Started by another Mango OS program before it had put the setting back: it is still ours to remove.
    let inherited = std::env::var_os(OURS).is_some();
    if !inherited {
        if std::env::var_os(EGL_VENDORS).is_some() || !exists("/proc/driver/nvidia/version") || !exists(MESA) || !other_chip_drives_the_screen() {
            return;
        }
        // SAFETY: the first thing `main` does, so there is no other thread yet.
        unsafe {
            std::env::set_var(EGL_VENDORS, MESA);
            std::env::set_var(OURS, "1");
        }
    }
    QUIETED.with(|q| q.set(true));
    // The driver is loaded with the first window. After that the setting must go, so that apps started from here still get NVIDIA.
    glib::timeout_add_local_once(std::time::Duration::from_secs(3), quiet_gpu_done);
}

thread_local! {
    static QUIETED: Cell<bool> = const { Cell::new(false) };
}

/// Puts the setting [`quiet_gpu`] made back, for a program about to start another one.
pub fn quiet_gpu_done() {
    if QUIETED.with(|q| q.replace(false)) {
        // SAFETY: on the main thread; GTK's own threads do not change the environment.
        unsafe {
            std::env::remove_var(EGL_VENDORS);
            std::env::remove_var(OURS);
        }
    }
}

// ---- notification pictures ---------------------------------------------------------------------

/// The picture a notification comes with, when it is a file (a screenshot, an album cover).
pub fn notification_picture(icon: &str) -> Option<std::path::PathBuf> {
    let path = std::path::PathBuf::from(icon.strip_prefix("file://").unwrap_or(icon));
    (path.is_absolute() && path.is_file()).then_some(path)
}

/// The icon of the program that sent a notification: the themed one it named, else its app's, else a bell.
pub fn notification_icon(app: &str, icon: &str, size: i32) -> gtk::Image {
    let named = (!icon.is_empty() && notification_picture(icon).is_none()).then(|| gio::ThemedIcon::new(icon).upcast::<gio::Icon>());
    let found = named.or_else(|| user_apps().iter().find(|a| a.name().eq_ignore_ascii_case(app)).and_then(app_icon));
    let image = match found {
        Some(icon) => gtk::Image::from_gicon(&icon),
        // A sender with a picture and no app (a screenshot), or nothing at all.
        None => gtk::Image::from_icon_name(if notification_picture(icon).is_some() { "image-x-generic" } else { "preferences-system-notifications" }),
    };
    image.set_pixel_size(size);
    image
}

// ---- document windows --------------------------------------------------------------------------

/// The look shared by Preview and Player: a solid window in the theme's colours.
pub const VIEWER_CSS: &str = "
window.viewer { font-family: 'Inter', 'Noto Sans', 'Segoe UI', sans-serif; font-size: 13px; color: @mango_text; }
window.viewer.dark { background: #1e1e22; }
window.viewer.light { background: #f4f4f6; }
window.viewer button.tool { background: none; border: none; box-shadow: none; outline: none; border-radius: 7px; min-height: 28px; min-width: 30px; padding: 0 6px; color: @mango_text; }
window.viewer button.tool:hover { background: alpha(@mango_text, 0.12); }
window.viewer button.tool:disabled { opacity: 0.35; }
window.viewer button.tool.on { background: alpha(@mango_text, 0.18); }
";

/// Keeps a viewer window's colours in step with the theme.
pub fn follow_theme(window: &gtk::ApplicationWindow) {
    window.add_css_class("viewer");
    let weak = window.downgrade();
    watch_config(move |_| {
        let Some(window) = weak.upgrade() else { return };
        window.remove_css_class(if is_dark() { "light" } else { "dark" });
        window.add_css_class(if is_dark() { "dark" } else { "light" });
    });
}
