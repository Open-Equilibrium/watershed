use std::collections::{BTreeMap, HashSet};

use liquid_core::{
    ActionId, Actor, BlockId, BlockKind, Cell, Changed, Error, FieldKind, Found, Mutation,
    Operation, Origin, PageId, Request, SectionEdit, Template, TextMark, TextStyle, ViewId,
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

pub(super) struct Steps(pub(super) u64);

impl Steps {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub(super) fn below(&mut self, end: usize) -> usize {
        self.next() as usize % end.max(1)
    }

    pub(super) fn of<'a, T>(&mut self, all: &'a [T]) -> &'a T {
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

    fn styled(&mut self) -> Styled {
        let mut styled = Styled::new();
        for (block, _) in self.sections() {
            let section = self.workspace.section(&self.page, &block).unwrap();
            for paragraph in section.unwrap() {
                styled.push(('\n', Vec::new()));
                for run in paragraph.runs {
                    let units = run.text.chars();
                    styled.extend(units.map(|unit| (unit, run.marks.clone())));
                }
            }
        }
        styled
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

    fn typed_by_agent(&mut self) -> Option<Typed> {
        let sections = self.sections();
        let (block, _) = self.steps.of(&sections).clone();
        let (mut places, _, _) = self.units(&block);
        let lines = paragraphs(&mut self.workspace, &self.page, &block).unwrap();
        let shown: Vec<char> = lines
            .iter()
            .flat_map(|line| std::iter::once('\n').chain(line.chars()))
            .flat_map(|unit| std::iter::repeat_n(unit, unit.len_utf16()))
            .collect();
        let fresh = |at: usize| shown.get(at).is_some_and(|unit| is_own(*unit));
        if self.steps.below(2) == 0 {
            let beside: Vec<usize> = places
                .iter()
                .copied()
                .filter(|at| fresh(*at) || fresh(*at - 1))
                .collect();
            if !beside.is_empty() {
                places = beside;
            }
        }
        let at = *self.steps.of(&places);
        let text = self.word(AGENT);
        let beside = |unit: Option<&char>| unit.copied().filter(|unit| is_own(*unit));
        let typed = Typed {
            left: beside(shown.get(at - 1)),
            right: beside(shown.get(at)),
            text,
        };
        let request = Request {
            actor: self.agent.clone(),
            origin: Origin::Cli,
            mutation: splice(&self.page, &block, at, 0, &typed.text),
        };
        self.workspace.apply(request).ok()?;
        Some(typed)
    }
}

type Styled = Vec<(char, Vec<TextMark>)>;

struct Typed {
    left: Option<char>,
    text: String,
    right: Option<char>,
}

impl Typed {
    fn in_order(&self, shown: &str) -> bool {
        let at = |unit: char| shown.find(unit);
        let mut units = self
            .left
            .into_iter()
            .chain(self.text.chars())
            .chain(self.right);
        let mut last = None;
        units.all(|unit| {
            let place = at(unit);
            let after = place.is_none() || place > last;
            last = place.or(last);
            after
        })
    }
}

fn is_own(unit: char) -> bool {
    (0x3400..AGENT).contains(&(unit as u32))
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
        if across && !done.ids.is_empty() && written.steps.below(12) == 0 {
            let to = written.steps.below(done.ids.len());
            let (page, before) = (written.page.clone(), written.shown());
            let wanted = done.states.get(&(to + 1)).unwrap_or(&before).clone();
            match written.workspace.restore(&owner(), &page, &done.ids[to]) {
                Err(error) => assert_eq!(error, Error::NoChange, "restore {to}: {live:#?}"),
                Ok(restored) => {
                    done.states.insert(done.ids.len(), before);
                    done.ids.push(restored.action);
                    live.push(format!("seed {seed} step {step} restore {to}"));
                }
            }
            assert_eq!(written.shown(), wanted, "restore {to}: {live:#?}");
            continue;
        }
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
    let own = |styled: Styled| -> Styled {
        let own = styled.into_iter().filter(|(unit, _)| !is_agents(*unit));
        own.collect()
    };
    let mut agents: Vec<Typed> = Vec::new();
    let start = written.styled();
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
            && let Some(typed) = written.typed_by_agent()
        {
            live.push(format!("agent {}", typed.text));
            agents.push(typed);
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
        for typed in &agents {
            assert!(
                typed.in_order(&text),
                "seed {seed}: {} moved in {text:?}: {live:#?}",
                typed.text
            );
        }
        left
    };
    let end = own(written.styled());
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
            if own(written.styled()) == start {
                break;
            }
        }
        assert_eq!(own(written.styled()), start, "seed {seed}: {live:#?}");
        let marked = written.styled();
        let marked = marked.iter().find(|(_, marks)| !marks.is_empty());
        assert_eq!(marked, None, "seed {seed}: still marked: {live:#?}");
        for _ in 0..count {
            written.workspace.redo(&owner()).unwrap().unwrap();
        }
        let now = kept(&mut written, &live);
        assert!(left.is_subset(&now), "seed {seed}: agent's text: {live:#?}");
        assert_eq!(own(written.styled()), end, "seed {seed}: {live:#?}");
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

#[test]
fn cells_changed_since_stay_while_the_others_of_a_step_go_back() {
    let (mut workspace, _, page) = private_page("Trip");
    let (table, _) = table(&mut workspace, &page, "Costs");
    let fields =
        ["One", "Two", "Three"].map(|name| field(&mut workspace, &table, name, FieldKind::Number));
    let rows = [row(&mut workspace, &table), row(&mut workspace, &table)];
    let agent = scribe(&mut workspace, Template::CanManage);
    let number = |row: usize, field: usize, value: f64| Mutation::SetCell {
        block: table.clone(),
        row: rows[row].clone(),
        field: fields[field].clone(),
        value: Cell::Number(value),
    };
    let by_agent = |workspace: &mut Workspace, mutation| {
        let request = Request {
            actor: agent.clone(),
            origin: Origin::Cli,
            mutation,
        };
        workspace.apply(request).unwrap().action
    };
    let shown = |workspace: &mut Workspace| -> Vec<Vec<Option<f64>>> {
        let read = workspace.rows(&table, &all()).unwrap().rows;
        let cells = read.iter().map(|row| {
            let cells = fields.iter().map(|field| match row.cell(field) {
                Some(Cell::Number(value)) => Some(*value),
                _ => None,
            });
            cells.collect()
        });
        cells.collect()
    };
    let three = [0, 1, 2].map(|field| {
        let set = number(0, field, 1.0);
        apply(&mut workspace, set).unwrap().action
    });
    by_agent(&mut workspace, number(0, 0, 5.0));
    let none = vec![None; 3];
    let reverted = workspace.revert(&owner(), &three).unwrap();
    assert_eq!(reverted.left.cells, 1);
    assert_eq!(
        shown(&mut workspace),
        [vec![Some(5.0), None, None], none.clone()]
    );
    let undone = workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(undone.left.cells, 0);
    let back = vec![Some(5.0), Some(1.0), Some(1.0)];
    assert_eq!(shown(&mut workspace), [back, none.clone()]);
    workspace.redo(&owner()).unwrap().unwrap();
    by_agent(&mut workspace, number(0, 1, 7.0));
    let undone = workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(undone.left.cells, 1);
    let mixed = vec![Some(5.0), Some(7.0), Some(1.0)];
    assert_eq!(shown(&mut workspace), [mixed.clone(), none.clone()]);

    let alone = apply(&mut workspace, number(0, 2, 2.0)).unwrap().action;
    by_agent(&mut workspace, number(0, 2, 3.0));
    let refused = workspace.revert(&owner(), std::slice::from_ref(&alone));
    assert_eq!(refused, Err(Error::Conflict));

    let below = apply(&mut workspace, number(1, 0, 1.0)).unwrap().action;
    let above = apply(&mut workspace, number(0, 0, 6.0)).unwrap().action;
    let delete = Mutation::RemoveRow {
        block: table.clone(),
        row: rows[1].clone(),
    };
    let deleted = apply(&mut workspace, delete).unwrap().action;
    let reverted = workspace.revert(&owner(), &[below, above]).unwrap();
    assert_eq!(reverted.left.cells, 1);
    workspace.revert(&owner(), &[deleted]).unwrap();
    let first = vec![Some(5.0), Some(7.0), Some(3.0)];
    let second = vec![Some(1.0), None, None];
    assert_eq!(shown(&mut workspace), [first.clone(), second]);

    let set = apply(&mut workspace, number(1, 1, 1.0)).unwrap().action;
    let away = |workspace: &mut Workspace| {
        let delete = Mutation::RemoveRow {
            block: table.clone(),
            row: rows[1].clone(),
        };
        apply(workspace, delete).unwrap().action
    };
    let gone = away(&mut workspace);
    let back = workspace.revert(&owner(), &[set, gone]).unwrap().action;
    let gone = away(&mut workspace);
    let hidden = workspace.revert(&owner(), &[back, gone]).unwrap().action;
    let above = apply(&mut workspace, number(0, 0, 8.0)).unwrap().action;
    let reverted = workspace.revert(&owner(), &[hidden, above]).unwrap();
    assert_eq!(reverted.left.cells, 0);
    assert_eq!(shown(&mut workspace), [first]);
}

struct Line {
    workspace: Workspace,
    page: PageId,
    block: BlockId,
    agent: Actor,
}

impl Line {
    fn new(text: &str) -> Self {
        let (mut workspace, _, page) = private_page("Trip");
        let (block, _) = section(&mut workspace, &page, None, text);
        let agent = scribe(&mut workspace, Template::CanManage);
        Self {
            workspace,
            page,
            block,
            agent,
        }
    }

    fn edit(&mut self, edit: SectionEdit) -> ActionId {
        let edit = Mutation::EditSection {
            page: self.page.clone(),
            block: self.block.clone(),
            edits: vec![edit],
        };
        apply(&mut self.workspace, edit).unwrap().action
    }

    fn splice(&mut self, at: usize, delete: usize, insert: &str) -> ActionId {
        self.edit(SectionEdit::Splice {
            at,
            delete,
            insert: insert.into(),
        })
    }

    fn agent_types(&mut self, at: usize, text: &str) {
        let request = Request {
            actor: self.agent.clone(),
            origin: Origin::Cli,
            mutation: splice(&self.page, &self.block, at, 0, text),
        };
        self.workspace.apply(request).unwrap();
    }

    fn undo(&mut self) {
        self.workspace.undo(&owner()).unwrap().unwrap();
    }

    fn redo(&mut self) {
        self.workspace.redo(&owner()).unwrap().unwrap();
    }

    fn shown(&mut self) -> String {
        let section = self.workspace.section(&self.page, &self.block).unwrap();
        let mut shown = String::new();
        for run in section.unwrap().into_iter().flat_map(|line| line.runs) {
            if run.marks.is_empty() || run.text.is_empty() {
                shown.push_str(&run.text);
            } else {
                shown.push_str(&format!("[{}]", run.text));
            }
        }
        shown
    }
}

#[test]
fn a_step_goes_back_after_its_text_was_deleted_brought_back_and_restored() {
    let mut line = Line::new("one ");
    let typed = line.splice(5, 0, "two");
    line.edit(SectionEdit::Style {
        at: 0,
        style: TextStyle::Quote,
    });
    line.splice(5, 3, "");
    line.undo();
    let page = line.page.clone();
    line.workspace.restore(&owner(), &page, &typed).unwrap();
    assert_eq!(line.shown(), "one two");
    for _ in 0..2 {
        line.undo();
        assert_eq!(line.shown(), "one two");
    }
    line.undo();
    assert_eq!(line.shown(), "one ");
    line.redo();
    assert_eq!(line.shown(), "one two");
}

#[test]
fn a_mark_taken_back_leaves_no_trace_on_text_typed_inside_it() {
    let marks = [
        (TextMark::Bold, 8),
        (TextMark::Link("https://a.example".into()), 5),
    ];
    for (mark, at) in marks {
        let mut line = Line::new("one two");
        line.edit(SectionEdit::Mark {
            start: 1,
            end: 8,
            mark,
        });
        line.agent_types(at, "X");
        assert_eq!(line.shown().matches('[').count(), 1);
        line.undo();
        let shown = line.shown();
        assert_eq!(shown.replace('X', ""), "one two", "{shown}");
        line.redo();
        assert_eq!(line.shown().matches('[').count(), 1);
        assert!(line.shown().ends_with(']'));
    }
    let mut line = Line::new("one two");
    let bold = |start, end| SectionEdit::Mark {
        start,
        end,
        mark: TextMark::Bold,
    };
    line.edit(bold(1, 8));
    line.edit(SectionEdit::Insert {
        at: 4,
        text: " and".into(),
        marks: vec![TextMark::Bold],
    });
    line.agent_types(6, "X");
    assert_eq!(line.shown(), "[one aXnd two]");
    line.undo();
    assert_eq!(line.shown(), "[oneX two]");
    line.undo();
    assert_eq!(line.shown(), "oneX two");
}

#[test]
fn text_typed_beside_removed_formatting_stays_plain() {
    let link = TextMark::Link("https://a.example".into());
    let marked = |start, end, mark| SectionEdit::Mark { start, end, mark };
    let mut line = Line::new("one two");
    line.edit(marked(1, 8, link.clone()));
    line.edit(SectionEdit::Unmark {
        start: 1,
        end: 4,
        mark: link,
    });
    line.agent_types(4, "X");
    assert_eq!(line.shown(), "oneX[ two]");
    line.agent_types(7, "Y");
    assert_eq!(line.shown(), "oneX[ tYwo]");

    let mut line = Line::new("one two three");
    line.edit(marked(5, 8, TextMark::Italic));
    line.edit(marked(6, 8, TextMark::Code));
    line.splice(4, 5, "");
    line.agent_types(4, "X");
    assert_eq!(line.shown(), "oneXthree");
}

#[test]
fn a_replaced_word_returns_between_what_others_typed_beside_the_new_one() {
    let mut line = Line::new("one two three");
    line.splice(5, 3, "2");
    line.agent_types(5, "<");
    line.agent_types(7, ">");
    assert_eq!(line.shown(), "one <2> three");
    line.undo();
    assert_eq!(line.shown(), "one <two> three");
    line.redo();
    assert_eq!(line.shown(), "one <2> three");
}

#[test]
fn a_step_that_only_met_later_changes_is_told_once_and_then_passed() {
    let (mut workspace, _, page) = private_page("Trip");
    let (table, _) = table(&mut workspace, &page, "Costs");
    let fields = ["One", "Two"].map(|name| field(&mut workspace, &table, name, FieldKind::Number));
    let row = row(&mut workspace, &table);
    let agent = scribe(&mut workspace, Template::CanManage);
    let set = |workspace: &mut Workspace, actor: &Actor, field: usize, value: f64| {
        let mutation = Mutation::SetCell {
            block: table.clone(),
            row: row.clone(),
            field: fields[field].clone(),
            value: Cell::Number(value),
        };
        let origin = if *actor == agent {
            Origin::Cli
        } else {
            Origin::Ui
        };
        let request = Request {
            actor: actor.clone(),
            origin,
            mutation,
        };
        workspace.apply(request).unwrap();
    };
    let shown = |workspace: &mut Workspace| {
        let read = workspace.rows(&table, &all()).unwrap().rows;
        fields.clone().map(|field| match read[0].cell(&field) {
            Some(Cell::Number(value)) => Some(*value),
            _ => None,
        })
    };
    set(&mut workspace, &owner(), 0, 1.0);
    set(&mut workspace, &owner(), 1, 1.0);
    workspace.undo(&owner()).unwrap().unwrap();
    workspace.redo(&owner()).unwrap().unwrap();
    set(&mut workspace, &agent, 1, 2.0);
    assert_eq!(workspace.undo(&owner()), Err(Error::Conflict));
    assert_eq!(shown(&mut workspace), [Some(1.0), Some(2.0)]);
    workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut workspace), [None, Some(2.0)]);

    let mut workspace = Workspace::open(workspace.into_store()).unwrap();
    workspace.redo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut workspace), [Some(1.0), Some(2.0)]);

    set(&mut workspace, &owner(), 1, 3.0);
    workspace.undo(&owner()).unwrap().unwrap();
    workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut workspace), [None, Some(2.0)]);
    set(&mut workspace, &agent, 0, 4.0);
    assert_eq!(workspace.redo(&owner()), Err(Error::Conflict));
    workspace.redo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut workspace), [Some(4.0), Some(3.0)]);
    assert_eq!(workspace.redo(&owner()), Ok(None));
}

