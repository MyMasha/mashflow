//! Build tooling for rust-OpenHands.
//!
//! ```text
//! cargo xtask build [--release]   build the wasm app and assemble dist/
//! cargo xtask serve [--release] [server args…]
//!                                  build, then run the Rust server on dist/
//! cargo xtask icons               regenerate crates/canvas-app/src/icons/generated.rs
//! cargo xtask css                 regenerate assets/css/app.css (needs the original node_modules)
//! cargo xtask sync-assets         copy reusable assets from the original repo
//! ```

mod icons;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the workspace root")
        .to_path_buf()
}

/// The original TypeScript repository (this workspace is nested inside it).
fn original_root() -> PathBuf {
    root().parent().expect("workspace has a parent").to_path_buf()
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        eprintln!("usage: cargo xtask <build|serve|icons|css|sync-assets>");
        return ExitCode::FAILURE;
    };
    let rest = &args[1..];
    let result = match cmd {
        "build" => build(rest.iter().any(|a| a == "--release")),
        "serve" => serve(rest),
        "icons" => icons::generate(&root(), &original_root()),
        "css" => css(),
        "sync-assets" => sync_assets(),
        other => Err(format!("unknown command `{other}`")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("xtask: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let status = cmd
        .status()
        .map_err(|e| format!("failed to spawn {cmd:?}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{cmd:?} exited with {status}"))
    }
}

fn build(release: bool) -> Result<(), String> {
    let root = root();
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let profile = if release { "wasm-release" } else { "dev" };
    run(Command::new(&cargo).current_dir(&root).args([
        "build",
        "--package",
        "canvas-app",
        "--target",
        "wasm32-unknown-unknown",
        "--profile",
        profile,
    ]))?;

    let profile_dir = if release { "wasm-release" } else { "debug" };
    let wasm = root
        .join("target/wasm32-unknown-unknown")
        .join(profile_dir)
        .join("canvas_app.wasm");
    let dist = root.join("dist");
    let _ = fs::remove_dir_all(&dist);
    fs::create_dir_all(dist.join("pkg")).map_err(|e| e.to_string())?;

    run(Command::new("wasm-bindgen").args([
        wasm.to_str().unwrap(),
        "--target",
        "web",
        "--no-typescript",
        "--out-name",
        "canvas_app",
        "--out-dir",
        dist.join("pkg").to_str().unwrap(),
    ]))?;

    if release {
        optimize_wasm(&dist.join("pkg/canvas_app_bg.wasm"))?;
        minify_js(&dist.join("pkg/canvas_app.js"))?;
    }

    copy_dir(&root.join("assets/public"), &dist)?;
    copy_dir(&root.join("assets/css"), &dist.join("assets"))?;
    copy_dir(&root.join("assets/vendor"), &dist.join("vendor"))?;
    copy_dir(&root.join("assets/locales"), &dist.join("locales"))?;
    copy_dir(&root.join("assets/media"), &dist.join("media"))?;

    let version = build_id(&dist)?;
    let html = fs::read_to_string(root.join("assets/index.html"))
        .map_err(|e| format!("assets/index.html: {e}"))?
        .replace("{{VERSION}}", &version)
        .replace(
            "{{THEME_BOOTSTRAP}}",
            &openhands_types::color_themes::bootstrap_script(),
        );
    fs::write(dist.join("index.html"), html).map_err(|e| e.to_string())?;
    if release {
        precompress(&root, &dist)?;
    }
    println!("dist/ ready ({profile}, v{version})");
    Ok(())
}

/// Returns `version-<content hash>` so every rebuild changes the `?v=` query
/// that busts the immutable asset cache (the dist filenames are not hashed).
fn build_id(dist: &Path) -> Result<String, String> {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    for rel in [
        "pkg/canvas_app_bg.wasm",
        "pkg/canvas_app.js",
        "assets/app.css",
    ] {
        let bytes = fs::read(dist.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
        bytes.len().hash(&mut hasher);
        bytes.hash(&mut hasher);
    }
    Ok(format!(
        "{}-{:08x}",
        env!("CARGO_PKG_VERSION"),
        hasher.finish() as u32
    ))
}

/// `wasm-opt -Oz` (Binaryen). Prefers a global install, falls back to the
/// pinned npx package so a clean checkout still produces the small bundle.
fn optimize_wasm(path: &Path) -> Result<(), String> {
    let tmp = path.with_extension("opt.wasm");
    let mut cmd = if command_exists("wasm-opt") {
        Command::new("wasm-opt")
    } else {
        let mut c = Command::new(if cfg!(windows) { "npx.cmd" } else { "npx" });
        c.args(["--yes", "--package", "binaryen@132.0.0", "wasm-opt"]);
        c
    };
    cmd.args(["-Oz", "--strip-debug", "--strip-producers"])
        .arg(path)
        .arg("-o")
        .arg(&tmp);
    run(&mut cmd)?;
    fs::rename(&tmp, path).map_err(|e| format!("replace {}: {e}", path.display()))?;
    Ok(())
}

/// Minifies the wasm-bindgen JS glue with the repo's esbuild when available.
fn minify_js(path: &Path) -> Result<(), String> {
    let esbuild = original_root().join("node_modules/.bin").join(if cfg!(windows) {
        "esbuild.cmd"
    } else {
        "esbuild"
    });
    if !esbuild.exists() {
        println!("xtask: esbuild not found, skipping JS minification");
        return Ok(());
    }
    let tmp = path.with_extension("min.js");
    run(Command::new(esbuild)
        .arg(path)
        .args(["--minify", "--format=esm", "--target=es2022"])
        .arg(format!("--outfile={}", tmp.display())))?;
    fs::rename(&tmp, path).map_err(|e| format!("replace {}: {e}", path.display()))?;
    Ok(())
}

/// Writes `.br` and `.gz` siblings for text/binary assets the server can
/// negotiate on `Accept-Encoding`.
fn precompress(root: &Path, dist: &Path) -> Result<(), String> {
    let script = root.join("tools/compress.mjs");
    if !script.exists() || !command_exists("node") {
        println!("xtask: node or tools/compress.mjs missing, skipping precompression");
        return Ok(());
    }
    run(Command::new("node")
        .current_dir(root)
        .arg(&script)
        .arg(dist))?;
    Ok(())
}

fn command_exists(name: &str) -> bool {
    let path = env::var_os("PATH").unwrap_or_default();
    for dir in env::split_paths(&path) {
        for candidate in [dir.join(name), dir.join(format!("{name}.exe")), dir.join(format!("{name}.cmd"))] {
            if candidate.is_file() {
                return true;
            }
        }
    }
    false
}

fn serve(rest: &[String]) -> Result<(), String> {
    let release = rest.iter().any(|a| a == "--release");
    build(release)?;
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let server_args: Vec<&String> = rest.iter().filter(|a| *a != "--release").collect();
    let mut cmd = Command::new(cargo);
    cmd.current_dir(root())
        .args(["run", "--package", "canvas-server", "--"])
        .arg("--dist")
        .arg(root().join("dist"))
        .args(server_args);
    run(&mut cmd)
}

fn css() -> Result<(), String> {
    run(Command::new("node")
        .current_dir(root())
        .arg("tools/css/build-css.mjs"))
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    if !from.exists() {
        return Ok(());
    }
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let dest = to.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &dest)?;
        } else {
            fs::copy(&path, &dest).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// Copies the assets the Rust app reuses verbatim from the original repo so
/// the workspace is self-contained afterwards.
fn sync_assets() -> Result<(), String> {
    let root = root();
    let orig = original_root();
    let public = orig.join("public");
    let dest_public = root.join("assets/public");
    fs::create_dir_all(&dest_public).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(&public).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        // MSW is replaced by the Rust server's mock mode; locales are copied separately.
        if name_str == "mockServiceWorker.js" || name_str == "locales" {
            continue;
        }
        if entry.path().is_file() {
            fs::copy(entry.path(), dest_public.join(&name)).map_err(|e| e.to_string())?;
        }
    }
    copy_dir(&public.join("locales"), &root.join("assets/locales"))?;
    copy_dir(&orig.join("src/icons"), &root.join("assets/svg/icons"))?;
    copy_dir(
        &orig.join("src/assets/branding"),
        &root.join("assets/svg/branding"),
    )?;
    // Strip the React-only icon components that were copied along with the SVGs.
    for entry in fs::read_dir(root.join("assets/svg/icons")).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("svg") {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
    }
    let media = root.join("assets/media");
    fs::create_dir_all(&media).map_err(|e| e.to_string())?;
    fs::copy(
        orig.join("src/assets/notification.mp3"),
        media.join("notification.mp3"),
    )
    .map_err(|e| e.to_string())?;
    println!("assets synced");
    Ok(())
}
