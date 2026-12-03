fn main() {
    println!("cargo:rerun-if-changed=assets/portside.ico");

    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/portside.ico")
            .set("FileDescription", "Portside")
            .set("ProductName", "Portside")
            .set("OriginalFilename", "llm-client.exe");
        if let Err(err) = res.compile() {
            println!("cargo:warning=windows icon resource failed: {err}");
        }
    }
}
