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
        ("Label", "liquid:app", "use <text>"),
    ];
    for (name, from, hint) in lacking {
        let message = refused(&format!("import {{ {name} }} from \"{from}\";"));
        assert!(message.starts_with("build: ui.tsx:1:"), "{message}");
        assert!(message.contains(hint), "{message}");
    }
    let whole = refused("import React from \"liquid:app\";");
    assert!(whole.contains("import { useState }"), "{whole}");
}
