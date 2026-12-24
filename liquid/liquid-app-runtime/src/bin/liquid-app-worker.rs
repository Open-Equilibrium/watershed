#[global_allocator]
static ALLOCATOR: liquid_app_runtime::CappedAllocator = liquid_app_runtime::CappedAllocator;

fn main() -> std::process::ExitCode {
    liquid_app_runtime::worker_main(std::env::args().skip(1))
}
