//! Things that act on the whole Mango OS session: restart the shell programs, end the session.

use std::process::Command;

use gtk4::glib;

/// "Restart Mango OS": stops the bar, Dock, wallpaper and clipboard recorder and starts them again.
pub fn restart_ui() -> glib::ExitCode {
    for name in ["mango-bar", "mango-dock", "mango-wallpaper", "mango-clipd", "mango-notify", "mango-stage", "mango-genie", "mango-snap", "mango-shelf", "mango-widgets"] {
        let _ = Command::new("pkill").args(["-x", name]).status();
    }
    std::thread::sleep(std::time::Duration::from_millis(400));
    for name in ["mango-wallpaper", "mango-bar", "mango-dock", "mango-clipd", "mango-notify", "mango-stage", "mango-genie", "mango-snap", "mango-shelf", "mango-widgets"] {
        mango_core::spawn_sibling(name);
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    glib::ExitCode::SUCCESS
}

/// "Quit Mango OS": asks the compositor to end the session.
pub fn quit() -> glib::ExitCode {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        let dir = std::path::Path::new(&dir).join("mango");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("cmd"), "quit");
    }
    glib::ExitCode::SUCCESS
}
