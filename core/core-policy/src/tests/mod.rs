mod artifact;
mod compile;

use std::path::Path;

fn fixture_registry(fixture: &str, flow_ref: &str) -> core_script::ResolvedRegistry {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../flow-agent/fixtures")
        .join(fixture);
    core_script::load_flow_registry_from_root(&workspace, Path::new("registry"), flow_ref)
        .expect("fixture registry loads")
}
