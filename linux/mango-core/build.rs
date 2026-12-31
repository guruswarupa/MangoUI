//! Mango OS's version, the same on Linux as on Windows: the newest release tag (`v1.7.4`). A release build writes it
//! into the crates (see .github/workflows/linux-packages.yml), and that is used as it is.

use std::process::Command;

fn main() {
    let mut version = env!("CARGO_PKG_VERSION").to_string();
    // 0.1.0 is what the crates say in the repository, where nobody keeps it up to date.
    if version == "0.1.0" {
        let tag = Command::new("git").args(["describe", "--tags", "--abbrev=0", "--match", "v[0-9]*"]).output();
        if let Some(tag) = tag.ok().filter(|o| o.status.success()).and_then(|o| String::from_utf8(o.stdout).ok()) {
            version = tag.trim().trim_start_matches('v').to_string();
        }
    }
    println!("cargo:rustc-env=MANGO_VERSION={version}");
    // Look again after a new tag or commit.
    for path in ["build.rs", "../../.git/HEAD", "../../.git/refs/tags", "../../.git/packed-refs"] {
        if std::path::Path::new(path).exists() {
            println!("cargo:rerun-if-changed={path}");
        }
    }
}
