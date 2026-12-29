//! Silences linker warning LNK4104 ("export of symbol 'DllGetClassObject'
//! should be PRIVATE"). The COM entry points are found by name when Windows
//! loads the DLL; they only lack the PRIVATE mark that would keep them out of
//! the import library, which nothing uses. Harmless, so not shown.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-cdylib-link-arg=/IGNORE:4104");
    }
}
