//! The picture itself: drawn by the graphics chip, so zooming, panning and turning stay smooth for large photographs.

use gtk4::{self as gtk, gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};

mod imp {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    pub struct Canvas {
        pub texture: RefCell<Option<gdk::Texture>>,
        /// Screen pixels per picture pixel; `None` fits the whole picture in the window.
        pub zoom: Cell<Option<f64>>,
        /// How far the middle of the picture is from the middle of the window.
        pub offset: Cell<(f64, f64)>,
        /// Quarter turns clockwise.
        pub turns: Cell<u8>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Canvas {
        const NAME: &'static str = "MangoPreviewCanvas";
        type Type = super::Canvas;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Canvas {}

    impl WidgetImpl for Canvas {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let Some(texture) = self.texture.borrow().clone() else { return };
            let widget = self.obj();
            let (w, h) = (widget.width() as f64, widget.height() as f64);
            let scale = widget.scale() as f32;
            let (dx, dy) = self.offset.get();
            let (tw, th) = (texture.width() as f32 * scale, texture.height() as f32 * scale);
            snapshot.push_clip(&graphene::Rect::new(0.0, 0.0, w as f32, h as f32));
            snapshot.save();
            snapshot.translate(&graphene::Point::new((w / 2.0 + dx) as f32, (h / 2.0 + dy) as f32));
            snapshot.rotate(f32::from(self.turns.get()) * 90.0);
            // Shrunk pictures are averaged, so that they do not sparkle; enlarged ones stay crisp.
            let filter = if scale < 1.0 { gsk::ScalingFilter::Trilinear } else if scale > 3.0 { gsk::ScalingFilter::Nearest } else { gsk::ScalingFilter::Linear };
            snapshot.append_scaled_texture(&texture, filter, &graphene::Rect::new(-tw / 2.0, -th / 2.0, tw, th));
            snapshot.restore();
            snapshot.pop();
        }

        fn size_allocate(&self, _width: i32, _height: i32, _baseline: i32) {
            self.obj().hold_in_view();
        }
    }
}

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Canvas {
    pub fn new() -> Self {
        let canvas: Self = glib::Object::new();
        canvas.set_hexpand(true);
        canvas.set_vexpand(true);
        canvas
    }

    /// Shows another picture (or a later frame of the same one, with `keep`).
    pub fn set_texture(&self, texture: Option<gdk::Texture>, keep: bool) {
        *self.imp().texture.borrow_mut() = texture;
        if !keep {
            self.imp().zoom.set(None);
            self.imp().offset.set((0.0, 0.0));
            self.imp().turns.set(0);
        }
        self.queue_draw();
    }

    pub fn texture(&self) -> Option<gdk::Texture> {
        self.imp().texture.borrow().clone()
    }

    /// The picture's size as it is turned.
    fn size(&self) -> (f64, f64) {
        let Some(texture) = self.texture() else { return (1.0, 1.0) };
        let (w, h) = (texture.width() as f64, texture.height() as f64);
        if self.imp().turns.get() % 2 == 1 { (h, w) } else { (w, h) }
    }

    /// The scale at which all of it is visible; small pictures are not blown up.
    fn fit(&self) -> f64 {
        let (w, h) = self.size();
        (self.width() as f64 / w).min(self.height() as f64 / h).min(1.0).max(0.001)
    }

    pub fn scale(&self) -> f64 {
        self.imp().zoom.get().unwrap_or_else(|| self.fit())
    }

    pub fn fits(&self) -> bool {
        self.imp().zoom.get().is_none()
    }

    pub fn zoom_to_fit(&self) {
        self.imp().zoom.set(None);
        self.imp().offset.set((0.0, 0.0));
        self.queue_draw();
    }

    /// Zooms to `scale`, keeping what is under `at` (window coordinates; the middle without it) where it is.
    pub fn zoom_to(&self, scale: f64, at: Option<(f64, f64)>) {
        let (old, new) = (self.scale(), scale.clamp(self.fit().min(0.1), 16.0));
        let (ax, ay) = at.map_or((0.0, 0.0), |(x, y)| (x - self.width() as f64 / 2.0, y - self.height() as f64 / 2.0));
        let (dx, dy) = self.imp().offset.get();
        let k = new / old;
        self.imp().offset.set((ax - (ax - dx) * k, ay - (ay - dy) * k));
        self.imp().zoom.set(Some(new));
        self.hold_in_view();
        self.queue_draw();
    }

    pub fn offset(&self) -> (f64, f64) {
        self.imp().offset.get()
    }

    pub fn pan_to(&self, x: f64, y: f64) {
        self.imp().offset.set((x, y));
        self.hold_in_view();
        self.queue_draw();
    }

    pub fn turn(&self, quarters: i32) {
        let turns = (i32::from(self.imp().turns.get()) + quarters).rem_euclid(4) as u8;
        self.imp().turns.set(turns);
        self.imp().offset.set((0.0, 0.0));
        self.queue_draw();
    }

    /// A picture larger than the window cannot be dragged off it; a smaller one stays in the middle.
    fn hold_in_view(&self) {
        let (w, h) = self.size();
        let s = self.scale();
        let room = |picture: f64, window: f64| ((picture * s - window) / 2.0).max(0.0);
        let (x, y) = self.imp().offset.get();
        let (rx, ry) = (room(w, self.width() as f64), room(h, self.height() as f64));
        self.imp().offset.set((x.clamp(-rx, rx), y.clamp(-ry, ry)));
    }
}
