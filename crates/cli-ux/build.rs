fn main() {
    // Embed the web UI (ui/dist) into `popsicle serve` when it has been built.
    println!("cargo::rustc-check-cfg=cfg(popsicle_web_ui)");
    println!("cargo:rerun-if-changed=../../ui/dist");
    if std::path::Path::new("../../ui/dist/index.html").is_file() {
        println!("cargo:rustc-cfg=popsicle_web_ui");
    }
}
