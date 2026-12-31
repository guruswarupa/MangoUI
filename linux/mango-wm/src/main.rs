//! mango-wm: the Mango OS compositor for Linux.
//!
//! Phase 1: runs nested inside another Wayland/X11 session (a window on the host
//! desktop), accepts Wayland clients, shows their windows and forwards input.

mod actions;
mod deco;
mod desk;
mod keys;
mod element;
mod genie;
mod grabs;
mod handlers;
mod input;
mod round;
mod state;
mod winit;
mod x11;

use smithay::reexports::{calloop::EventLoop, wayland_server::Display};
use state::MangoWm;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let mut event_loop: EventLoop<MangoWm> = EventLoop::try_new()?;
    let display: Display<MangoWm> = Display::new()?;
    let mut state = MangoWm::new(&mut event_loop, display);

    winit::init(&mut event_loop, &mut state)?;

    // Screenshots are taken by the compositor under us (this one has no screen capture), so its name is kept.
    if let Some(host) = std::env::var_os("WAYLAND_DISPLAY") {
        unsafe { std::env::set_var("MANGO_HOST_DISPLAY", host) };
    }

    // Clients we launch connect to us, not to the host compositor.
    unsafe { std::env::set_var("WAYLAND_DISPLAY", &state.socket_name) };
    tracing::info!("listening on WAYLAND_DISPLAY={}", state.socket_name.to_string_lossy());

    x11::start();

    // `mango-wm -c <program>` starts a program inside the session.
    let mut args = std::env::args().skip(1);
    if let (Some("-c" | "--command"), Some(cmd)) = (args.next().as_deref(), args.next()) {
        std::process::Command::new(cmd).spawn()?;
    }

    // Logged in at boot (Mango OS's login screen is the lock screen): start locked, the desktop stays hidden until it is up.
    if std::env::var_os("MANGO_START_LOCKED").is_some_and(|v| !v.is_empty() && v != "0") {
        state.lock_screen();
    }

    event_loop.run(None, &mut state, |_| {})?;
    Ok(())
}
