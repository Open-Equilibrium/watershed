use crate::api::skills::skills;

const LIQ: &str = "/Users/someone/Library/Application Support/Liquid/bin/liq";

#[test]
fn liquids_skills_name_the_liq_command_where_it_is_installed() {
    let found = skills(LIQ);
    let names: Vec<&str> = found.iter().map(|skill| skill.name.as_str()).collect();
    assert_eq!(names, ["liquid-workspace", "liquid-tables", "liquid-apps"]);
    for skill in &found {
        let [file] = skill.files.as_slice() else {
            panic!("one file in {}", skill.name);
        };
        assert_eq!(file.name, "SKILL.md");
        assert!(file.text.contains(LIQ));
        assert!(!file.text.contains("{{LIQ}}"));
    }
}
