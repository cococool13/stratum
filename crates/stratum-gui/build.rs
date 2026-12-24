//! Asks Windows to start the released app as administrator, which changing settings needs.

fn main() {
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    if var("CARGO_CFG_TARGET_ENV") == "msvc" && var("PROFILE") == "release" {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
