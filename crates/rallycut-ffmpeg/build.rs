use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rustc-check-cfg=cfg(player_ai)");
    println!("cargo:rerun-if-env-changed=RALLYCUT_ORT_DIR");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        if let Some(root) = env::var_os("RALLYCUT_ORT_DIR") {
            let headers = PathBuf::from(root).join("include");
            println!("cargo:rerun-if-changed={}", headers.display());
            println!("cargo:rerun-if-changed=src/pose_onnx.cpp");
            cc::Build::new()
                .cpp(true)
                .std("c++17")
                .include(headers)
                .file("src/pose_onnx.cpp")
                .compile("pose_onnx");
            println!("cargo:rustc-cfg=player_ai");
        }
    }
    if env::var_os("CARGO_FEATURE_BUNDLE").is_none() {
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.ffmpeg");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut code = String::from("&[");
    for entry in fs::read_dir(root).expect("Provide FFmpeg in .ffmpeg") {
        let p = entry.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap();
        if matches!(name, "ffmpeg" | "ffprobe" | "ffmpeg.exe" | "ffprobe.exe")
            || name.ends_with(".dll")
            || name.ends_with(".dylib")
            || name.contains(".so")
        {
            code.push_str(&format!(
                "({name:?},include_bytes!({:?}) as &[u8]),",
                p.canonicalize().unwrap()
            ));
        }
    }
    code.push(']');
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("bundle.rs"),
        code,
    )
    .unwrap();
}
