fn main() {
    // The Fluent style in dark for the few standard widgets used (the scroll views); everything else is drawn by
    // the app's own components in ui/.
    // The tests (feature "mock") find elements by their accessible labels, which needs Slint's debug info.
    let tests = std::env::var_os("CARGO_FEATURE_MOCK").is_some();
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into()).with_debug_info(tests);
    slint_build::compile_with_config("ui/app.slint", config).expect("slint");
    // The icon and the manifest that asks Windows to elevate (reading the firmware variables needs an
    // administrator) go into the exe as resources.
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("app.rc", embed_resource::NONE).manifest_required().expect("resources");
    }
}
