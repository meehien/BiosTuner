fn main() {
    // The icons are embedded in the exe at build time; a change to them alone did not rebuild the app.
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-changed=app.manifest");
    // Writing the BIOS's settings needs an administrator: the manifest asks Windows to elevate.
    let attrs = tauri_build::Attributes::new()
        .windows_attributes(tauri_build::WindowsAttributes::new().app_manifest(include_str!("app.manifest")));
    tauri_build::try_build(attrs).expect("tauri build");
}
