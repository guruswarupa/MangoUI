//! mango-player: the video and music player, after QuickTime Player. The picture fills the window and the controls float
//! over it, going away while it plays. Space plays and pauses, arrows skip and set the volume, F fills the screen.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use mango_core::media;

const CSS: &str = "
.pl-screen { background: black; }
.pl-controls { background: rgba(30, 30, 34, 0.82); color: white; border-radius: 16px; padding: 8px 14px 10px 14px; border: 1px solid rgba(255, 255, 255, 0.14); box-shadow: 0 8px 28px rgba(0, 0, 0, 0.4); }
.pl-controls button.tool { color: white; }
.pl-controls button.tool:hover { background: rgba(255, 255, 255, 0.14); }
.pl-controls button.tool.on { background: rgba(255, 255, 255, 0.22); }
.pl-controls scale { min-height: 0; padding: 4px 0; }
.pl-controls scale trough { min-height: 4px; border-radius: 2px; background: rgba(255, 255, 255, 0.25); border: none; }
.pl-controls scale highlight { min-height: 4px; border-radius: 2px; background: white; border: none; }
.pl-controls scale slider { min-width: 12px; min-height: 12px; margin: -4px; border-radius: 6px; background: white; border: none; box-shadow: none; }
.pl-time { font-size: 11.5px; font-feature-settings: 'tnum'; opacity: 0.8; min-width: 44px; }
.pl-note { color: white; font-size: 15px; }
";

/// How long the controls stay after the pointer last moved, while something plays.
const LINGER: Duration = Duration::from_millis(2500);

struct Player {
    window: gtk::ApplicationWindow,
    screen: gtk::Picture,
    /// Shown in place of a picture: for sound, errors and before anything is open.
    note: gtk::Box,
    note_text: gtk::Label,
    choose: gtk::Button,
    media: RefCell<Option<gtk::MediaFile>>,
    files: RefCell<Vec<PathBuf>>,
    at: Cell<usize>,
    controls: gtk::Box,
    play: gtk::Button,
    mute: gtk::Button,
    repeat: Cell<bool>,
    seek: gtk::Scale,
    volume: gtk::Scale,
    elapsed: gtk::Label,
    left: gtk::Label,
    moved: Cell<Instant>,
    over_controls: Cell<bool>,
    /// Whether the window has been given the film's shape.
    shaped: Cell<bool>,
}

