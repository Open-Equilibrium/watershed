use crate::css::places::Places;
use oxc_allocator::Allocator;
use oxc_ast::{
    AstKind,
    ast::{
        JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild, JSXElementName,
        JSXExpression,
    },
};
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub struct Written {
    pub place: String,
    pub tag: String,
    pub known: Map<String, Value>,
    pub named: Vec<String>,
}

fn literal(value: Option<&JSXAttributeValue>) -> Option<Value> {
    match value {
        None => Some(json!(true)),
        Some(JSXAttributeValue::StringLiteral(text)) => Some(json!(text.value.as_str())),
        Some(JSXAttributeValue::ExpressionContainer(held)) => match &held.expression {
            JSXExpression::StringLiteral(text) => Some(json!(text.value.as_str())),
            JSXExpression::NumericLiteral(number) => Some(json!(number.value)),
            JSXExpression::BooleanLiteral(truth) => Some(json!(truth.value)),
            _ => None,
        },
        Some(_) => None,
    }
}

fn read(path: &str, source: &str, found: &mut Vec<Written>) {
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(path).unwrap_or_default();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    let semantic = SemanticBuilder::new()
        .with_build_nodes(true)
        .build(&parsed.program)
        .semantic;
    let places = Places::new(path, source);
    for node in semantic.nodes().iter() {
        let AstKind::JSXElement(jsx) = node.kind() else {
            continue;
        };
        let element = &jsx.opening_element;
        let JSXElementName::Identifier(tag) = &element.name else {
            continue;
        };
        let (mut known, mut named) = (Map::new(), Vec::new());
        for item in &element.attributes {
            let JSXAttributeItem::Attribute(attribute) = item else {
                continue;
            };
            let name = match &attribute.name {
                JSXAttributeName::Identifier(name) => name.name.to_string(),
                JSXAttributeName::NamespacedName(name) => {
                    format!("{}:{}", name.namespace.name, name.name.name)
                }
            };
            match literal(attribute.value.as_ref()) {
                Some(value) => _ = known.insert(name, value),
                None => named.push(name),
            }
        }
        let visible =
            |child: &&JSXChild| !matches!(child, JSXChild::Text(t) if t.value.trim().is_empty());
        if tag.name == "mfrac" && jsx.children.iter().filter(visible).count() == 2 {
            named.push("children".into());
        }
        found.push(Written {
            place: places.of(element.span.start as usize),
            tag: tag.name.to_string(),
            known,
            named,
        });
    }
}

pub fn elements(files: &BTreeMap<String, String>) -> Vec<Written> {
    let mut found = Vec::new();
    for (path, source) in files.iter().filter(|(path, _)| path.ends_with(".tsx")) {
        read(path, source, &mut found);
    }
    found
}
