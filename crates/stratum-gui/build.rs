//! Puts the built interface into the program, and asks Windows to start the released app as
//! administrator, which changing settings needs.

use std::path::Path;
use std::{env, fs};

const ASSETS: [&str; 5] = [
    "app.html",
    "app.js",
    "app.css",
    "gabarito-latin-wght-normal.woff2",
    "jetbrains-mono-latin-wght-normal.woff2",
];

fn main() {
    let var = |name: &str| env::var(name).unwrap_or_default();
    let release = var("PROFILE") == "release";
    if var("CARGO_CFG_TARGET_ENV") == "msvc" && release {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'");
    }
    println!("cargo:rerun-if-changed=build.rs");
    let from = Path::new("../../site/dist-app");
    println!("cargo:rerun-if-changed={}", from.display());
    for name in ASSETS {
        let src = from.join(name);
        println!("cargo:rerun-if-changed={}", src.display());
        let made = fs::read(&src).unwrap_or_else(|_| {
            // Checks and tests don't need the interface, but nobody should ship without it.
            assert!(!release, "Build the interface first: cd site && npm ci && npm run build:app");
            b"Run npm run build:app in the site folder, then build this again.".to_vec()
        });
        if let Err(e) = fs::write(Path::new(&var("OUT_DIR")).join(name), made) {
            panic!("{name}: {e}");
        }
    }
}
