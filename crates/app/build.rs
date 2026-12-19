//! Compiles the shaders now, so the app never loads the shader compiler.

use std::{env, fs, path::Path};
use windows::{
    Win32::Graphics::Direct3D::{Fxc::*, ID3DBlob},
    core::{PCSTR, s},
};

fn bytes(blob: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}

fn main() {
    println!("cargo::rerun-if-changed=shaders");
    println!("cargo::rerun-if-changed=../../assets/deskspace.ico");
    let out = env::var("OUT_DIR").unwrap();
    let all = [
        ("wallpaper", "vs_main"),
        ("wallpaper", "ps_image"),
        ("wallpaper", "ps_video"),
        ("wallpaper", "ps_effect"),
        ("scene", "vs_layer"),
        ("scene", "ps_layer"),
    ];
    for (file, entry) in all {
        let source = fs::read(format!("shaders/{file}.hlsl")).unwrap();
        let name = format!("{entry}\0");
        let target = if entry.starts_with("vs") { s!("vs_5_0") } else { s!("ps_5_0") };
        let (mut code, mut errors) = (None, None);
        let result = unsafe {
            D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                None,
                None,
                None,
                PCSTR(name.as_ptr()),
                target,
                D3DCOMPILE_OPTIMIZATION_LEVEL3,
                0,
                &mut code,
                Some(&mut errors),
            )
        };
        if result.is_err() {
            panic!("{entry}: {}", errors.map(|e| String::from_utf8_lossy(bytes(&e)).into_owned()).unwrap_or_default());
        }
        fs::write(Path::new(&out).join(format!("{entry}.cso")), bytes(&code.unwrap())).unwrap();
    }
    winresource::WindowsResource::new()
        .set_icon("../../assets/deskspace.ico")
        .set("FileDescription", "DeskSpace")
        .set("ProductName", "DeskSpace")
        .compile()
        .unwrap();
}
