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
        .map(Path::to_path_buf)
        .unwrap_or_else(|| manifest_dir.clone());
    let dist = std::env::var_os("FFMPEG_DIST")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| workspace_root.join("third_party").join("dist"));
    let lib_dir = dist.join("lib");
    let deps_manifest = dist.join(".matchrecorder-deps");
    let required = [
        "libavformat.a",
        "libavcodec.a",
        "libswresample.a",
        "libswscale.a",
        "libavutil.a",
        "libx264.a",
    ];
    println!("cargo:rerun-if-changed={}", lib_dir.display());
    println!("cargo:rerun-if-changed={}", deps_manifest.display());

    let present = required
        .iter()
        .filter(|name| lib_dir.join(name).is_file())
        .count();
    if present == 0 {
        // No media libraries: keep the honest UnavailableMediaBackend fallback used by CI.
        return;
    }
    if present != required.len() {
        panic!(
            "incomplete FFmpeg/x264 static library set in {} ({present}/{} files); \
             run `make deps`",
            lib_dir.display(),
            required.len()
        );
    }

    let manifest_text = std::fs::read_to_string(&deps_manifest).unwrap_or_else(|error| {
        panic!(
            "{} contains FFmpeg/x264 static libraries but no dependency manifest ({}): {error}. \
             Rebuild them with `make deps`; do not reuse an arbitrary FFMPEG_DIST.",
            dist.display(),
            deps_manifest.display()
        )
    });
    // Keep these values in sync with FFMPEG_VERSION, X264_COMMIT and DEPS_CONFIG_ID in Makefile.
    for expected in [
        "format=1",
        "ffmpeg=7.1.1",
        "x264=c24e06c2e184345ceb33eb20a15d1024d9fd3497",
        "config=minimal-static-gpl-v1",
    ] {
        if !manifest_text.lines().any(|line| line == expected) {
            panic!(
                "dependency manifest {} does not contain `{expected}`; \
                 rebuild with `make deps`",
                deps_manifest.display()
            );
        }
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
        "ws2_32",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }
}
