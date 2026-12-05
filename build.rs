fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/android-desk.ico");
        res.set("ProductName", "Android Desk");
        res.set(
            "FileDescription",
            "Open-source DeX-style Android desktop workspace",
        );
        let _ = res.compile();
    }
}
