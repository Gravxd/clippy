fn main() {
    #[cfg(windows)]
    {
        let mut res = tauri_winres::WindowsResource::new();
        res.set_icon("../../apps/ui/src-tauri/icons/icon.ico");
        res.set("FileDescription", "Clippy Background");
        res.set("ProductName", "Clippy");
        res.set("CompanyName", "Grav");
        res.set("LegalCopyright", "Copyright (c) Grav");
        res.set("OriginalFilename", "clippy-background.exe");
        res.set("InternalName", "Clippy Background");
        if let Err(e) = res.compile() {
            println!("cargo:warning=failed embedding Windows resource: {e}");
        }
    }
}
