// SPDX-License-Identifier: GPL-3.0-only
//! Bundles the CSS and icons into the binary; the call window finds ChatCtrl's WebKitGTK (with
//! WebRTC) in /opt/chatctrl/webkit.

fn main() {
    glib_build_tools::compile_resources(&["data"], "data/resources.gresource.xml", "fluxctrl.gresource");
    if std::env::var("TARGET").is_ok_and(|t| t.starts_with("aarch64")) {
        println!("cargo:rustc-link-arg-bin=fluxctrl-call=-Wl,-rpath,/opt/chatctrl/webkit/lib");
    }
}
