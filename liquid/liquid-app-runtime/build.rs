#[cfg(feature = "worker")]
#[path = "src/builtin.rs"]
mod sdk;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(native_sdk)");
    #[cfg(feature = "worker")]
    {
        use std::{env, fs, path::PathBuf};
        println!("cargo::rerun-if-changed=src/sdk");
        println!("cargo::rerun-if-changed=src/builtin.rs");
        if env::var_os("HOST").expect("Cargo host") != env::var_os("TARGET").expect("Cargo target")
        {
            return;
        }
        println!("cargo::rustc-cfg=native_sdk");
        let bytes = sdk::compiled(sdk::SDK_SOURCE).expect("compile the App SDK");
        let dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
        fs::write(dir.join("sdk.bin"), bytes).expect("write the App SDK");
        fs::write(dir.join("sdk.js"), sdk::SDK_SOURCE).expect("write the App SDK's source");
    }
}
