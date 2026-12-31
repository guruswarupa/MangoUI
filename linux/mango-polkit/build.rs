fn main() {
    // PolkitAgentSession (it talks to polkit's own password helper) and PolkitUnixUser.
    println!("cargo:rustc-link-lib=polkit-agent-1");
    println!("cargo:rustc-link-lib=polkit-gobject-1");
}
