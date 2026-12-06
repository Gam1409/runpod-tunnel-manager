fn main() {
    println!("cargo:rerun-if-changed=assets/cube.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/cube.ico")
            .compile()
            .expect("Embed Windows application icon");
    }
}
