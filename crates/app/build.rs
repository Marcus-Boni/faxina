fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icon.ico")
        .set("ProductName", "Faxina")
        .set("FileDescription", "Faxina");
    r.compile().expect("recursos do executável");
}
