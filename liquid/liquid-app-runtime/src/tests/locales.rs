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

#[test]
fn a_language_or_format_that_apps_lack_says_what_to_write() {
    let lacking = [
        (
            r#"(1).toLocaleString("sw")"#,
            "Apps know the languages ar, ar-EG",
        ),
        (
            r#"(1).toLocaleString("en", { style: "unit", unit: "liter" })"#,
            r#"use "decimal", "percent", "currency""#,
        ),
        (
            r#"new Date(0).toLocaleString("en", { timeZone: "Asia/Tokyo" })"#,
            r#"use "UTC""#,
        ),
        (
            r#"new Date(0).toLocaleString("en", { timeZoneName: "short" })"#,
            "write it beside the date",
        ),
        (
            r#""日本".localeCompare("東京", "ja")"#,
            "sort by a reading written beside them",
        ),
        (
            r#"new Intl.RelativeTimeFormat("en")"#,
            "write the words out",
        ),
        (
            r#"new Intl.NumberFormat("en").formatToParts(1)"#,
            "use format",
        ),
    ];
    for (source, hint) in lacking {
        let answer = shown(source).to_string().replace("\\\"", "\"");
        assert!(
            answer.contains("app.ts:1:") && answer.contains(hint),
            "{source}: {answer}"
        );
    }
}
