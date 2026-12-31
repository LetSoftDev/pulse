//! Links the macOS framework that `src/macos/framework.rs` declares.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_CFG_TARGET_OS").is_some_and(|os| os == "macos") {
        println!("cargo::rustc-link-lib=framework=LocalAuthentication");
    }
}
