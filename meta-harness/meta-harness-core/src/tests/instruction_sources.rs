use super::{Dir, put};
use crate::instruction_sources::{find, record, since_start};
use crate::store::Store;
use crate::{Blocks, InstructionOrigin};

#[test]
fn a_thread_marks_each_instruction_source_that_changed_since_its_start() {
    let dir = Dir::new();
    let store = Store::open(&dir.join("meta-harness.sqlite")).unwrap();
    let new = super::agents::new_agent(crate::Permissions::Auto);
    let agent = crate::agents::create(&store.db(), &dir, &new, "thread-1").unwrap();
    let blocks = |rules: &[(&str, &str)]| Blocks {
        instructions: rules
            .iter()
            .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()))
            .collect(),
        ..Default::default()
    };
    let repo = dir.join("repo");
    put(repo.join("AGENTS.md"), "Test first.");
    let seen_in = |folder: &str, blocks: &Blocks| {
        let found = find(blocks, &repo, Some(&agent));
        let sources = since_start(&store.db(), "thread-1", folder, found).unwrap();
        let told = |source: crate::InstructionSource| (source.origin, source.name, source.changed);
        sources.into_iter().map(told).collect::<Vec<_>>()
    };
    let seen = |blocks: &Blocks| seen_in("repo", blocks);
    let list = |sources: &[(InstructionOrigin, &str, bool)]| -> Vec<_> {
        let owned =
            |(origin, name, changed): &(_, &str, _)| (*origin, (*name).to_owned(), *changed);
        sources.iter().map(owned).collect()
    };
    use InstructionOrigin::{Agent, EveryAgent, Project};
    let start = blocks(&[("rules", "Be brief."), ("tone", "Be kind.")]);
    let own = (Agent, "instructions.md");
    let unmarked = list(&[
        (EveryAgent, "rules", false),
        (EveryAgent, "tone", false),
        (Project, "AGENTS.md", false),
        (own.0, own.1, false),
    ]);
    let found = find(&start, &repo, Some(&agent));
    record(&store.db(), "thread-1", "repo", &found).unwrap();
    assert_eq!(seen(&start), unmarked);
    put(repo.join("CLAUDE.md"), "@AGENTS.md");
    crate::agents::write_instructions(&agent, "Screen applicants.").unwrap();
    let edited = blocks(&[("rules", "Be precise."), ("tone", "Be kind.")]);
    assert_eq!(
        seen(&edited),
        list(&[
            (EveryAgent, "rules", true),
            (EveryAgent, "tone", false),
            (Project, "AGENTS.md", false),
            (Project, "CLAUDE.md", true),
            (own.0, own.1, true),
        ])
    );
    let moved = seen_in("worktree", &edited);
    assert!(
        moved.iter().all(|(_, _, changed)| !changed),
        "a thread's worktree has files of its own"
    );
}
