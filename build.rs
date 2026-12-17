fn main() {
    println!("cargo:rerun-if-changed=assets/rusty-cleaner.ico");
    #[cfg(windows)]
    {
        if !std::path::Path::new("assets/rusty-cleaner.ico").exists() {
            return;
        }
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/rusty-cleaner.ico");
        res.set("ProductName", "Rusty Cleaner");
        res.set("FileDescription", "Rusty Cleaner");
        res.set("CompanyName", "mastomii");
        res.set("LegalCopyright", "Copyright (c) 2026 mastomii. MIT License.");
        res.set("OriginalFilename", "rusty-cleaner.exe");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the icon: {}", e);
        }
    }
}