#[test]
fn words_rewritten_since_stay_whole_while_the_rest_of_a_step_goes_back() {
    let left = |line: &mut Line, step: ActionId| {
        let reverted = line.workspace.revert(&owner(), &[step]);
        reverted.map(|reverted| (reverted.left.texts, line.shown()))
    };
    let mut line = Line::new("Due in October");
    let year = line.splice(15, 0, " 2026");
    line.splice(16, 4, "2027");
    assert_eq!(left(&mut line, year.clone()), Err(Error::Conflict));
    assert_eq!(line.shown(), "Due in October 2027");

    let mut line = Line::new("Due in October");
    let year = line.splice(15, 0, " 2026, or so");
    line.splice(19, 1, "7");
    let due = "Due in October 2027".to_owned();
    assert_eq!(left(&mut line, year), Ok((1, due)));
    line.undo();
    assert_eq!(line.shown(), "Due in October 2027, or so");
    line.redo();
    assert_eq!(line.shown(), "Due in October 2027");

    let mut line = Line::new("Due soon");
    let before = line.splice(5, 0, "2026 or ");
    line.splice(5, 4, "2027");
    assert_eq!(left(&mut line, before), Ok((1, "Due 2027 soon".into())));

    let mut line = Line::new("Due 2026, in October, at noon");
    let year = line.splice(5, 4, "2027");
    let noon = line.splice(26, 4, "one");
    line.splice(5, 4, "2028");
    let group = line.workspace.revert(&owner(), &[year.clone(), noon]);
    assert_eq!(group.unwrap().left.texts, 1);
    assert_eq!(line.shown(), "Due 2028, in October, at noon");
    assert_eq!(left(&mut line, year), Err(Error::Conflict));

    let mut line = Line::new("Due ");
    let typed = line.splice(5, 0, "in October");
    line.splice(5, 10, "");
    line.splice(5, 0, "now");
    assert_eq!(left(&mut line, typed), Err(Error::NoChange));
}

