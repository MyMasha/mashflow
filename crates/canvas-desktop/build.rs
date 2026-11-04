fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/public/favicon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/public/favicon.ico");
        res.set("ProductName", "MashFlow");
        res.set("FileDescription", "MashFlow");
        res.set("InternalName", "MashFlow");
        res.set("OriginalFilename", "MashFlow.exe");
        res.set(
            "FileVersion",
            env!("CARGO_PKG_VERSION"),
        );
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.set("LegalCopyright", "MIT");
        if let Err(err) = res.compile() {
            println!("cargo:warning=icon resource not compiled: {err}");
        }
    }
}
