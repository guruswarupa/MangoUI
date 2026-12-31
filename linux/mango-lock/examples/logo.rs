//! Draws the white mango for the boot animation (packaging/plymouth/mango/logo.png): `cargo run -p mango-lock --example logo -- out.png`.
use gtk4::cairo;

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    // the progress bar's track and fill: a rounded line, 200 x 8
    for (name, alpha) in [("bar-track.png", 0.28), ("bar-fill.png", 1.0)] {
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 200, 8).unwrap();
        let cr = cairo::Context::new(&surface).unwrap();
        cr.set_source_rgba(1.0, 1.0, 1.0, alpha);
        cr.arc(4.0, 4.0, 4.0, std::f64::consts::FRAC_PI_2, 3.0 * std::f64::consts::FRAC_PI_2);
        cr.arc(196.0, 4.0, 4.0, -std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
        cr.close_path();
        cr.fill().unwrap();
        drop(cr);
        surface.write_to_png(&mut std::fs::File::create(dir.join(name)).unwrap()).unwrap();
    }
    let out = dir.join("logo.png");
    let size = 256;
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, size, size).unwrap();
    let cr = cairo::Context::new(&surface).unwrap();
    let s = size as f64 / 16.0;
    cr.scale(s, s);
    cr.set_source_rgb(1.0, 1.0, 1.0);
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
    cr.fill().unwrap();
    cr.move_to(53.0, 27.0);
    cr.curve_to(56.0, 10.0, 72.0, 1.0, 96.0, 13.0);
    cr.curve_to(89.0, 30.0, 71.0, 33.0, 53.0, 27.0);
    cr.close_path();
    cr.fill().unwrap();
    cr.set_line_width(5.5);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.move_to(47.5, 33.0);
    cr.curve_to(48.0, 24.0, 46.5, 17.0, 44.0, 12.0);
    cr.stroke().unwrap();
    drop(cr);
    let mut f = std::fs::File::create(out).unwrap();
    surface.write_to_png(&mut f).unwrap();
}
