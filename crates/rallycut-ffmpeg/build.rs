use std::{env, fs, path::PathBuf};
fn main() {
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
