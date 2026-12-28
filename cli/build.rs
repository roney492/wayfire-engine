// The author's name in the file properties of the `wayfire` program (../credit/credit.rc).
// credit.res is a copy kept here so the published package has it; a test keeps the two alike.
fn main() {
    println!("cargo:rerun-if-changed=credit.res");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let root = std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo");
        println!("cargo:rustc-link-arg-bins={root}/credit.res");
    }
}
