// The author's name in the file properties of the example programs (credit/credit.rc). A game built
// on the engine gets none of it: a build script's link arguments reach its own package only.
fn main() {
    println!("cargo:rerun-if-changed=credit/credit.res");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let root = std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo");
        println!("cargo:rustc-link-arg-examples={root}/credit/credit.res");
    }
}
