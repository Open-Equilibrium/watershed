use super::{call, exchange_values, load};
use serde_json::{Value, json};

const RECORDED: &str = include_str!("locales.json");

fn shown(source: &str) -> Value {
    let app = format!(
        "import {{ app }} from \"liquid:app\"; void app; export const shown = () => {source};"
    );
    exchange_values(&[load("app.ts", &[("app.ts", &app)]), call("shown")]).remove(1)
}

#[test]
fn numbers_dates_and_orders_are_as_in_chromium() {
    let recorded: Vec<(String, String)> = serde_json::from_str(RECORDED).unwrap();
    let samples: Vec<&str> = recorded.iter().map(|(sample, _)| sample.as_str()).collect();
    let expected: Vec<&str> = recorded.iter().map(|(_, text)| text.as_str()).collect();
    let answer = shown(&format!("[{}]", samples.join(",\n")));
    assert_eq!(
        answer,
        json!({ "status": "value", "value": expected }),
        "{answer}"
    );
}
