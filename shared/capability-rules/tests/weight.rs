use std::collections::BTreeMap;

pub type Texts = BTreeMap<String, String>;

pub const WEIGHT: usize = 251;

pub fn weighed() -> (Texts, BTreeMap<String, Texts>, Texts) {
    let texts = |items: [(&str, &str); 2]| {
        let owned = |(name, text): (&str, &str)| (name.to_owned(), text.to_owned());
        items.map(owned).into()
    };
    let skill = "---\nname: notes\ndescription: Notes.\n---\n\nRead.\n";
    let files = [("SKILL.md", skill), ("scripts/check.py", "print(\"ok\")\n")];
    let server = "{\"url\":\"https://wiki.example\",\"headers\":{\"Key\":null}}";
    (
        texts([("General", "Say \"hi\".\n"), ("Tone", "Be brief.\n")]),
        [("notes".to_owned(), texts(files))].into(),
        texts([("mail", "{\"command\":\"mail\"}"), ("wiki", server)]),
    )
}
