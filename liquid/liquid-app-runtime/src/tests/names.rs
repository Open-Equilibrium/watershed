use super::{exchange, load};

fn refused(ui: &str) -> String {
    exchange(&[load("ui.tsx", &[("ui.tsx", ui)])]).remove(0)
}

#[test]
fn a_react_name_that_apps_lack_is_refused_with_what_to_write_instead() {
    let lacking = [
        ("createPortal", "liquid:app", "<dialog>"),
        ("Suspense", "liquid:app", "useQuery"),
        ("useTransition", "liquid:app", "set the state directly"),
        ("PureComponent", "liquid:app", "write a function"),
        ("createRef", "liquid:app", "useRef"),
        ("ReactNode", "liquid:app", "import type"),
        ("useState", "react", "from \"liquid:app\""),
        ("createPortal", "react-dom", "from \"liquid:app\""),
    ];
    for (name, from, hint) in lacking {
        let message = refused(&format!("import {{ {name} }} from \"{from}\";"));
        assert!(message.starts_with("build: ui.tsx:1:"), "{message}");
        assert!(message.contains(hint), "{message}");
    }
    let whole = refused("import React from \"liquid:app\";");
    assert!(whole.contains("import { useState }"), "{whole}");
}

#[test]
fn a_component_of_the_former_app_kit_is_refused_with_the_element_that_replaces_it() {
    let gone = [
        ("Stack", "<div>"),
        ("Row", "<div>"),
        ("Card", "<section>"),
        ("Heading", "<h1>"),
        ("Text", "<p>"),
        ("Button", "<button onClick>"),
        ("TextField", "<input>"),
        ("NumberField", "<input type=\"number\">"),
        ("DateField", "<input type=\"date\">"),
        ("Select", "<select>"),
        ("Checkbox", "<input type=\"checkbox\">"),
        ("Segments", "<input type=\"radio\">"),
        ("Table", "<table>"),
        ("Drawing", "<svg>"),
        ("Rect", "<rect>"),
        ("Circle", "<circle>"),
        ("Line", "<line>"),
        ("Path", "<path>"),
        ("Label", "<text>"),
    ];
    for (name, element) in gone {
        let message = refused(&format!("import {{ {name} }} from \"liquid:app\";"));
        assert!(message.starts_with("build: ui.tsx:1:10"), "{message}");
        assert!(message.contains(&format!("use {element}")), "{message}");
    }
}
