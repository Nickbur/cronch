fn main() {
    // Embed the icon and the version details into the Windows executable.
    // Explorer, Task Manager and the file's Properties read the name, the
    // publisher and the copyright from here; the version comes from Cargo.toml.
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Cronch");
        res.set("FileDescription", "Cronch");
        res.set("CompanyName", "burakov");
        res.set("LegalCopyright", "Copyright (c) 2026 Mykola Burakov");
        res.set("OriginalFilename", "cronch.exe");
        res.set("InternalName", "cronch");
        res.compile().expect("failed to embed Windows resources");
    }
}
