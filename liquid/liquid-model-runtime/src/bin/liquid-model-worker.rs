#[cfg(engine)]
fn main() -> std::process::ExitCode {
    liquid_model_runtime::worker_main(std::env::args().skip(1))
}

#[cfg(not(engine))]
fn main() -> std::process::ExitCode {
    eprintln!("liquid-model-worker was built without llama.cpp");
    std::process::ExitCode::from(2)
}
