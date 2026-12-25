use std::sync::Arc;

use liquid_core::LocalModel;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub(crate) fn built_in_model() -> Option<Arc<dyn LocalModel>> {
    use liquid_core::ModelInfo;
    use liquid_model_runtime::{Confinement, LlamaModel, Setup, Source, ThisMac, worker_program};

    const BYTES: u64 = 3_707_523_584;
    const GIBIBYTE: u64 = 1 << 30;
    const SHA256: &str = "1e5e5a87dd6903b6d8585331eee94a2f01d5069e369b143e1dceb9de51ba2902";

    let file = "vllm-d3-mini-Q4_K_M.gguf";
    let repository = "https://huggingface.co/ggml-org/vllm-d3-mini-GGUF/resolve";
    let revision = "8b29fd3b87373ea85fa59cc2f26251c1591d771a";
    let program = worker_program(&std::env::current_exe().ok()?).ok()?;
    Some(Arc::new(LlamaModel::new(Setup {
        folder: liquid_channel::support_folder().ok()?.join("Models"),
        source: Source {
            url: format!("{repository}/{revision}/{file}"),
            name: file.into(),
            bytes: BYTES,
            sha256: SHA256.into(),
        },
        info: ModelInfo {
            name: "d3-mini".into(),
            maker: "vLLM Semantic Router".into(),
            license: "Apache 2.0".into(),
            license_url: "https://huggingface.co/vllm-sr/d3-mini/blob/main/LICENSE".into(),
            source: "huggingface.co".into(),
            bytes: BYTES,
            memory: 4 * GIBIBYTE,
            update: None,
            millis_per_row: None,
        },
        least_memory: 16 * GIBIBYTE,
        program,
        confinement: Confinement::Seatbelt,
        memory: Box::new(ThisMac),
        only_https: true,
        rest: Setup::REST,
        look_every: Setup::LOOK_EVERY,
    })))
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
pub(crate) fn built_in_model() -> Option<Arc<dyn LocalModel>> {
    None
}
