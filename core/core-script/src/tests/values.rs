use super::super::load::parse_registry_block;
use super::super::model::{
    BlockIdentity, FlowBlock, FlowValue, MAX_FLOW_VALUE_BYTES, MAX_FLOW_VALUE_DEPTH,
    MAX_FLOW_VALUE_KEY_CHARS, MAX_FLOW_VALUE_MEMBERS, MAX_FLOW_VALUE_NODES, PhaseBlock,
    PhaseTransition, RegistryBlock, ResolvedRegistry, ValueContract, ValueFieldContract,
    ValuePathSegment, ValuePredicate,
};
use super::super::values::{
    predicate_matches, validate_flow_value, validate_flow_value_against_contract,
    validate_predicate_against_contract, validate_value_contract_definition,
};
use super::{test_flow, test_phase};
use std::collections::BTreeMap;

fn identity(id: &str, name: &str) -> BlockIdentity {
    BlockIdentity {
        id: id.to_owned(),
        name: name.to_owned(),
    }
}

fn map<const N: usize>(entries: [(&str, FlowValue); N]) -> FlowValue {
    FlowValue::Map(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect::<BTreeMap<_, _>>(),
    )
}

fn strings(items: &[&str]) -> FlowValue {
    FlowValue::List(
        items
            .iter()
            .map(|item| FlowValue::String((*item).to_owned()))
            .collect(),
    )
}

fn object(fill: char) -> FlowValue {
    FlowValue::SessionObject(format!(
        "session-object:sha256:{}",
        fill.to_string().repeat(64)
    ))
}

fn field(name: &str) -> ValuePathSegment {
    ValuePathSegment::Field {
        field: name.to_owned(),
    }
}

fn condition(path: Vec<ValuePathSegment>, equals: FlowValue) -> ValuePredicate {
    ValuePredicate { path, equals }
}

fn value_field(name: &str, required: bool, value_contract: ValueContract) -> ValueFieldContract {
    ValueFieldContract {
        name: name.to_owned(),
        required,
        value_contract,
    }
}

