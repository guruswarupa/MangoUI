//! Programs that only speak X11 (Steam, many games and older tools). `xwayland-satellite` runs an X server for them and shows
//! each of their windows as an ordinary window of ours, so they get title bars, Dock icons and Stage Manager like any other.

use std::path::Path;

/// Starts the X server and points `DISPLAY` at it, for everything started in the session from now on. Call it after
/// `WAYLAND_DISPLAY` names our own socket. Without the helper installed, X11 programs simply cannot start.
pub fn start() {
    // `cage`, under us, may offer an X server of its own. A window opened there would cover the whole desktop.
    // Safety: nothing else is running yet that could read the environment.
    unsafe { std::env::remove_var("DISPLAY") };

    let number = free_display(Path::new("/tmp"));
    let mut command = std::process::Command::new("xwayland-satellite");
    command.arg(&number);
    match crate::actions::spawn_reaped(&mut command) {
        Ok(()) => {
            // Safety: as above.
            unsafe { std::env::set_var("DISPLAY", &number) };
            tracing::info!("X11 programs use DISPLAY {number}");
        }
        Err(e) => tracing::warn!("X11 programs will not start: xwayland-satellite: {e}"),
    }
}

/// The first X display number nobody holds.
fn free_display(tmp: &Path) -> String {
    let taken = |n: u32| tmp.join(format!(".X{n}-lock")).exists() || tmp.join(format!(".X11-unix/X{n}")).exists();
    format!(":{}", (0..64).find(|n| !taken(*n)).unwrap_or(64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_displays_that_are_in_use() {
        let tmp = std::env::temp_dir().join(format!("mango-x11-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join(".X11-unix")).unwrap();
        std::fs::write(tmp.join(".X0-lock"), "").unwrap();
        std::fs::write(tmp.join(".X11-unix/X1"), "").unwrap();
        assert_eq!(free_display(&tmp), ":2");
        std::fs::remove_dir_all(tmp).unwrap();
    }
}
