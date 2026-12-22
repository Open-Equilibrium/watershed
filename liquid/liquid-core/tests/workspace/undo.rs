use std::collections::{BTreeMap, HashSet};

use liquid_core::{
    ActionId, Actor, BlockId, BlockKind, Cell, Changed, FieldKind, Found, Mutation, Operation,
    Origin, PageId, Request, SectionEdit, Template, TextMark, TextStyle, ViewId,
};

use super::texts;
use crate::common::*;

#[test]
fn a_value_in_a_section_shows_the_sum_after_an_undo_beside_an_agent() {
    let (mut workspace, _, page) = private_page("Trip");
    let (table, _) = table(&mut workspace, &page, "Costs");
    let amount = field(&mut workspace, &table, "Amount", FieldKind::Number);
    let rows = [row(&mut workspace, &table), row(&mut workspace, &table)];
    let (block, view) = section(&mut workspace, &page, None, "Spent: ");
    let agent = scribe(&mut workspace, Template::CanManage);
    let edit = Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![SectionEdit::Value {
            at: 8,
            formula: format!("SUM({{{table}.{amount}}})"),
        }],
    };
    apply(&mut workspace, edit).unwrap();
    set_cell(
        &mut workspace,
        &table,
        &rows[0],
        &amount,
        Cell::Number(100.0),
    );
    set_cell(
        &mut workspace,
        &table,
        &rows[0],
        &amount,
        Cell::Number(300.0),
    );
    let request = Request {
        actor: agent,
        origin: Origin::Cli,
        mutation: Mutation::SetCell {
            block: table.clone(),
            row: rows[1].clone(),
            field: amount.clone(),
            value: Cell::Number(7.0),
        },
    };
    workspace.apply(request).unwrap();
    let shows = |workspace: &mut Workspace, spent: &str| {
        let shown = paragraphs(workspace, &page, &block).unwrap();
        assert_eq!(shown, [format!("Spent: {spent}")]);
        let hits = workspace.search(spent, Found::Text, 10).unwrap();
        assert_eq!(hits.len(), 1, "{spent} is found");
    };
    shows(&mut workspace, "307");
    let undone = workspace.undo(&owner()).unwrap().unwrap();
    shows(&mut workspace, "107");
    let changed = Changed::Block(page.clone(), block.clone());
    assert!(undone.changed.contains(&changed));
    workspace.redo(&owner()).unwrap().unwrap();
    shows(&mut workspace, "307");
    let remove = Mutation::RemoveView {
        page: page.clone(),
        view,
    };
    apply(&mut workspace, remove).unwrap();
    workspace.undo(&owner()).unwrap().unwrap();
    set_cell(&mut workspace, &table, &rows[1], &amount, Cell::Number(8.0));
    shows(&mut workspace, "308");
    apply(&mut workspace, Mutation::DeletePage { page: page.clone() }).unwrap();
    set_cell(&mut workspace, &table, &rows[1], &amount, Cell::Number(9.0));
    let hits = workspace.search("309", Found::Text, 10).unwrap();
    assert!(hits.is_empty(), "a deleted Page is not found");
}

struct Steps(u64);

impl Steps {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, end: usize) -> usize {
        self.next() as usize % end.max(1)
    }

    fn of<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        &all[self.below(all.len())]
    }
}

struct Written {
    workspace: Workspace,
    page: PageId,
    agent: Actor,
    steps: Steps,
    fresh: u32,
}

const STYLES: [TextStyle; 4] = [
    TextStyle::Paragraph,
    TextStyle::Bullet,
    TextStyle::Quote,
    TextStyle::Heading(2),
];

const AGENT: u32 = 0x4E00;

impl Written {
    fn new(seed: u64) -> Self {
        let (mut workspace, _, page) = private_page("Trip");
        let (_, first) = section(&mut workspace, &page, None, "one two\nthree 🏖 four");
        section(&mut workspace, &page, Some(&first), "five\nsix seven");
        let agent = scribe(&mut workspace, Template::CanManage);
        Self {
            workspace,
            page,
            agent,
            steps: Steps(seed),
            fresh: 0,
        }
    }

    fn shown(&mut self) -> String {
        let views = self.workspace.views(&self.page, 0, usize::MAX).unwrap();
        let mut shown = String::new();
        for view in views {
            let section = self.workspace.section(&self.page, &view.block).unwrap();
            let code = self.workspace.code(&self.page, &view.block).unwrap();
            shown.push_str(&format!("{view:?} {section:?} {code:?}\n"));
        }
        shown
    }

    fn text(&mut self) -> String {
        let views = self.workspace.views(&self.page, 0, usize::MAX).unwrap();
        let mut text = Vec::new();
        for view in views {
            text.extend(
                paragraphs(&mut self.workspace, &self.page, &view.block).unwrap_or_default(),
            );
            let code = self.workspace.code(&self.page, &view.block).unwrap();
            text.extend(code.map(|code| code.text));
        }
        text.join("\n")
    }

