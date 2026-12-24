//! Compiles ZapFast's gettext PO catalogs (`../assets/i18n/*.po`) into Rust
//! modules at build time. Uses only Rust crates (polib + include-po); no
//! libintl, msgfmt, or C toolchain is involved.

fn main() {
    println!("cargo:rerun-if-changed=../assets/i18n");
    fastframe_i18n::build::compile_catalogs("../assets/i18n");
}
