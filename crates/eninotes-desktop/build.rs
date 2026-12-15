fn main() {
    // Debug builds keep element names so the tests can find the fields.
    let debug = std::env::var("PROFILE").as_deref() == Ok("debug");
    let config = slint_build::CompilerConfiguration::new().with_debug_info(debug);
    slint_build::compile_with_config("ui/main-window.slint", config)
        .expect("the Slint files compile");
}