    fn sections(&mut self) -> Vec<(BlockId, ViewId)> {
        let views = self.workspace.views(&self.page, 0, usize::MAX).unwrap();
        views
            .into_iter()
            .filter(|view| view.kind == BlockKind::Section)
            .map(|view| (view.block, view.id))
            .collect()
    }

    fn units(&mut self, block: &BlockId) -> (Vec<usize>, Vec<usize>, usize) {
        let mut places = Vec::new();
        let mut markers = Vec::new();
        let mut at = 0;
        for text in paragraphs(&mut self.workspace, &self.page, block).unwrap() {
            markers.push(at);
            at += 1;
            for unit in text.chars() {
                places.push(at);
                at += unit.len_utf16();
            }
            places.push(at);
        }
        (places, markers, at)
    }

    fn word(&mut self, from: u32) -> String {
        let length = 1 + self.steps.below(3);
        (0..length)
            .map(|_| {
                self.fresh += 1;
                char::from_u32(from + self.fresh).unwrap()
            })
            .collect()
    }

    fn mark(&mut self) -> TextMark {
        let marks = [
            TextMark::Bold,
            TextMark::Italic,
            TextMark::Code,
            TextMark::Link("https://a.example".into()),
            TextMark::Link("https://b.example".into()),
        ];
        self.steps.of(&marks).clone()
    }

    fn edit(&mut self, block: &BlockId) -> SectionEdit {
        let (places, markers, _) = self.units(block);
        let (one, two) = (*self.steps.of(&places), *self.steps.of(&places));
        let (start, end) = (one.min(two), one.max(two));
        let near = places
            .iter()
            .copied()
            .find(|place| *place > start)
            .unwrap_or(start);
        let style = *self.steps.of(&STYLES);
        match self.steps.below(15) {
            0..=3 => SectionEdit::Splice {
                at: start,
                delete: 0,
                insert: self.word(0x3400),
            },
            4 => SectionEdit::Splice {
                at: start,
                delete: near - start,
                insert: String::new(),
            },
            5 => SectionEdit::Splice {
                at: start,
                delete: end - start,
                insert: String::new(),
            },
            6 => SectionEdit::Splice {
                at: start,
                delete: end - start,
                insert: self.word(0x3400),
            },
            7 => SectionEdit::Insert {
                at: start,
                text: self.word(0x3400),
                marks: vec![self.mark()],
            },
            8 | 9 => SectionEdit::Split { at: start, style },
            10 => SectionEdit::Style {
                at: *self.steps.of(&markers),
                style,
            },
            11 => SectionEdit::Indent {
                at: *self.steps.of(&markers),
                level: self.steps.below(4) as u8,
            },
            12 => SectionEdit::Mark {
                start,
                end,
                mark: self.mark(),
            },
            13 => SectionEdit::Unmark {
                start,
                end,
                mark: self.mark(),
            },
            _ => SectionEdit::Clear { start, end },
        }
    }

    fn step(&mut self, across: bool) -> Option<Mutation> {
        let page = self.page.clone();
        let sections = self.sections();
        if sections.is_empty() {
            return Some(Mutation::AddSection {
                page,
                after: None,
                text: self.word(0x3400),
                id: None,
            });
        }
        let (block, view) = self.steps.of(&sections).clone();
        let (_, markers, _) = self.units(&block);
        let at = *self.steps.of(&markers);
        let kind = if across { self.steps.below(26) } else { 0 };
        Some(match kind {
            18 | 19 => Mutation::BreakSection {
                page,
                view,
                at,
                id: None,
            },
            20 | 21 => Mutation::JoinSection { page, view },
            22 => Mutation::MoveViews {
                page,
                first: view.clone(),
                last: view,
                after: None,
            },
            23 => Mutation::RemoveView { page, view },
            24 => Mutation::TurnIntoCode {
                page,
                view,
                at,
                id: None,
            },
            25 => {
                let views = self.workspace.views(&page, 0, usize::MAX).unwrap();
                let code = views
                    .into_iter()
                    .find(|view| view.kind == BlockKind::Code)?;
                Mutation::TurnIntoText {
                    page,
                    block: code.block,
                }
            }
            _ => {
                let mut edits = vec![self.edit(&block)];
                if self.steps.below(4) == 0 && matches!(edits[0], SectionEdit::Mark { .. }) {
                    edits.push(self.edit(&block));
                }
                Mutation::EditSection { page, block, edits }
            }
        })
    }

    fn reverted(&mut self) -> Vec<ActionId> {
        match self.workspace.history(None, 1).unwrap().remove(0).operation {
            Operation::Revert { reverted, .. } => reverted,
            other => panic!("not an undo: {other:?}"),
        }
    }

