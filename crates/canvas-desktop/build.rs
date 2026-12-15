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
        res.set("FileVersion", env!("CARGO_PKG_VERSION"));
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.set("LegalCopyright", "MIT");
        if let Err(err) = res.compile() {
            println!("cargo:warning=icon resource not compiled: {err}");
        }
    }
    #[cfg(not(windows))]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
            let manifest_dir =
                std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
            let icon_path = manifest_dir
                .join("../../assets/public/favicon.ico")
                .canonicalize()
                .unwrap_or_else(|_| manifest_dir.join("../../assets/public/favicon.ico"));
            let ver = env!("CARGO_PKG_VERSION");
            let parts: Vec<u16> = ver
                .split('.')
                .map(|s| s.parse::<u16>().unwrap_or(0))
                .collect();
            let (maj, min, pat) = (
                *parts.first().unwrap_or(&1),
                *parts.get(1).unwrap_or(&0),
                *parts.get(2).unwrap_or(&0),
            );
            let icon_escaped = icon_path.to_string_lossy().replace('\\', "/");
            let rc_content = format!(
                r#"1 ICON "{icon_escaped}"
1 VERSIONINFO
FILEVERSION {maj},{min},{pat},0
PRODUCTVERSION {maj},{min},{pat},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "ProductName", "MashFlow"
      VALUE "FileDescription", "MashFlow"
      VALUE "InternalName", "MashFlow"
      VALUE "OriginalFilename", "MashFlow.exe"
      VALUE "FileVersion", "{ver}"
      VALUE "ProductVersion", "{ver}"
      VALUE "LegalCopyright", "MIT"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
            );
            let rc_path = out_dir.join("mashflow_resource.rc");
            let obj_path = out_dir.join("mashflow_resource.o");
            if std::fs::write(&rc_path, rc_content).is_ok() {
                let status = std::process::Command::new("x86_64-w64-mingw32-windres")
                    .args([
                        rc_path.to_str().unwrap(),
                        "-O",
                        "coff",
                        "-o",
                        obj_path.to_str().unwrap(),
                    ])
                    .status();
                if matches!(status, Ok(s) if s.success()) {
                    println!("cargo:rustc-link-arg-bin=MashFlow={}", obj_path.display());
                } else {
                    println!("cargo:warning=windres failed to compile Windows icon resource");
                }
            }
        }
    }
}
