fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    // As DLLs do Windows só vêm do System32: uma plantada ao lado do programa ganharia o poder da varredura turbo.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icon.ico")
        .set("ProductName", "Faxina")
        .set("FileDescription", "Faxina")
        .set("CompanyName", "Marcus Boni")
        .set(
            "LegalCopyright",
            "Copyright (c) 2026 Marcus Boni. MIT License.",
        )
        .set("OriginalFilename", "faxina.exe");
    r.compile().expect("recursos do executável");
}
