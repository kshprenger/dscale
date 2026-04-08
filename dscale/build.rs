fn main() {
    println!("cargo::rustc-check-cfg=cfg(fault_enabled)");
    println!("cargo::rerun-if-env-changed=FAULT");

    if std::env::var("FAULT").unwrap_or_default() == "on" {
        println!("cargo::rustc-cfg=fault_enabled");
    }
}