#[test]
fn a_group_goes_back_though_other_steps_lie_between_its_changes() {
    let mut line = Line::new("one two three");
    let area = line.workspace.areas().unwrap()[0].id.clone();
    let other = page(&mut line.workspace, &area, "Other");
    let (aside, _) = section(&mut line.workspace, &other, None, "four");
    let first = line.splice(1, 3, "1");
    let mark = |start, end| SectionEdit::Mark {
        start,
        end,
        mark: TextMark::Bold,
    };
    line.edit(mark(1, 2));
    line.splice(3, 3, "2");
    line.undo();
    line.redo();
    line.edit(mark(3, 4));
    let last = line.splice(5, 5, "3");
    let there = splice(&other, &aside, 1, 4, "4");
    let there = apply(&mut line.workspace, there).unwrap().action;
    assert_eq!(line.shown(), "[1] [2] 3");
    line.workspace
        .revert(&owner(), &[first, last, there])
        .unwrap();
    assert_eq!(line.shown(), "one [2] three");
    let shown = paragraphs(&mut line.workspace, &other, &aside).unwrap();
    assert_eq!(shown, ["four"]);
    line.undo();
    assert_eq!(line.shown(), "[1] [2] 3");
}

#[test]
fn a_group_whose_steps_cancel_each_other_out_is_refused_and_leaves_no_step_behind() {
    let (mut workspace, _, page) = private_page("Trip");
    let (table, _) = table(&mut workspace, &page, "Costs");
    let amount = field(&mut workspace, &table, "Amount", FieldKind::Number);
    let first = row(&mut workspace, &table);
    let set = Mutation::SetCell {
        block: table.clone(),
        row: first,
        field: amount.clone(),
        value: Cell::Number(1.0),
    };
    let set = apply(&mut workspace, set).unwrap().action;
    row(&mut workspace, &table);
    let back = workspace.revert(&owner(), std::slice::from_ref(&set));
    let group = [set, back.unwrap().action];
    assert_eq!(workspace.revert(&owner(), &group), Err(Error::NoChange));
    workspace.undo(&owner()).unwrap().unwrap();
    let rows = workspace.rows(&table, &all()).unwrap().rows;
    assert_eq!(rows[0].cell(&amount), Some(&Cell::Number(1.0)));
}