#[test]
fn m11_runtime_value_contract_covers_every_recursive_shape_and_bound() {
    let exact_depth = (1..MAX_FLOW_VALUE_DEPTH).fold(FlowValue::Boolean(true), |value, _| {
        FlowValue::List(vec![value])
    });
    let members = |count: usize| {
        FlowValue::Map(
            (0..count)
                .map(|index| (format!("field-{index}"), FlowValue::Boolean(true)))
                .collect(),
        )
    };
    let empty_string_bytes = serde_json::to_vec(&FlowValue::String(String::new()))
        .expect("empty string fixture serializes")
        .len();
    let bytes = |extra: usize| {
        FlowValue::String("x".repeat(MAX_FLOW_VALUE_BYTES - empty_string_bytes + extra))
    };
    let key = |count: usize| map([(&"x".repeat(count), FlowValue::Boolean(true))]);

    for value in [
        FlowValue::Boolean(false),
        FlowValue::Integer(i64::MIN.to_string()),
        FlowValue::Integer(i64::MAX.to_string()),
        FlowValue::String("café".to_owned()),
        object('a'),
        map([("nested", strings(&["value"]))]),
        exact_depth.clone(),
        FlowValue::List(vec![FlowValue::Boolean(true); MAX_FLOW_VALUE_MEMBERS]),
        members(MAX_FLOW_VALUE_MEMBERS),
        bytes(0),
        key(MAX_FLOW_VALUE_KEY_CHARS),
    ] {
        validate_flow_value(&value).expect("a value within every bound is valid");
    }
    for value in [
        FlowValue::SessionObject("object:sha256:bad".to_owned()),
        FlowValue::SessionObject(format!("session-object:sha256:{}", "A".repeat(64))),
        FlowValue::SessionObject(format!("session-object:sha256:{}", "a".repeat(63))),
        FlowValue::Integer("+1".to_owned()),
        FlowValue::Integer("01".to_owned()),
        FlowValue::Integer("9223372036854775808".to_owned()),
        FlowValue::String("e\u{301}".to_owned()),
        map([("", FlowValue::Boolean(true))]),
        map([("e\u{301}", FlowValue::Boolean(true))]),
        FlowValue::List(vec![exact_depth]),
        FlowValue::List(vec![FlowValue::Boolean(true); MAX_FLOW_VALUE_MEMBERS + 1]),
        members(MAX_FLOW_VALUE_MEMBERS + 1),
        bytes(1),
        key(MAX_FLOW_VALUE_KEY_CHARS + 1),
    ] {
        assert!(validate_flow_value(&value).is_err(), "{value:?}");
    }

    let remaining_nodes = MAX_FLOW_VALUE_NODES - 1;
    let container_count = remaining_nodes.div_ceil(MAX_FLOW_VALUE_MEMBERS + 1);
    assert!(container_count <= MAX_FLOW_VALUE_MEMBERS);
    let mut leaf_count = remaining_nodes - container_count;
    let mut exact_nodes = (0..container_count)
        .map(|_| {
            let current_leaf_count = leaf_count.min(MAX_FLOW_VALUE_MEMBERS);
            leaf_count -= current_leaf_count;
            FlowValue::List(vec![FlowValue::Boolean(true); current_leaf_count])
        })
        .collect::<Vec<_>>();
    assert_eq!(leaf_count, 0);
    let exact_node_error = validate_flow_value(&FlowValue::List(exact_nodes.clone()))
        .expect_err("the tighter canonical byte limit rejects this exact-node fixture");
    assert!(!exact_node_error.to_string().contains("node count"));
    assert!(exact_node_error.to_string().contains("canonical JSON"));
    let Some(FlowValue::List(final_nodes)) = exact_nodes.iter_mut().find(
        |value| matches!(value, FlowValue::List(nodes) if nodes.len() < MAX_FLOW_VALUE_MEMBERS),
    ) else {
        panic!("node fixture has capacity for one more leaf");
    };
    final_nodes.push(FlowValue::Boolean(true));
    assert!(
        validate_flow_value(&FlowValue::List(exact_nodes))
            .expect_err("one node beyond the limit is rejected")
            .to_string()
            .contains("node count")
    );

    let contract = ValueContract::Map {
        fields: vec![
            value_field(
                "required",
                true,
                ValueContract::Integer {
                    min: Some(-2),
                    max: Some(2),
                },
            ),
            value_field(
                "optional",
                false,
                ValueContract::List {
                    items: Box::new(ValueContract::String {
                        max_length: Some(3),
                    }),
                    max_items: Some(2),
                },
            ),
            value_field("object", true, ValueContract::SessionObject {}),
        ],
    };
    let valid = BTreeMap::from([
        ("required".to_owned(), FlowValue::Integer("2".to_owned())),
        ("optional".to_owned(), strings(&["yes"])),
        ("object".to_owned(), object('a')),
    ]);
    validate_flow_value_against_contract(&FlowValue::Map(valid.clone()), &contract)
        .expect("recursive closed contract accepts matching value");
    for (key, value) in [
        ("required", None),
        ("required", Some(FlowValue::Integer("3".to_owned()))),
        ("optional", Some(strings(&["one", "two", "tri"]))),
        ("optional", Some(strings(&["long"]))),
        ("unexpected", Some(FlowValue::Boolean(true))),
    ] {
        let mut fields = valid.clone();
        match value {
            Some(value) => fields.insert(key.to_owned(), value),
            None => fields.remove(key),
        };
        assert!(
            validate_flow_value_against_contract(&FlowValue::Map(fields), &contract).is_err(),
            "{key}"
        );
    }
    assert!(validate_flow_value_against_contract(&FlowValue::Boolean(true), &contract).is_err());
}

#[test]
fn m11_runtime_value_rejects_adversarial_depth_before_serialization() {
    let mut value = FlowValue::Boolean(true);
    for _ in 0..16_384 {
        value = FlowValue::List(vec![value]);
    }

    validate_flow_value(&value).expect_err("adversarial depth is rejected");
    std::mem::forget(value);
}

