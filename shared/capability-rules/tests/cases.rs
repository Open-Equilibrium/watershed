use std::collections::BTreeMap;

pub type Skills = BTreeMap<String, BTreeMap<String, String>>;

fn front(lines: &str) -> String {
    format!("---\n{lines}\n---\n\nDo it.\n")
}

fn skill(name: &str, files: &[(&str, &str)]) -> (String, BTreeMap<String, String>) {
    let own = [("SKILL.md", front(&format!("name: {name}")))];
    let own = own.map(|(path, text)| (path.to_owned(), text));
    let files = files.iter();
    let files = files.map(|(path, text)| ((*path).to_owned(), (*text).to_owned()));
    (name.to_owned(), own.into_iter().chain(files).collect())
}

pub fn cases() -> Vec<(Skills, Option<&'static str>)> {
    let one = |files: &[(&str, &str)]| Skills::from([skill("review", files)]);
    let head = |lines: &str| one(&[("SKILL.md", &front(lines))]);
    let named = |names: &[&str]| {
        names
            .iter()
            .map(|name| skill(name, &[]))
            .collect::<Skills>()
    };
    let many = |count: usize| {
        let skills = (0..count).map(|at| skill(&format!("skill-{at}"), &[]));
        skills.collect::<Skills>()
    };
    let files = |count: usize| {
        let paths: Vec<String> = (1..count).map(|at| format!("notes/{at}.txt")).collect();
        let files: Vec<(&str, &str)> = paths.iter().map(|path| (path.as_str(), "x")).collect();
        one(&files)
    };
    let full = "x".repeat(256 * 1024);
    let heavy: Vec<String> = (0..33).map(|at| format!("{at}.txt")).collect();
    let heavy: Vec<(&str, &str)> = heavy.iter().map(|path| (path.as_str(), &*full)).collect();
    let mut shared = named(&["review"]);
    shared.extend([skill(
        "other",
        &[("SKILL.md", &front("name: \"Review\" # mine"))],
    )]);
    let mut bare = one(&[("README.md", "x")]);
    bare.values_mut().for_each(|files| {
        files.remove("SKILL.md");
    });
    vec![
        (named(&["review", "Deploy_2"]), None),
        (named(&[&"n".repeat(64)]), None),
        (one(&[("scripts/check.py", "x"), ("a.md", "x")]), None),
        (one(&[("notes.txt", &full)]), None),
        (head("name: Deploy\ndescription: Ships it."), None),
        (head(&format!("description: {}", "ä".repeat(1024))), None),
        (many(256), None),
        (files(256), None),
        (named(&["review it"]), Some("review it")),
        (named(&[&"n".repeat(65)]), Some("nnn")),
        (named(&["Review", "review"]), Some("Review")),
        (shared, Some("other")),
        (bare, Some("SKILL.md")),
        (head("name: deploy it"), Some("deploy it")),
        (head("name: >-"), Some(">-")),
        (
            head(&format!("description: {}", "x".repeat(1025))),
            Some("1024"),
        ),
        (one(&[("../up.py", "x")]), Some("../up.py")),
        (one(&[("/etc/x", "x")]), Some("/etc/x")),
        (one(&[(".hidden", "x")]), Some(".hidden")),
        (one(&[("notes.md.", "x")]), Some("notes.md.")),
        (one(&[("skill.md", "x")]), Some("skill.md")),
        (one(&[("a.py", "x"), ("A.py", "x")]), Some("A.py")),
        (one(&[("a", "x"), ("A/b", "x")]), Some("A/b")),
        (one(&[("notes.txt", "a\0b")]), Some("notes.txt")),
        (
            one(&[("notes.txt", &(full.clone() + "x"))]),
            Some("notes.txt"),
        ),
        (many(257), Some("256")),
        (files(257), Some("256")),
        (one(&heavy), Some("8 MiB")),
    ]
}

pub fn called_by_name() -> [(&'static str, bool); 9] {
    [
        ("disable-model-invocation: true", true),
        ("disable-model-invocation:true", true),
        ("disable-model-invocation: 'Yes' # mine", true),
        ("\"disable-model-invocation\": 1", true),
        ("disable-model-invocation:", false),
        ("disable-model-invocation: false # true", false),
        ("disable-model-invocation: truely", false),
        ("metadata:\n  disable-model-invocation: true", false),
        ("# disable-model-invocation: true", false),
    ]
}
