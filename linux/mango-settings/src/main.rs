//! `mango-settings`: kept so every shortcut that opens "Mango OS Settings" still works. The settings now live in
//! System Settings, so this just opens it (on the same page, if `--page <name>` is given).

fn main() {
    let mut args = std::env::args().skip(1);
    let page = match (args.next().as_deref(), args.next()) {
        (Some("--page"), Some(name)) => Some(format!("mango:{name}")),
        _ => None,
    };
    match page {
        Some(page) => mango_core::spawn_sibling_with("mango-system", &["settings", &page]),
        None => mango_core::spawn_sibling_with("mango-system", &["settings"]),
    }
}