    fn typed_by_agent(&mut self) -> Option<String> {
        let sections = self.sections();
        let (block, _) = self.steps.of(&sections).clone();
        let (places, _, _) = self.units(&block);
        let word = self.word(AGENT);
        let mutation = splice(&self.page, &block, *self.steps.of(&places), 0, &word);
        let request = Request {
            actor: self.agent.clone(),
            origin: Origin::Cli,
            mutation,
        };
        self.workspace.apply(request).ok().map(|_| word)
    }
}

fn is_agents(unit: char) -> bool {
    (AGENT..AGENT + 0x2000).contains(&(unit as u32))
}

struct Undoable {
    states: BTreeMap<usize, String>,
    ids: Vec<ActionId>,
}

impl Undoable {
    fn before(&self, reverted: &[ActionId]) -> &str {
        let oldest = reverted
            .iter()
            .filter_map(|id| self.ids.iter().position(|kept| kept == id))
            .min()
            .unwrap();
        &self.states[&oldest]
    }
}

fn walked(seed: u64, count: usize, across: bool) {
    let mut written = Written::new(seed);
    let mut done = Undoable {
        states: BTreeMap::new(),
        ids: Vec::new(),
    };
    let mut live: Vec<String> = Vec::new();
    let start = written.shown();
    for step in 0..count {
        let Some(mutation) = written.step(across) else {
            continue;
        };
        let before = written.shown();
        let told = format!("seed {seed} step {step} {mutation:?}");
        let Ok(applied) = apply(&mut written.workspace, mutation) else {
            assert_eq!(written.shown(), before, "{told}");
            continue;
        };
        done.states.insert(done.ids.len(), before.clone());
        done.ids.push(applied.action);
        live.push(told);
        if written.steps.below(6) != 0 {
            continue;
        }
        let mut seen = vec![written.shown()];
        for _ in 0..1 + written.steps.below(5) {
            if written.workspace.undo(&owner()).unwrap().is_none() {
                break;
            }
            let reverted = written.reverted();
            let now = written.shown();
            if reverted.iter().all(|id| done.ids.contains(id)) {
                assert_eq!(now, done.before(&reverted), "undone in between: {live:#?}");
            }
            seen.push(now);
        }
        seen.pop();
        while let Some(state) = seen.pop() {
            written.workspace.redo(&owner()).unwrap().unwrap();
            assert_eq!(written.shown(), state, "redone in between: {live:#?}");
        }
    }
    let end = written.shown();
    for round in 0..2 {
        let mut seen = vec![written.shown()];
        while written.shown() != start {
            let undone = written.workspace.undo(&owner());
            assert!(
                matches!(undone, Ok(Some(_))),
                "round {round}: {undone:?} after {live:#?}"
            );
            seen.push(written.shown());
        }
        seen.pop();
        while let Some(state) = seen.pop() {
            written.workspace.redo(&owner()).unwrap().unwrap();
            let left = seen.len();
            assert_eq!(
                written.shown(),
                state,
                "round {round}, {left} left: {live:#?}"
            );
        }
        assert_eq!(written.shown(), end);
    }
}

fn walked_beside_an_agent(seed: u64, count: usize) {
    let mut written = Written::new(seed);
    let own = |text: String| -> String { text.chars().filter(|unit| !is_agents(*unit)).collect() };
    let mut agents = String::new();
    let start = written.text();
    let mut live = Vec::new();
    let mut standing: usize = 0;
    for _ in 0..count {
        let mutation = written.step(false).unwrap();
        live.push(format!("{mutation:?}"));
        let before = written.shown();
        if apply(&mut written.workspace, mutation).is_ok() && written.shown() != before {
            standing += 1;
        }
        if written.steps.below(3) == 0
            && let Some(word) = written.typed_by_agent()
        {
            live.push(format!("agent {word}"));
            agents.push_str(&word);
        }
        if written.steps.below(8) == 0 && standing > 0 {
            written.workspace.undo(&owner()).unwrap().unwrap();
            standing = standing.saturating_sub(written.reverted().len());
            live.push("undo".into());
        }
    }
    let kept = |written: &mut Written, live: &[String]| {
        let text = written.text();
        let left: HashSet<char> = text.chars().filter(|unit| is_agents(*unit)).collect();
        let mut seen = HashSet::new();
        assert!(
            text.chars()
                .filter(|unit| *unit as u32 >= 0x3400 && (*unit as u32) < 0xD800)
                .all(|unit| seen.insert(unit)),
            "seed {seed}: twice in {text:?}: {live:#?}"
        );
        left
    };
    let end = own(written.text());
    let left = kept(&mut written, &live);
    for _ in 0..2 {
        let mut count = 0;
        while written
            .workspace
            .undo(&owner())
            .unwrap_or_else(|error| {
                panic!("seed {seed}: {error:?}: {live:#?}");
            })
            .is_some()
        {
            count += 1;
            let now = kept(&mut written, &live);
            assert!(left.is_subset(&now), "seed {seed}: agent's text: {live:#?}");
            if own(written.text()) == start {
                break;
            }
        }
        assert_eq!(own(written.text()), start, "seed {seed}: {live:#?}");
        for _ in 0..count {
            written.workspace.redo(&owner()).unwrap().unwrap();
        }
        let now = kept(&mut written, &live);
        assert!(left.is_subset(&now), "seed {seed}: agent's text: {live:#?}");
        assert_eq!(own(written.text()), end, "seed {seed}: {live:#?}");
    }
}

