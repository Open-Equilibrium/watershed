use crate::{AppError, MAX_VIEW_BYTES, MAX_VIEW_NODES, MAX_VIEW_TIMERS, error::limit};
use serde_json::Value;

pub fn check(tree: &Value) -> Result<(), AppError> {
    if count_nodes(tree) > MAX_VIEW_NODES {
        return Err(limit(format!(
            "the App view has more than {MAX_VIEW_NODES} nodes; show fewer rows at a time and add a button for the next ones"
        )));
    }
    if tree["timers"].as_array().map_or(0, Vec::len) > MAX_VIEW_TIMERS {
        return Err(limit(format!(
            "the App view uses useInterval more than {MAX_VIEW_TIMERS} times"
        )));
    }
    if tree.to_string().len() > MAX_VIEW_BYTES {
        return Err(limit(format!(
            "the App view is over {MAX_VIEW_BYTES} bytes"
        )));
    }
    Ok(())
}

fn children(node: &Value) -> impl Iterator<Item = &Value> {
    node["children"].as_array().into_iter().flatten()
}

fn count_nodes(node: &Value) -> usize {
    1 + children(node)
        .filter(|child| child.is_object())
        .map(count_nodes)
        .sum::<usize>()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    #[test]
    fn a_view_has_bounds_for_its_nodes_timers_and_bytes() {
        let refused = |view: Value, refusal: &str| {
            let error = super::check(&view).expect_err(refusal);
            assert!(error.message().starts_with(refusal), "{refusal}: {error}");
        };
        let nodes = |count| json!({"type": "div", "children": vec![json!({}); count]});
        assert!(super::check(&nodes(crate::MAX_VIEW_NODES - 1)).is_ok());
        refused(
            nodes(crate::MAX_VIEW_NODES),
            "the App view has more than 2000 nodes; show fewer rows",
        );
        let timers = vec![json!([1, 50]); crate::MAX_VIEW_TIMERS + 1];
        let busy = json!({"type": "div", "timers": timers});
        refused(busy, "the App view uses useInterval more than");
        let heavy = json!({"type": "p", "children": ["a".repeat(crate::MAX_VIEW_BYTES)]});
        refused(heavy, "the App view is over");
    }
}
