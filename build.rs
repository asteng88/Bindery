fn main() {
    println!("cargo:rerun-if-changed=assets/bindery.ico");
    println!("cargo:rerun-if-changed=assets/bindery.png");

    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/bindery.ico");
        res.set("ProductName", "Bindery");
        res.set("CompanyName", "Station88");
        res.set("LegalCopyright", "Copyright (c) 2026 Station88 - Andrew Thomas");
        res.set("FileDescription", "Bindery — JW Library Backup Merger");
        res.set("OriginalFilename", "bindery.exe");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Failed to embed Windows icon resource: {e}");
        }
    }
}