#[test]
fn a_second_undo_gives_the_words_back_that_a_paragraph_had_before_it_became_code() {
    let (mut workspace, _, page) = private_page("Trip");
    let (block, view) = section(&mut workspace, &page, None, "one two");
    let edits = vec![
        SectionEdit::Splice {
            at: 5,
            delete: 2,
            insert: "x".into(),
        },
        SectionEdit::Split {
            at: 4,
            style: TextStyle::Bullet,
        },
    ];
    let edit = Mutation::EditSection {
        page: page.clone(),
        block,
        edits,
    };
    apply(&mut workspace, edit).unwrap();
    assert_eq!(texts(&mut workspace, &page), [["one", " xo"]]);
    let turn = Mutation::TurnIntoCode {
        page: page.clone(),
        view,
        at: 0,
        id: None,
    };
    apply(&mut workspace, turn).unwrap();
    workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(texts(&mut workspace, &page), [["one", " xo"]]);
    workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(texts(&mut workspace, &page), [["one two"]]);
    workspace.redo(&owner()).unwrap().unwrap();
    assert_eq!(texts(&mut workspace, &page), [["one", " xo"]]);
}

#[test]
fn a_persons_own_steps_on_one_cell_and_on_a_new_paragraph_go_back_one_by_one() {
    let (mut workspace, _, page) = private_page("Trip");
    let (table, _) = table(&mut workspace, &page, "Costs");
    let amount = field(&mut workspace, &table, "Amount", FieldKind::Number);
    let rent = row(&mut workspace, &table);
    let values = [Cell::Number(1.0), Cell::Number(2.0), Cell::Empty];
    for value in &values {
        set_cell(&mut workspace, &table, &rent, &amount, value.clone());
    }
    let cell = |workspace: &mut Workspace| {
        let rows = workspace.rows(&table, &all()).unwrap().rows;
        rows[0].cell(&amount).cloned().unwrap_or(Cell::Empty)
    };
    for value in [Cell::Number(2.0), Cell::Number(1.0), Cell::Empty] {
        workspace.undo(&owner()).unwrap().unwrap();
        assert_eq!(cell(&mut workspace), value);
    }
    for value in values {
        workspace.redo(&owner()).unwrap().unwrap();
        assert_eq!(cell(&mut workspace), value);
    }

    let (block, _) = section(&mut workspace, &page, None, "one two");
    let edits = [
        SectionEdit::Split {
            at: 4,
            style: TextStyle::Bullet,
        },
        SectionEdit::Style {
            at: 4,
            style: TextStyle::Quote,
        },
        SectionEdit::Indent { at: 4, level: 2 },
    ];
    let mut states = vec![workspace.section(&page, &block).unwrap()];
    for edit in edits {
        let edit = Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![edit],
        };
        apply(&mut workspace, edit).unwrap();
        states.push(workspace.section(&page, &block).unwrap());
    }
    for state in states.iter().rev().skip(1) {
        workspace.undo(&owner()).unwrap().unwrap();
        assert_eq!(&workspace.section(&page, &block).unwrap(), state);
    }
    for state in &states[1..] {
        workspace.redo(&owner()).unwrap().unwrap();
        assert_eq!(&workspace.section(&page, &block).unwrap(), state);
    }
}

fn seeds(fixed: std::ops::Range<u64>) -> std::ops::Range<u64> {
    match std::env::var("UNDO_SEEDS")
        .ok()
        .and_then(|n| n.parse::<u64>().ok())
    {
        Some(count) => 1_000..1_000 + count,
        None => fixed,
    }
}

#[test]
fn any_steps_in_a_section_go_back_and_forth_exactly() {
    for seed in seeds(1..13) {
        walked(seed, 40, false);
    }
}

#[test]
fn any_steps_over_two_sections_go_back_and_forth_exactly() {
    for seed in seeds(1..13) {
        walked(seed, 40, true);
    }
}

#[test]
fn undoing_beside_an_agent_takes_back_only_the_persons_own_steps() {
    for seed in seeds(1..13) {
        walked_beside_an_agent(seed, 30);
    }
}
