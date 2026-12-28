use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_DIST");
    println!("cargo:rustc-check-cfg=cfg(ffmpeg)");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "gnu" {
        println!("cargo:rustc-link-arg=-Wl,--kill-at");
    }
    if target_os != "windows" {
        return;
    }

    let manifest_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or(manifest_dir);
    let dist = std::env::var_os("FFMPEG_DIST")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace_root.join("third_party").join("dist"));
    let lib_dir = dist.join("lib");
    let required = [
        "libavformat.a",
        "libavcodec.a",
        "libswresample.a",
        "libswscale.a",
        "libavutil.a",
        "libx264.a",
    ];
    println!("cargo:rerun-if-changed={}", lib_dir.display());
    if !required.iter().all(|name| lib_dir.join(name).is_file()) {
        return;
    }

    println!("cargo:rustc-cfg=ffmpeg");
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    for lib in [
        "avformat",
        "avcodec",
        "swresample",
        "swscale",
        "avutil",
        "x264",
        "bcrypt",
        "ole32",
        "shell32",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }
}
