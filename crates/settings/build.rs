use std::{env, fs, path::Path};

fn main() {
    println!("cargo::rerun-if-changed=../../assets/deskspace.ico");
    println!("cargo::rerun-if-changed=assets/effects");
    winresource::WindowsResource::new()
        .set_icon("../../assets/deskspace.ico")
        .set("FileDescription", "DeskSpace settings")
        .set("ProductName", "DeskSpace")
        .compile()
        .unwrap();

    // A picture of each effect that has one: assets/effects/sunset-grid.jpg.
    let folder = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/effects");
    let mut list = String::from("&[");
    for file in fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()) {
        if file.extension().is_some_and(|e| e == "jpg" || e == "png") {
            let name = file.file_stem().unwrap().to_string_lossy().into_owned();
            list += &format!("({name:?}, include_bytes!({:?})),", file.to_string_lossy());
        }
    }
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("effects.rs"), list + "]").unwrap();
}