#[test]
fn a_step_that_is_already_back_is_passed_once_and_never_blocks_a_later_undo() {
    let (mut workspace, area, page) = private_page("Trip");
    let (table, _) = table(&mut workspace, &page, "Costs");
    let fields = ["One", "Two"].map(|name| field(&mut workspace, &table, name, FieldKind::Number));
    let row = row(&mut workspace, &table);
    let agent = scribe(&mut workspace, Template::CanManage);
    let title = |title: &str| Mutation::RenamePage {
        page: page.clone(),
        title: title.into(),
    };
    let shown = |workspace: &mut Workspace| {
        let read = workspace.rows(&table, &all()).unwrap().rows;
        let set = fields.each_ref().map(|field| read[0].cell(field).is_some());
        let pages = workspace.pages(&area).unwrap();
        (set, pages[0].title.clone())
    };
    for field in &fields {
        let set = Mutation::SetCell {
            block: table.clone(),
            row: row.clone(),
            field: field.clone(),
            value: Cell::Number(1.0),
        };
        apply(&mut workspace, set).unwrap();
    }
    apply(&mut workspace, title("Rome")).unwrap();
    let by_agent = |workspace: &mut Workspace, name: &str| {
        let request = Request {
            actor: agent.clone(),
            origin: Origin::Cli,
            mutation: title(name),
        };
        workspace.apply(request).unwrap();
    };
    by_agent(&mut workspace, "Trip");
    workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut workspace), ([true, false], "Trip".into()));
    by_agent(&mut workspace, "Paris");
    workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut workspace), ([false, false], "Paris".into()));
    workspace.redo(&owner()).unwrap().unwrap();
    workspace.redo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut workspace), ([true, true], "Paris".into()));
}

pub(super) fn seeds(fixed: std::ops::Range<u64>) -> std::ops::Range<u64> {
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
    for seed in seeds(1..13).chain([1_316, 1_996]) {
        walked(seed, 40, true);
    }
}

#[test]
fn undoing_beside_an_agent_takes_back_only_the_persons_own_steps() {
    for seed in seeds(1..13).chain([1_807, 2_350]) {
        walked_beside_an_agent(seed, 30);
    }
}