/// `1:02:03`, or `2:03` for under an hour.
fn clock(microseconds: i64) -> String {
    let s = (microseconds.max(0) / 1_000_000) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

impl Player {
    fn media(&self) -> Option<gtk::MediaFile> {
        self.media.borrow().clone()
    }

    fn open(self: &Rc<Self>, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let kinds: Vec<&str> = if media::is_one_of(&paths[0], media::SOUNDS) { media::SOUNDS.to_vec() } else { media::VIDEOS.to_vec() };
        let (files, at) = media::playlist(&paths, &kinds);
        *self.files.borrow_mut() = files;
        self.shaped.set(false);
        self.show(at);
    }

    fn show(self: &Rc<Self>, at: usize) {
        let Some(path) = self.files.borrow().get(at).cloned() else { return };
        self.at.set(at);
        if let Some(old) = self.media.borrow_mut().take() {
            old.pause();
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.window.set_title(Some(&name));
        let file = gtk::MediaFile::for_filename(&path);
        file.set_volume(self.volume.value());
        file.set_loop(self.repeat.get());
        self.screen.set_paintable(Some(&file));
        let sound = media::is_one_of(&path, media::SOUNDS);
        self.note.set_visible(sound);
        self.note_text.set_text(&name);
        self.choose.set_visible(false);

        let weak = Rc::downgrade(self);
        let update = move |m: &gtk::MediaFile| {
            let Some(me) = weak.upgrade() else { return };
            if me.media().as_ref() == Some(m) {
                me.update(m);
            }
        };
        let u = update.clone();
        file.connect_timestamp_notify(move |m| u(m));
        let u = update.clone();
        file.connect_duration_notify(move |m| u(m));
        let u = update.clone();
        file.connect_playing_notify(move |m| u(m));
        let u = update.clone();
        file.connect_ended_notify(move |m| u(m));
        let u = update.clone();
        file.connect_error_notify(move |m| u(m));
        let weak = Rc::downgrade(self);
        file.connect_invalidate_size(move |m| {
            if let Some(me) = weak.upgrade() {
                me.shape(m.intrinsic_width(), m.intrinsic_height());
            }
        });
        file.play();
        *self.media.borrow_mut() = Some(file);
        self.wake();
    }

    /// The first film opened sets the window's shape, as large as suits the screen.
    fn shape(&self, width: i32, height: i32) {
        if width <= 0 || height <= 0 || self.shaped.replace(true) || self.window.is_fullscreen() {
            return;
        }
        let (most_w, most_h) = gdk::Display::default()
            .and_then(|d| d.monitors().item(0))
            .and_downcast::<gdk::Monitor>()
            .map_or((1100.0, 640.0), |m| (m.geometry().width() as f64 * 0.8, m.geometry().height() as f64 * 0.75));
        let scale = (most_w / width as f64).min(most_h / height as f64).min(1.0).max(480.0 / width as f64);
        self.window.set_default_size((width as f64 * scale) as i32, (height as f64 * scale) as i32);
    }

    fn update(self: &Rc<Self>, m: &gtk::MediaFile) {
        if let Some(error) = m.error() {
            self.note_text.set_text(&format!("This file cannot be played.\n{}", error.message()));
            self.note.set_visible(true);
        }
        let (now, total) = (m.timestamp(), m.duration());
        self.elapsed.set_text(&clock(now));
        self.left.set_text(&if total > 0 { format!("-{}", clock(total - now)) } else { String::new() });
        self.seek.set_range(0.0, total.max(1) as f64);
        self.seek.set_value(now as f64);
        let icon = if m.is_playing() { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" };
        self.play.set_icon_name(icon);
        // At the end, on to the next one.
        if m.is_ended() && !self.repeat.get() && self.at.get() + 1 < self.files.borrow().len() {
            let (me, next) = (self.clone(), self.at.get() + 1);
            glib::idle_add_local_once(move || {
                if me.at.get() + 1 == next {
                    me.show(next);
                }
            });
        }
    }

    fn toggle(self: &Rc<Self>) {
        let Some(m) = self.media() else { return self.choose_file() };
        if m.is_playing() {
            m.pause();
        } else {
            if m.is_ended() {
                m.seek(0);
            }
            m.play();
        }
        self.wake();
    }

    fn skip(&self, seconds: i64) {
        if let Some(m) = self.media() {
            let to = (m.timestamp() + seconds * 1_000_000).clamp(0, m.duration().max(0));
            m.seek(to);
            self.wake();
        }
    }

    fn step(self: &Rc<Self>, by: i32) {
        let next = self.at.get() as i32 + by;
        if next >= 0 && (next as usize) < self.files.borrow().len() {
            self.show(next as usize);
        }
    }

    fn set_volume(&self, level: f64) {
        self.volume.set_value(level.clamp(0.0, 1.0));
        self.wake();
    }

    fn toggle_mute(&self) {
        if let Some(m) = self.media() {
            m.set_muted(!m.is_muted());
            self.mute.set_icon_name(if m.is_muted() { "audio-volume-muted-symbolic" } else { "audio-volume-high-symbolic" });
        }
        self.wake();
    }

    fn full_screen(&self) {
        if self.window.is_fullscreen() {
            self.window.unfullscreen();
        } else {
            self.window.fullscreen();
        }
    }

    /// Brings the controls and the pointer back.
    fn wake(&self) {
        self.moved.set(Instant::now());
        self.controls.set_visible(true);
        self.window.set_cursor(None);
    }

    fn rest(&self) {
        let playing = self.media().is_some_and(|m| m.is_playing() && m.has_video());
        if playing && !self.over_controls.get() && self.controls.is_visible() && self.moved.get().elapsed() >= LINGER {
            self.controls.set_visible(false);
            self.window.set_cursor_from_name(Some("none"));
        }
    }

    fn choose_file(self: &Rc<Self>) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Videos and Music"));
        filter.add_mime_type("video/*");
        filter.add_mime_type("audio/*");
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
            gdk::Key::o | gdk::Key::O if ctrl => self.choose_file(),
            gdk::Key::w | gdk::Key::W if ctrl => self.window.close(),
            gdk::Key::space | gdk::Key::k => self.toggle(),
            gdk::Key::Left if ctrl => self.step(-1),
            gdk::Key::Right if ctrl => self.step(1),
            gdk::Key::Left => self.skip(-5),
            gdk::Key::Right => self.skip(5),
            gdk::Key::j => self.skip(-10),
            gdk::Key::l => self.skip(10),
            gdk::Key::Up => self.set_volume(self.volume.value() + 0.05),
            gdk::Key::Down => self.set_volume(self.volume.value() - 0.05),
            gdk::Key::m | gdk::Key::M => self.toggle_mute(),
            gdk::Key::f | gdk::Key::F | gdk::Key::F11 => self.full_screen(),
            gdk::Key::Escape if self.window.is_fullscreen() => self.window.unfullscreen(),
            gdk::Key::Escape => self.window.close(),
            _ => return false,
        }
        true
    }
}

fn button(icon: &str, tip: &str) -> gtk::Button {
    let b = gtk::Button::from_icon_name(icon);
    b.add_css_class("tool");
    b.set_focusable(false);
    b.set_tooltip_text(Some(tip));
    b
}

fn build(app: &gtk::Application, paths: Vec<PathBuf>) {
    let window = gtk::ApplicationWindow::new(app);
    window.set_default_size(820, 500);
    window.set_decorated(false);
    window.set_title(Some("Player"));
    mango_ui::follow_theme(&window);

    let screen = gtk::Picture::new();
    screen.set_content_fit(gtk::ContentFit::Contain);
    screen.set_can_shrink(true);
    screen.set_hexpand(true);
    screen.set_vexpand(true);

    let note = gtk::Box::new(gtk::Orientation::Vertical, 14);
    note.set_halign(gtk::Align::Center);
    note.set_valign(gtk::Align::Center);
    note.set_margin_bottom(80);
    let art = gtk::Image::from_icon_name("audio-x-generic");
    art.set_pixel_size(128);
    let note_text = gtk::Label::new(Some("Open a video or a song"));
    note_text.add_css_class("pl-note");
    note_text.set_justify(gtk::Justification::Center);
    note_text.set_wrap(true);
    note_text.set_max_width_chars(48);
    let choose = gtk::Button::with_label("Open File\u{2026}");
    choose.set_halign(gtk::Align::Center);
    note.append(&art);
    note.append(&note_text);
    note.append(&choose);

    let seek = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 1.0);
    seek.set_draw_value(false);
    seek.set_hexpand(true);
    seek.set_focusable(false);
    let volume = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.05);
    volume.set_draw_value(false);
    volume.set_width_request(80);
    volume.set_value(1.0);
    volume.set_focusable(false);
    let elapsed = gtk::Label::new(Some("0:00"));
    elapsed.add_css_class("pl-time");
    let left = gtk::Label::new(None);
    left.add_css_class("pl-time");

    let mute = button("audio-volume-high-symbolic", "Mute (M)");
    let previous = button("media-skip-backward-symbolic", "Previous (Ctrl+Left)");
    let back = button("media-seek-backward-symbolic", "Back 10 seconds (J)");
    let play = button("media-playback-start-symbolic", "Play or Pause (Space)");
    let forward = button("media-seek-forward-symbolic", "Forward 10 seconds (L)");
    let next = button("media-skip-forward-symbolic", "Next (Ctrl+Right)");
    let repeat = button("media-playlist-repeat-symbolic", "Repeat");
    let full = button("view-fullscreen-symbolic", "Full Screen (F)");

    let sound = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    sound.append(&mute);
    sound.append(&volume);
    let middle = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    for b in [&previous, &back, &play, &forward, &next] {
        middle.append(b);
    }
    let end = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    end.append(&repeat);
    end.append(&full);
    let buttons = gtk::CenterBox::new();
    buttons.set_start_widget(Some(&sound));
    buttons.set_center_widget(Some(&middle));
    buttons.set_end_widget(Some(&end));
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    line.append(&elapsed);
    line.append(&seek);
    line.append(&left);
    let controls = gtk::Box::new(gtk::Orientation::Vertical, 2);
    controls.add_css_class("pl-controls");
    controls.set_valign(gtk::Align::End);
    controls.set_halign(gtk::Align::Center);
    controls.set_width_request(440);
    controls.set_margin_bottom(16);
    controls.set_margin_start(10);
    controls.set_margin_end(10);
    controls.append(&buttons);
    controls.append(&line);

    let overlay = gtk::Overlay::new();
    overlay.add_css_class("pl-screen");
    overlay.set_child(Some(&screen));
    overlay.add_overlay(&note);
    overlay.add_overlay(&controls);
    window.set_child(Some(&overlay));

    let player = Rc::new(Player {
        window: window.clone(),
        screen: screen.clone(),
        note: note.clone(),
        note_text: note_text.clone(),
        choose: choose.clone(),
        media: Default::default(),
        files: Default::default(),
        at: Cell::new(0),
        controls: controls.clone(),
        play: play.clone(),
        mute: mute.clone(),
        repeat: Cell::new(false),
        seek: seek.clone(),
        volume: volume.clone(),
        elapsed,
        left,
        moved: Cell::new(Instant::now()),
        over_controls: Cell::new(false),
        shaped: Cell::new(false),
    });

    let on = |b: &gtk::Button, run: fn(&Rc<Player>)| {
        let me = player.clone();
        b.connect_clicked(move |_| run(&me));
    };
    on(&play, |p| p.toggle());
    on(&previous, |p| p.step(-1));
    on(&next, |p| p.step(1));
    on(&back, |p| p.skip(-10));
    on(&forward, |p| p.skip(10));
    on(&mute, |p| p.toggle_mute());
    on(&full, |p| p.full_screen());
    on(&choose, |p| p.choose_file());
    {
        let me = player.clone();
        repeat.connect_clicked(move |b| {
            me.repeat.set(!me.repeat.get());
            if me.repeat.get() {
                b.add_css_class("on");
            } else {
                b.remove_css_class("on");
            }
            if let Some(m) = me.media() {
                m.set_loop(me.repeat.get());
            }
        });
    }
    {
        // Only the person's own moves arrive here, not the ones that follow the film.
        let me = player.clone();
        seek.connect_change_value(move |_, _, value| {
            if let Some(m) = me.media() {
                m.seek(value as i64);
                me.wake();
            }
            glib::Propagation::Proceed
        });
    }
    {
        let me = player.clone();
        volume.connect_value_changed(move |v| {
            if let Some(m) = me.media() {
                m.set_volume(v.value());
                if m.is_muted() {
                    me.toggle_mute();
                }
            }
        });
    }
    // Controls come back when the pointer moves and go while it rests.
    let motion = gtk::EventControllerMotion::new();
    {
        let (me, last) = (player.clone(), Cell::new((0.0, 0.0)));
        motion.connect_motion(move |_, x, y| {
            if last.replace((x, y)) != (x, y) {
                me.wake();
            }
        });
    }
    overlay.add_controller(motion);
    let over = gtk::EventControllerMotion::new();
    {
        let me = player.clone();
        over.connect_enter(move |_, _, _| me.over_controls.set(true));
    }
    {
        let me = player.clone();
        over.connect_leave(move |_| me.over_controls.set(false));
    }
    controls.add_controller(over);
    {
        let me = player.clone();
        glib::timeout_add_local(Duration::from_millis(250), move || {
            me.rest();
            glib::ControlFlow::Continue
        });
    }
    // Click to play or pause, double-click for the whole screen.
    let click = gtk::GestureClick::new();
    {
        let me = player.clone();
        click.connect_released(move |_, presses, _, _| {
            if me.media().is_none() {
                return;
            }
            me.toggle();
            if presses == 2 {
                me.full_screen();
            }
        });
    }
    screen.add_controller(click);

    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    {
        let me = player.clone();
        drop.connect_drop(move |_, value, _, _| {
            let Ok(list) = value.get::<gdk::FileList>() else { return false };
            me.open(list.files().iter().filter_map(|f| f.path()).collect());
            true
        });
    }
    window.add_controller(drop);
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let me = player.clone();
        keys.connect_key_pressed(move |_, key, _, mods| if me.key(key, mods) { glib::Propagation::Stop } else { glib::Propagation::Proceed });
    }
    window.add_controller(keys);
    {
        let me = player.clone();
        window.connect_close_request(move |_| {
            if let Some(m) = me.media() {
                m.pause();
            }
            glib::Propagation::Proceed
        });
    }

    player.open(paths);
    window.present();
}

fn main() -> glib::ExitCode {
    mango_ui::quiet_gpu();
    let paths: Vec<PathBuf> = std::env::args_os().skip(1).filter_map(|a| gio::File::for_commandline_arg(a).path()).collect();
    let app = gtk::Application::builder().application_id("org.mango.player").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| mango_ui::install_css(&format!("{}{CSS}", mango_ui::VIEWER_CSS)));
    app.connect_activate(move |app| build(app, paths.clone()));
    app.run_with_args::<&str>(&[])
}