#[test]
fn m11_value_contract_and_predicate_definitions_are_closed_and_finite() {
    let mut too_deep = ValueContract::Boolean {};
    for _ in 0..MAX_FLOW_VALUE_DEPTH {
        too_deep = ValueContract::List {
            items: Box::new(too_deep),
            max_items: None,
        };
    }
    for contract in [
        ValueContract::Integer {
            min: Some(2),
            max: Some(1),
        },
        ValueContract::List {
            items: Box::new(ValueContract::Boolean {}),
            max_items: Some(u16::try_from(MAX_FLOW_VALUE_MEMBERS + 1).expect("fixture fits u16")),
        },
        ValueContract::Map {
            fields: vec![value_field("duplicate", true, ValueContract::Boolean {}); 2],
        },
        ValueContract::Map {
            fields: (0..=MAX_FLOW_VALUE_MEMBERS)
                .map(|index| {
                    value_field(&format!("field-{index}"), false, ValueContract::Boolean {})
                })
                .collect(),
        },
        ValueContract::Map {
            fields: vec![value_field("", false, ValueContract::Boolean {})],
        },
        too_deep,
    ] {
        assert!(
            validate_value_contract_definition(&contract).is_err(),
            "{contract:?}"
        );
    }

    let contract = ValueContract::Map {
        fields: vec![value_field(
            "items",
            true,
            ValueContract::List {
                items: Box::new(ValueContract::Map {
                    fields: vec![value_field("approved", true, ValueContract::Boolean {})],
                }),
                max_items: Some(2),
            },
        )],
    };
    let item = |index| {
        vec![
            field("items"),
            ValuePathSegment::Index { index },
            field("approved"),
        ]
    };
    let is_true = |path| condition(path, FlowValue::Boolean(true));
    let approved = is_true(item(0));
    validate_predicate_against_contract(&approved, &contract)
        .expect("nested predicate matches its output contract");
    let value = map([(
        "items",
        FlowValue::List(vec![map([("approved", FlowValue::Boolean(true))])]),
    )]);
    assert!(predicate_matches(&value, &approved).expect("nested predicate evaluates"));

    for (value, path) in [
        (value.clone(), vec![field("missing")]),
        (
            value.clone(),
            vec![field("items"), ValuePathSegment::Index { index: 1 }],
        ),
        (FlowValue::Boolean(true), vec![field("items")]),
    ] {
        assert!(!predicate_matches(&value, &is_true(path)).expect("missing path does not match"));
    }
    for path in [
        item(2),
        item(u16::MAX),
        vec![field("missing")],
        vec![ValuePathSegment::Index { index: 0 }],
        vec![field("items")],
    ] {
        let predicate = is_true(path);
        assert!(
            validate_predicate_against_contract(&predicate, &contract).is_err(),
            "{predicate:?}"
        );
    }
}

#[test]
fn m11_predicates_and_composite_results_match_declared_output_contracts() {
    let invalid_loop = parse_registry_block(
        "invalid-loop-path.yaml",
        "phase: {id: retry-review, name: Retry Review, instruction_refs: [], tool_refs: [], output: {type: boolean}, loop: {max_iterations: 2, until: {path: [{field: approved}], equals: {type: boolean, value: true}}}}",
    )
    .expect_err("loop path must exist in the Phase output contract");
    assert!(invalid_loop.to_string().contains("loop.until"));

    let source = PhaseBlock {
        identity: identity("source", "Source"),
        output: ValueContract::Boolean {},
        ..test_phase()
    };
    let child = PhaseBlock {
        identity: identity("child", "Child"),
        output: ValueContract::Boolean {},
        ..test_phase()
    };
    let composite = PhaseBlock {
        identity: identity("composite", "Composite"),
        phase_refs: vec!["child".to_owned()],
        output: ValueContract::Boolean {},
        result_from: Some("child".to_owned()),
        ..test_phase()
    };
    let flow = FlowBlock {
        phase_refs: vec!["source".to_owned(), "composite".to_owned()],
        transitions: vec![PhaseTransition {
            from_phase_ref: "source".to_owned(),
            to_phase_ref: "composite".to_owned(),
            when: condition(Vec::new(), FlowValue::String("wrong-type".to_owned())),
        }],
        ..test_flow()
    };

    let error = ResolvedRegistry::from_blocks([
        RegistryBlock::Phase(source.clone()),
        RegistryBlock::Phase(child.clone()),
        RegistryBlock::Phase(composite.clone()),
        RegistryBlock::Flow(flow),
    ])
    .expect_err("Transition predicate must match its source output");
    assert!(error.to_string().contains("Transition predicate"));

    let mismatched_composite = PhaseBlock {
        output: ValueContract::String { max_length: None },
        ..composite
    };
    let error = ResolvedRegistry::from_blocks([
        RegistryBlock::Phase(source),
        RegistryBlock::Phase(child),
        RegistryBlock::Phase(mismatched_composite),
        RegistryBlock::Flow(test_flow()),
    ])
    .expect_err("composite output must match its selected child result");
    assert!(error.to_string().contains("output contract"));
}
