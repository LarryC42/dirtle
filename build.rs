//! Embeds dirtle.ico as the executable's icon, with the version and product details Windows shows.

fn main() {
    println!("cargo:rerun-if-changed=dirtle.ico");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winres::WindowsResource::new();
        res.set_icon("dirtle.ico");
        res.set("ProductName", "Dirtle");
        res.set("FileDescription", "Dirtle file manager");
        res.set("OriginalFilename", "dirtle.exe");
        res.compile().expect("failed to embed dirtle.ico in the executable");
    }
}
