//! Gives the shared library a name that does not depend on where it was built, so that programs find it next to them.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux" | "android") => println!("cargo:rustc-cdylib-link-arg=-Wl,-soname,libnalix.so"),
        Ok("macos") => println!("cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/libnalix.dylib"),
        _ => {}
    }
}
