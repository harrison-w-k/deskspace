fn main() {
    println!("cargo::rerun-if-changed=../../assets/deskspace.ico");
    winresource::WindowsResource::new()
        .set_icon("../../assets/deskspace.ico")
        .set("FileDescription", "DeskSpace settings")
        .set("ProductName", "DeskSpace")
        .compile()
        .unwrap();
}
