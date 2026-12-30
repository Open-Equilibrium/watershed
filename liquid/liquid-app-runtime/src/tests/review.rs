use super::{BARE, exchange_values, load};
use serde_json::{Value, json};

fn reviewed(ui: &str, css: &str) -> (Vec<String>, Vec<String>) {
    let source = format!("{ui}\nimport \"./look.css\";");
    let files = [
        ("app.ts", BARE),
        ("ui.tsx", source.as_str()),
        ("look.css", css),
    ];
    let loaded = load("app.ts", &files);
    let sources = loaded["files"].clone();
    let seen = exchange_values(&[
        loaded,
        json!({"op": "open_view", "view": 1}),
        json!({"op": "review", "view": 1, "files": sources}),
    ]);
    assert_eq!(seen[1]["status"], "value", "{}", seen[1]);
    let told = |name: &str| {
        let told = seen[2]["value"][name].as_array();
        let told = told.unwrap_or_else(|| panic!("no {name} in {}", seen[2]));
        let told = told.iter().filter_map(Value::as_str);
        told.map(str::to_owned).collect()
    };
    (told("errors"), told("notes"))
}

#[test]
fn an_element_that_no_drawn_branch_shows_is_still_refused_at_its_line() {
    let ui = "const Later = () => <p><b inert>x</b></p>;
export default function View({ late = false }) {
  if (late) return <video src=\"x\" />;
  return <main>
    {late && <input type=\"image\" />}
    {late && <a href=\"#a\" download={late}>x</a>}
    {late && <mfrac />}
    {late && <Later />}
    {late ? <circle r={2} fill=\"none\" /> : <p {...{}} title=\"t\">fine</p>}
  </main>;
}";
    let (errors, _) = reviewed(ui, "");
    let found = [
        ("ui.tsx:1:24: <b> has no prop inert", "className"),
        ("ui.tsx:3:20: <video> is not supported", "<canvas>"),
        ("ui.tsx:5:14: <input type=\"image\">", "<button>"),
        ("ui.tsx:6:14: <a> has no prop download", "saves no files"),
        ("ui.tsx:7:14: <mfrac> is not supported", "inline-grid"),
    ];
    assert_eq!(errors.len(), found.len(), "{errors:?}");
    for (error, (start, hint)) in errors.iter().zip(found) {
        assert!(error.starts_with(start) && error.contains(hint), "{error}");
    }
}

#[test]
fn what_a_screen_reader_could_not_name_is_noted() {
    let named = "export default () => <main>
  <label>Name <input /></label><label htmlFor=\"day\">Day</label><input id=\"day\" type=\"date\" />
  <input aria-label=\"Find\" /><input placeholder=\"Find\" /><input type=\"submit\" /><select title=\"Kind\" />
  <button><svg aria-label=\"Close\" /></button><button>Go</button><a href=\"#x\">there</a>
  <canvas aria-hidden draw={() => {}} /><canvas aria-label=\"Game\" draw={() => {}} /><svg />
  <div aria-hidden=\"true\"><button /></div><label>Pick <input type=\"file\" hidden /></label>
  <h2 id=\"what\" hidden>Weight</h2><input aria-labelledby=\"nowhere what\" /><button aria-labelledby=\"what\" />
</main>;";
    assert_eq!(reviewed(named, "").1, Vec::<String>::new());
    let nameless = "export default () => <main>
  <input type=\"date\" className=\"due\" /><label><textarea /></label>
  <button className=\"x\"><svg /></button><a href=\"#x\" />
  <canvas draw={() => {}} /><svg role=\"img\" />
  <input id=\"gone\" aria-labelledby=\"nowhere empty\" /><i id=\"empty\" />
</main>;";
    let (_, notes) = reviewed(nameless, "");
    let found = [
        (
            "3 elements have no label",
            "<input type=\"date\" className=\"due\">",
        ),
        ("2 elements have no words", "<button className=\"x\">"),
        ("2 elements have no name", "<canvas>"),
    ];
    assert_eq!(notes.len(), found.len(), "{notes:?}");
    for (note, (start, part)) in notes.iter().zip(found) {
        assert!(note.starts_with(start) && note.contains(part), "{note}");
    }
}

#[test]
fn poor_contrast_is_noted_for_light_and_dark_where_the_ground_is_known() {
    let ui = "export default () => <main>
  <p className=\"pale\">Pale words</p><h1 className=\"pale\">Large words</h1><p>Plain words</p>
  <div className=\"glow\"><p className=\"pale\">On a gradient</p></div>
  <div className=\"stack\"><i className=\"back\" /><p className=\"pale\">On a layer</p></div>
  <div className=\"stack\"><i className=\"back away\" /><p className=\"faint\">Under nothing</p></div>
  <button className=\"pale\" disabled>Off</button><p className=\"night\">Themed words</p>
</main>;";
    let css = "main { background: #fff } .pale { color: #8a8a8a } h1 { font-size: 40px }
      .glow { background: linear-gradient(red, blue) }
      .stack { position: relative } .back { position: absolute; inset: 0; background: #000 }
      .away { display: none } .faint { color: #999 }
      .night { color: #333; background: #fff }
      @media (prefers-color-scheme: dark) { main { background: #111; color: #eee } .night { background: #222 } }";
    let (_, notes) = reviewed(ui, css);
    assert_eq!(notes.len(), 2, "{notes:?}");
    let has = |note: &str, parts: &[&str]| parts.iter().all(|part| note.contains(part));
    assert!(
        has(
            &notes[0],
            &[
                "in light",
                "“Pale words” #8a8a8a on #ffffff is 3.5:1",
                "4.5:1"
            ]
        ),
        "{notes:?}"
    );
    assert!(
        has(&notes[1], &["in dark", "“Themed words” #333333 on #222222"]),
        "{notes:?}"
    );
    assert!(!notes.concat().contains("Large"), "{notes:?}");
    assert!(notes[0].contains("“Under nothing”"), "{notes:?}");
}

#[test]
fn a_value_that_a_control_does_not_write_out_has_no_contrast() {
    let ui = "export default () => <main>
  <input aria-label=\"a\" type=\"range\" value=\"7\" /><input aria-label=\"b\" type=\"color\" value=\"#123456\" />
  <input aria-label=\"c\" type=\"checkbox\" value=\"on\" /><input aria-label=\"d\" type=\"radio\" value=\"one\" />
  <input type=\"hidden\" value=\"held\" /><input aria-label=\"e\" type=\"number\" value=\"42\" />
</main>;";
    let css = "main { background: #fff } input { color: #fff; background: #fff }";
    let (_, notes) = reviewed(ui, css);
    assert_eq!(notes.len(), 2, "{notes:?}");
    for note in &notes {
        assert!(note.contains("“42”") && !note.contains(';'), "{note}");
    }
}

#[test]
fn a_draft_is_checked_in_the_colours_of_liquid() {
    let ui = "export default () => <main><p>Plain words</p></main>;";
    let css = "p { color: var(--liquid-background) } main { background: var(--liquid-surface) }";
    let (_, notes) = reviewed(ui, css);
    let tokens = include_str!("../../../app/lib/src/theme/tokens.g.dart");
    for (note, theme) in notes.iter().zip(["light", "dark"]) {
        let start = tokens.find(&format!("const {theme} = WsPalette(")).unwrap();
        let token = |name: &str| {
            let from = tokens[start..].split_once(&format!(" {name}: Color(0xFF"));
            format!("#{}", from.unwrap().1[..6].to_lowercase())
        };
        let pair = format!("{} on {}", token("card"), token("surface"));
        assert!(note.contains(&pair), "{note} without {pair}");
    }
    assert_eq!(notes.len(), 2, "{notes:?}");
}

#[test]
fn a_file_of_many_elements_on_one_line_is_reviewed_in_time() {
    let ui = format!(
        "export default () => <main>{{false && <>{}<video /></>}}</main>;",
        format!("<b>{}</b>", "<i/>".repeat(500)).repeat(40)
    );
    let start = std::time::Instant::now();
    let (errors, _) = reviewed(&ui, "");
    assert!(errors[0].starts_with("ui.tsx:1:80"), "{errors:?}");
    let took = start.elapsed();
    assert!(took < std::time::Duration::from_secs(30), "{took:?}");
}

#[test]
fn a_module_named_after_a_stylesheet_is_a_module_and_a_type_brings_no_styles() {
    let view = "import theme from \"./theme.css\";
import type { Kind } from \"./kind\";
const kind: Kind = \"a\";
export default () => <main title={kind}>{theme.word}</main>;";
    let mut files = vec![
        ("app.ts", BARE),
        ("ui.tsx", view),
        ("theme.css.ts", "export default { word: \"calm\" };"),
        ("kind.ts", "export type Kind = \"a\";"),
    ];
    let open = json!({"op": "open_view", "view": 1});
    let seen = exchange_values(&[load("app.ts", &files), open]);
    assert!(seen[1].to_string().contains("calm"), "{}", seen[1]);
    files[3].1 = "import \"./look.css\"; export type Kind = \"a\";";
    files.push(("look.css", "main { color: red }"));
    let seen = exchange_values(&[load("app.ts", &files)]);
    assert!(
        seen[0].to_string().contains("no file imports it"),
        "{}",
        seen[0]
    );
}

#[test]
fn a_stylesheet_brings_the_stylesheets_it_imports_before_its_own_rules() {
    let view = "import \"./looks/a.css\"; import \"./b.css\"; export default () => <main />;";
    let seen = |a: &str, b: &str, base: &str| {
        let files = [
            ("app.ts", BARE),
            ("ui.tsx", view),
            ("looks/a.css", a),
            ("b.css", b),
            ("base.css", base),
            ("odd.css.ts", ""),
        ];
        let open = json!({"op": "open_view", "view": 1});
        exchange_values(&[load("app.ts", &files), open])
    };
    let look = |a: &str, b: &str, base: &str| {
        let seen = seen(a, b, base);
        let made = &seen[1]["value"];
        let main = made["children"][0]["s"].as_u64().unwrap_or_default() as usize;
        let look = &made["css"]["styles"][main];
        assert!(look.is_object(), "{seen:?}");
        [&look["color"], &look["top"], &look["left"]].map(ToString::to_string)
    };
    let base = "main { color: red; top: 1px; left: 1px }";
    let a = "@charset \"utf-8\"; /* x */ @import \"../base.css\"; main { color: blue; top: 2px }";
    assert_eq!(look(a, "", base), ["\"#0000ffff\"", "2.0", "1.0"]);
    let b = "@import url(base.css); main { left: 3px }";
    assert_eq!(look(a, b, base), ["\"#ff0000ff\"", "1.0", "3.0"]);
    let round = "@import './b.css'; main { color: lime }";
    assert_eq!(look(a, b, round)[2], "3.0");
    let late = "main { left: 3px } @import \"./base.css\";";
    assert_eq!(look(a, late, base), ["\"#0000ffff\"", "2.0", "3.0"]);
    for (b, part) in [
        (
            "\n@import \"./none.css\";",
            "b.css:2:1: './none.css' is not an App file",
        ),
        ("@import \"./odd.css\";", "'./odd.css' is not an App file"),
    ] {
        let told = seen(a, b, base)[0].to_string();
        assert!(told.contains(part), "{told}");
    }
}

#[test]
fn a_long_chain_of_imported_stylesheets_ends() {
    let mut files = vec![
        ("app.ts".to_owned(), BARE.to_owned()),
        (
            "ui.tsx".to_owned(),
            "import \"./0.css\"; export default () => <main />;".to_owned(),
        ),
    ];
    let last = 20_000;
    for at in 0..last {
        files.push((
            format!("{at}.css"),
            format!("@import \"./{}.css\";", at + 1),
        ));
    }
    files.push((
        format!("{last}.css"),
        "@import \"./0.css\"; main { top: 7px }".to_owned(),
    ));
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let seen = exchange_values(&[
        load("app.ts", &files),
        json!({"op": "open_view", "view": 1}),
    ]);
    let made = &seen[1]["value"]["css"]["styles"];
    assert!(made.to_string().contains("\"top\":7.0"), "{}", seen[0]);
}
