//! Gắn icon (assets/icon.ico) vào VietHoa.exe. Thiếu rc.exe thì chỉ cảnh báo, không làm hỏng build.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-env-changed=VIET_HOA_MPV_ZIP");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let dest = out.join("mpv-runtime.zip");
    if let Some(src) = std::env::var_os("VIET_HOA_MPV_ZIP") {
        println!(
            "cargo:rerun-if-changed={}",
            std::path::Path::new(&src).display()
        );
        std::fs::copy(src, dest).expect("copy bundled mpv runtime");
    } else {
        std::fs::write(dest, []).expect("create empty runtime placeholder");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/icon.ico");
        r.set("ProductName", "VIỆT HÓA");
        r.set("FileDescription", "Việt Hóa");
        if let Err(e) = r.compile() {
            println!("cargo:warning=không gắn được icon vào exe: {e}");
        }
    }
}
