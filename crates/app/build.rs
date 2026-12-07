//! On Windows, writes the program's icon and metadata for Explorer, the taskbar, and search.

fn main() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=assets/icon.ico");
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("assets/icon.ico")
            .set("FileDescription", "Surco")
            .set("ProductName", "Surco");
        resource
            .compile()
            .expect("the program's mark and name are written into it");
    }
}
