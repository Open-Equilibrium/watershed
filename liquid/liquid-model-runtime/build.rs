use std::{env, path::Path, process::Command};

const LIBRARIES: [&str; 5] = ["llama", "ggml", "ggml-metal", "ggml-cpu", "ggml-base"];
const FRAMEWORKS: [&str; 3] = ["Foundation", "Metal", "MetalKit"];

fn main() {
    println!("cargo::rerun-if-changed=src/engine.c");
    println!("cargo::rerun-if-changed=engine/built.txt");
    println!("cargo::rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    let target = env::var("TARGET").expect("cargo names the target");
    if env::var_os("CARGO_FEATURE_WORKER").is_none() || target != "aarch64-apple-darwin" {
        return;
    }
    let folder = env::var("CARGO_MANIFEST_DIR").expect("cargo names the crate");
    let engine = Path::new(&folder).join("engine");
    if !engine.join("built.txt").is_file() {
        let missing = "llama.cpp is not built: run node scripts/build-llama.mjs";
        assert!(env::var("PROFILE").as_deref() != Ok("release"), "{missing}");
        println!("cargo::warning={missing}");
        return;
    }
    let out = env::var("OUT_DIR").expect("cargo names the output folder");
    let object = Path::new(&out).join("engine.o");
    let archive = Path::new(&out).join("libengine.a");
    let _ = std::fs::remove_file(&archive);
    run(Command::new("cc")
        .args([
            "-c", "-O2", "-Wall", "-Wextra", "-Werror", "-arch", "arm64", "-I",
        ])
        .arg(&engine)
        .arg(Path::new(&folder).join("src/engine.c"))
        .arg("-o")
        .arg(&object));
    run(Command::new("ar").arg("crs").arg(&archive).arg(&object));
    println!("cargo::rustc-cfg=engine");
    println!("cargo::rustc-link-search=native={out}");
    println!("cargo::rustc-link-search=native={}", engine.display());
    println!("cargo::rustc-link-lib=static=engine");
    for library in LIBRARIES {
        println!("cargo::rustc-link-lib=static={library}");
    }
    println!("cargo::rustc-link-lib=c++");
    for framework in FRAMEWORKS {
        println!("cargo::rustc-link-lib=framework={framework}");
    }
}

fn run(command: &mut Command) {
    let status = command.status().expect("the C compiler of Xcode runs");
    assert!(status.success(), "{command:?} failed");
}
