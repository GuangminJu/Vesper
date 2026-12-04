fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let resource =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/brand/vesper.res");
    println!("cargo:rerun-if-changed={}", resource.display());
    println!("cargo:rustc-link-arg-bin=zf-desktop={}", resource.display());
}
