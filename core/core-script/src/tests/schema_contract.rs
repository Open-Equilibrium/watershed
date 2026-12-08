use super::registry_schema;

#[test]
fn registry_schema_is_checked_in_json() {
    let parsed = registry_schema();

    assert_eq!(
        parsed["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert_eq!(
        parsed["$id"],
        "https://open-equilibrium.org/watershed/schemas/script/v0/registry-block.schema.json"
    );
    assert_eq!(
        parsed["$defs"]["block_id"]["not"]["pattern"],
        "^(con|prn|aux|nul|com[1-9]|lpt[1-9])$"
    );
}
