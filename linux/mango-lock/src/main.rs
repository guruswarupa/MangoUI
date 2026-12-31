//! mango-lock: the lock screen. The compositor starts it when the screen is locked (Super+L, Lock Screen in the Mango
//! menu); it covers everything, takes the keyboard, and when the right password is typed tells the compositor to
//! unlock (`unlock` in `$XDG_RUNTIME_DIR/mango/cmd`) and quits.

use std::rc::Rc;

use gtk4::{self as gtk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use mango_login::{CSS, Login, check_password, current_user};

fn main() -> glib::ExitCode {
    mango_ui::quiet_gpu();
    let Some(_lock) = mango_core::single_instance("lock") else {
        return glib::ExitCode::SUCCESS;
    };
    let app = gtk::Application::builder().application_id("org.mango.lock").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_startup(|_| {
        mango_ui::install_css(CSS);
        mango_ui::watch_config(|_| {});
    });
    app.connect_activate(|app| {
        if !app.windows().is_empty() {
            return;
        }
        let window = gtk::ApplicationWindow::new(app);
        window.add_css_class("mango-login");
        window.init_layer_shell();
        window.set_namespace(Some("mango-lock"));
        window.set_layer(Layer::Overlay);
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            window.set_anchor(edge, true);
        }
        window.set_exclusive_zone(-1);
        window.set_keyboard_mode(KeyboardMode::Exclusive);

        let me = current_user();
        let login = Login::new(vec![me], 0);
        {
            let (l, app) = (Rc::clone(&login), app.clone());
            login.on_submit(move |user, password| {
                let (name, password) = (user.name.clone(), password.to_string());
                let (l, app) = (Rc::clone(&l), app.clone());
                glib::spawn_future_local(async move {
                    let ok = gio::spawn_blocking(move || check_password(&name, &password)).await.unwrap_or(false);
                    if ok {
                        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
                            let dir = std::path::Path::new(&dir).join("mango");
                            let _ = std::fs::create_dir_all(&dir);
                            let _ = std::fs::write(dir.join("cmd"), "unlock");
                        }
                        app.quit();
                    } else {
                        l.fail("Incorrect password");
                    }
                });
            });
        }
        window.set_child(Some(&login.root));
        window.present();
        login.entry.grab_focus();
    });
    app.run_with_args::<&str>(&[])
}
