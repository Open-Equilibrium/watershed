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

#[test]
fn registry_schema_concrete_blocks_own_full_shapes() {
    let parsed = registry_schema();

    for definition in ["instruction", "flow", "phase", "tool"] {
        let block = &parsed["$defs"][definition];
        assert_eq!(block["additionalProperties"], false, "{definition}");
        assert!(block["properties"]["id"].is_object(), "{definition}");
        assert!(block["properties"]["name"].is_object(), "{definition}");
    }
    assert_eq!(
        parsed["$defs"]["phase"]["properties"]["output"]["$ref"],
        "#/$defs/value_contract"
    );
    assert_eq!(
        parsed["$defs"]["instruction"]["properties"]["parameters"]["items"]["$ref"],
        "#/$defs/instruction_parameter"
    );
}

#[test]
fn registry_schema_ties_tool_kind_to_command_shape() {
    let parsed = registry_schema();
    let tool_rules = parsed["$defs"]["tool"]["allOf"]
        .as_array()
        .expect("tool shape rules");

    assert!(tool_rules.iter().any(|rule| {
        rule["if"]["properties"]["tool_kind"]["const"] == "predefined-command"
            && rule["then"]["properties"]["command"]["$ref"] == "#/$defs/predefined_command"
            && rule["then"]["not"]["anyOf"].is_array()
    }));
    assert!(tool_rules.iter().any(|rule| {
        rule["if"]["properties"]["tool_kind"]["const"] == "own-script"
            && rule["then"]["properties"]["command"]["$ref"] == "#/$defs/own_script_command"
            && rule["then"]["required"].as_array().is_some_and(|items| {
                items.contains(&serde_json::json!("script_runtime"))
                    && items.contains(&serde_json::json!("script_body"))
            })
    }));
}
