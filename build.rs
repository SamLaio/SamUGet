use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-env-changed=SAMUGET_ARIA2_EXE");
    println!("cargo:rerun-if-changed=assets/samuget.ico");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "windows" {
        winresource::WindowsResource::new()
            .set_icon("assets/samuget.ico")
            .compile()?;
    }

    let bytes = if let Some(source) = env::var_os("SAMUGET_ARIA2_EXE") {
        let source = PathBuf::from(source);
        println!("cargo:rerun-if-changed={}", source.display());
        if target_os != "windows" || env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("x86_64") {
            return Err(io::Error::other("內建 aria2 僅適用於 Windows x64"));
        }
        let bytes = fs::read(source)?;
        if !bytes.starts_with(b"MZ") {
            return Err(io::Error::other("aria2 必須是 Windows 執行檔"));
        }
        bytes
    } else {
        Vec::new()
    };
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("aria2-engine.bin");
    fs::write(output, bytes)
}
