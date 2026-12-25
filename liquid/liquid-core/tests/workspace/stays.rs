use std::fmt::Write;

use liquid_core::{
    Actor, BlockId, BlockKind, Content, Created, Element, Error, Frame, InkColor, Layout,
    LineSetup, LineStyle, Mutation, Origin, PageId, Request, Shape, TabSetup, Template, ViewId,
};

use crate::common::*;

struct Beside {
    workspace: Workspace,
    area: liquid_core::AreaId,
    page: PageId,
    agent: Actor,
}

impl Beside {
    fn new() -> Self {
        let (mut workspace, area, page) = private_page("Trip");
        let agent = scribe(&mut workspace, Template::CanManage);
        Self {
            workspace,
            area,
            page,
            agent,
        }
    }

    fn agent(&mut self, mutation: Mutation) -> Option<Created> {
        let request = Request {
            actor: self.agent.clone(),
            origin: Origin::Cli,
            mutation,
        };
        self.workspace.apply(request).unwrap().created
    }

    fn typed_by_agent(&mut self, block: &BlockId, at: usize, text: &str) {
        self.agent(splice(&self.page.clone(), block, at, 0, text));
    }

    fn shown(&mut self) -> String {
        let mut shown = String::new();
        let w = &mut self.workspace;
        for area in w.areas().unwrap() {
            writeln!(shown, "{area:?}").unwrap();
            for page in w.pages(&area.id).unwrap() {
                writeln!(shown, "{page:?}").unwrap();
                for view in w.views(&page.id, 0, usize::MAX).unwrap() {
                    writeln!(shown, "{view:?}").unwrap();
                    let (page, block) = (&page.id, &view.block);
                    match view.kind {
                        BlockKind::Section => {
                            writeln!(shown, "{:?}", w.section(page, block).unwrap())
                        }
                        BlockKind::Code => writeln!(shown, "{:?}", w.code(page, block).unwrap()),
                        BlockKind::Calculation => {
                            writeln!(shown, "{:?}", w.calculation(page, block).unwrap())
                        }
                        BlockKind::Whiteboard => {
                            writeln!(shown, "{:?}", w.drawing(page, block, 0..u32::MAX).unwrap())
                        }
                        _ => Ok(()),
                    }
                    .unwrap();
                }
            }
        }
        for table in w.tables().unwrap() {
            writeln!(shown, "{table:?}").unwrap();
            writeln!(shown, "{:?}", w.database(&table.id).unwrap()).unwrap();
            for row in w.rows(&table.id, &all()).unwrap().rows {
                writeln!(shown, "{} {:?}", row.id, row.cells).unwrap();
            }
        }
        for automation in w.automations().unwrap() {
            writeln!(shown, "{} {:?}", automation.id, automation.setup).unwrap();
        }
        shown
    }

    fn step(&mut self, mutation: Mutation) -> Created {
        let before = self.shown();
        let made = created(&mut self.workspace, mutation);
        let after = self.shown();
        let undone = self.workspace.undo(&owner()).unwrap().unwrap();
        assert_eq!(undone.left.blocks, 0);
        assert_eq!(self.shown(), before);
        self.workspace.redo(&owner()).unwrap().unwrap();
        assert_eq!(self.shown(), after);
        made
    }

    fn undone(&mut self) {
        let full = self.shown();
        let undone = self.workspace.undo(&owner()).unwrap().unwrap();
        assert_eq!(undone.left.blocks, 1);
        let taken_back = self.shown();
        if taken_back != full {
            self.workspace.redo(&owner()).unwrap().unwrap();
            assert_eq!(self.shown(), full);
            self.workspace.undo(&owner()).unwrap().unwrap();
            assert_eq!(self.shown(), taken_back);
        }
    }

    fn views(&mut self) -> Vec<(BlockKind, BlockId)> {
        let views = self.workspace.views(&self.page, 0, usize::MAX).unwrap();
        let views = views.into_iter();
        views.map(|view| (view.kind, view.block)).collect()
    }

    fn text(&mut self, block: &BlockId) -> Vec<String> {
        paragraphs(&mut self.workspace, &self.page.clone(), block).unwrap()
    }

    fn section(&self, after: Option<&ViewId>, text: &str) -> Mutation {
        Mutation::AddSection {
            page: self.page.clone(),
            after: after.cloned(),
            text: text.into(),
            id: None,
        }
    }
}

fn block_of(created: Created) -> (BlockId, ViewId) {
    match created {
        Created::Block { block, view } => (block, view),
        other => panic!("not a Block: {other:?}"),
    }
}

#[test]
fn a_new_section_stays_with_the_text_an_agent_typed_into_it() {
    let mut beside = Beside::new();
    let step = beside.section(None, "Plans\nfor Rome");
    let (block, _) = block_of(beside.step(step));
    beside.typed_by_agent(&block, 11, "new ");
    assert_eq!(beside.text(&block), ["Plans", "for new Rome"]);
    beside.undone();
    assert_eq!(beside.text(&block), ["new "]);
}

#[test]
fn a_new_empty_section_that_others_wrote_in_is_told_once_and_then_passed() {
    let mut beside = Beside::new();
    let step = beside.section(None, "Before");
    let (before, view) = block_of(beside.step(step));
    let step = beside.section(Some(&view), "");
    let (block, _) = block_of(beside.step(step));
    beside.typed_by_agent(&block, 1, "Agenda");
    let undone = beside.workspace.undo(&owner());
    assert_eq!(undone.err(), Some(Error::Conflict));
    let kinds = vec![
        (BlockKind::Section, before),
        (BlockKind::Section, block.clone()),
    ];
    assert_eq!(beside.views(), kinds);
    assert_eq!(beside.text(&block), ["Agenda"]);
    beside.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(beside.views(), [(BlockKind::Section, block)]);
}

#[test]
fn a_new_section_goes_once_the_agents_text_is_gone_again() {
    let mut beside = Beside::new();
    let step = beside.section(None, "Plans");
    let (block, _) = block_of(beside.step(step));
    beside.typed_by_agent(&block, 6, " now");
    let page = beside.page.clone();
    beside.agent(splice(&page, &block, 6, 4, ""));
    let undone = beside.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(undone.left.blocks, 0);
    assert_eq!(beside.views(), []);
}

#[test]
fn splitting_a_section_goes_back_around_the_text_an_agent_typed_below() {
    let mut beside = Beside::new();
    let step = beside.section(None, "One\nTwo\nThree");
    let (block, view) = block_of(beside.step(step));
    let (below, _) = block_of(beside.step(Mutation::BreakSection {
        page: beside.page.clone(),
        view,
        at: 4,
        id: None,
    }));
    assert_eq!(beside.text(&below), ["Three"]);
    beside.typed_by_agent(&below, 6, "!");
    beside.undone();
    assert_eq!(beside.text(&below), ["!"]);
    assert_eq!(beside.text(&block), ["One", "Two", "Three"]);
}

#[test]
fn new_blocks_stay_with_what_an_agent_added_to_them() {
    let mut beside = Beside::new();
    let page = beside.page.clone();
    let step = beside.section(None, "let a = 1;");
    let (_, view) = block_of(beside.step(step));
    let (code, _) = block_of(beside.step(Mutation::TurnIntoCode {
        page: page.clone(),
        view,
        at: 0,
        id: None,
    }));
    beside.agent(Mutation::EditText {
        page: page.clone(),
        block: code.clone(),
        at: 10,
        delete: 0,
        insert: " // one".into(),
    });
    beside.undone();
    let kept = beside.workspace.code(&page, &code).unwrap().unwrap();
    assert_eq!(kept.text, " // one");
    assert_eq!(
        super::texts(&mut beside.workspace, &page).concat(),
        ["let a = 1;", "Code"]
    );

    let (lines, _) = block_of(beside.step(Mutation::AddCalculationBlock {
        page: page.clone(),
        after: None,
        id: None,
    }));
    beside.agent(Mutation::AddLine {
        page: page.clone(),
        block: lines.clone(),
        after: None,
        line: LineSetup {
            label: "Rent".into(),
            formula: "1 + 1".into(),
            style: LineStyle::default(),
        },
    });
    beside.undone();
    let kept = beside
        .workspace
        .calculation(&page, &lines)
        .unwrap()
        .unwrap();
    let labels: Vec<_> = kept.lines.iter().map(|line| line.label.as_str()).collect();
    assert_eq!(labels, ["Rent"]);

    let (board, _) = block_of(beside.step(Mutation::AddWhiteboardBlock {
        page: page.clone(),
        after: None,
        id: None,
    }));
    beside.agent(Mutation::EditDrawing {
        page: page.clone(),
        block: board.clone(),
        add: vec![Element {
            frame: Frame {
                x: 1.0,
                y: 1.0,
                width: 10.0,
                height: 10.0,
                rotation: 0.0,
            },
            color: InkColor::Data1,
            width: 1,
            doc_page: 0,
            content: Content::Shape {
                shape: Shape::Rectangle,
                seed: 7,
            },
            binding: Default::default(),
            replaces: None,
        }],
        change: vec![],
        remove: vec![],
    });
    let undone = beside.workspace.undo(&owner());
    assert_eq!(undone.err(), Some(Error::Conflict));
    let kinds: Vec<_> = beside.views().into_iter().map(|(_, block)| block).collect();
    assert!(kinds.contains(&board) && kinds.contains(&lines) && kinds.contains(&code));
}

#[test]
fn a_new_block_that_stays_keeps_the_line_an_agent_changed() {
    let mut beside = Beside::new();
    let page = beside.page.clone();
    let (block, _) = block_of(beside.step(Mutation::AddCalculationBlock {
        page: page.clone(),
        after: None,
        id: None,
    }));
    let line = |label: &str| LineSetup {
        label: label.into(),
        formula: "1 + 1".into(),
        style: LineStyle::default(),
    };
    let lines = |w: &mut Workspace| w.calculation(&page, &block).unwrap().unwrap().lines;
    let first = lines(&mut beside.workspace)[0].id.clone();
    beside.agent(Mutation::SetLine {
        page: page.clone(),
        block: block.clone(),
        line: first.clone(),
        setup: line("Rent"),
    });
    beside.agent(Mutation::AddLine {
        page: page.clone(),
        block: block.clone(),
        after: Some(first),
        line: line("Power"),
    });
    let undone = beside.workspace.undo(&owner());
    assert_eq!(undone.err(), Some(Error::Conflict));
    let kept = lines(&mut beside.workspace);
    let labels: Vec<_> = kept.iter().map(|line| line.label.as_str()).collect();
    assert_eq!(labels, ["Rent", "Power"]);
}

#[test]
fn a_new_view_stays_with_an_agents_tab() {
    let mut beside = Beside::new();
    let page = beside.page.clone();
    let table = table_in_area(&mut beside.workspace, &beside.area.clone(), "Costs");
    let (_, view) = block_of(beside.step(Mutation::AddTableView {
        page: page.clone(),
        after: None,
        table: table.clone(),
        title: String::new(),
        tabs: Vec::new(),
    }));
    beside.agent(Mutation::AddTab {
        page,
        view,
        after: None,
        setup: Box::new(TabSetup::of(Layout::Table)),
    });
    beside.undone();
    assert_eq!(beside.views(), [(BlockKind::Database, table)]);
}

#[test]
fn reverting_an_agents_new_section_leaves_the_text_a_person_typed_into_it() {
    let mut beside = Beside::new();
    let step = beside.section(None, "Agenda");
    let request = Request {
        actor: beside.agent.clone(),
        origin: Origin::Cli,
        mutation: step,
    };
    let made = beside.workspace.apply(request).unwrap();
    let (block, _) = block_of(made.created.unwrap());
    beside.typed_by_agent(&block, 7, " two");
    let page = beside.page.clone();
    apply(&mut beside.workspace, splice(&page, &block, 7, 0, " one")).unwrap();
    let reverted = beside.workspace.revert(&owner(), &[made.action]).unwrap();
    assert_eq!(reverted.left.blocks, 1);
    assert_eq!(beside.text(&block), [" one two"]);
}

#[test]
fn a_section_brought_back_by_redo_stays_with_what_was_typed_since() {
    let mut beside = Beside::new();
    let step = beside.section(None, "Plans");
    let (block, _) = block_of(beside.step(step));
    beside.typed_by_agent(&block, 6, " now");
    beside.undone();
    assert_eq!(beside.text(&block), [" now"]);
}

#[test]
fn the_lines_that_others_typed_in_a_new_section_stay_apart() {
    let mut beside = Beside::new();
    let step = beside.section(None, "One\nTwo\nThree");
    let (block, _) = block_of(beside.step(step));
    beside.typed_by_agent(&block, 14, "!");
    beside.typed_by_agent(&block, 4, "?");
    beside.undone();
    assert_eq!(beside.text(&block), ["?", "!"]);
}

#[test]
fn a_refused_revert_names_what_others_wrote_into_a_section_it_would_hide() {
    let mut beside = Beside::new();
    let step = beside.section(None, "");
    let (block, view) = block_of(created(&mut beside.workspace, step));
    let page = beside.page.clone();
    let remove = Mutation::RemoveView { page, view };
    let removed = apply(&mut beside.workspace, remove).unwrap().action;
    let back = beside.workspace.revert(&owner(), &[removed]).unwrap();
    let back = [back.action];
    beside.typed_by_agent(&block, 1, "Rome");
    let typed = beside.workspace.history(None, 1).unwrap().remove(0).id;
    let refused = beside.workspace.revert(&owner(), &back);
    assert_eq!(refused, Err(Error::Conflict));
    let later = beside.workspace.later_change(&back).unwrap();
    assert_eq!(later.map(|(id, _)| id), Some(typed));
}

#[test]
fn text_that_an_undo_brought_back_still_belongs_to_who_wrote_it() {
    let mut beside = Beside::new();
    let page = beside.page.clone();
    let step = beside.section(None, "Rome");
    let (block, _) = block_of(beside.agent(step).unwrap());
    let made = beside.workspace.history(None, 1).unwrap().remove(0).id;
    let cut = Mutation::EditSection {
        page,
        block,
        edits: vec![liquid_core::SectionEdit::Splice {
            at: 1,
            delete: 4,
            insert: String::new(),
        }],
    };
    apply(&mut beside.workspace, cut).unwrap();
    beside.workspace.undo(&owner()).unwrap().unwrap();
    let reverted = beside.workspace.revert(&owner(), &[made]).unwrap();
    assert_eq!((reverted.left.blocks, beside.views().len()), (0, 0));
}

#[test]
fn a_deletion_taken_back_alone_returns_the_lines_beside_a_line_an_agent_added_since() {
    let mut beside = Beside::new();
    let page = beside.page.clone();
    let add = Mutation::AddCalculationBlock {
        page: page.clone(),
        after: None,
        id: None,
    };
    let (block, view) = block_of(created(&mut beside.workspace, add));
    let line = |label: &str| LineSetup {
        label: label.into(),
        formula: "1 + 1".into(),
        style: LineStyle::default(),
    };
    let labels = |w: &mut Workspace| -> Vec<String> {
        let lines = w.calculation(&page, &block).unwrap().unwrap().lines;
        lines.into_iter().map(|line| line.label).collect()
    };
    let first = beside.workspace.calculation(&page, &block);
    let first = first.unwrap().unwrap().lines[0].id.clone();
    let rent = Mutation::SetLine {
        page: page.clone(),
        block: block.clone(),
        line: first,
        setup: line("Rent"),
    };
    apply(&mut beside.workspace, rent).unwrap();
    let remove = Mutation::RemoveView {
        page: page.clone(),
        view,
    };
    let removed = apply(&mut beside.workspace, remove).unwrap().action;
    let step = beside.section(None, "Else");
    let added = apply(&mut beside.workspace, step).unwrap().action;
    let both = [added, removed.clone()];
    beside.workspace.revert(&owner(), &both).unwrap();
    beside.agent(Mutation::AddLine {
        page: page.clone(),
        block: block.clone(),
        after: None,
        line: line("Power"),
    });
    let undone = beside.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(undone.left.blocks, 1);
    assert_eq!(labels(&mut beside.workspace), ["Power"]);
    beside.workspace.revert(&owner(), &[removed]).unwrap();
    let mut left = labels(&mut beside.workspace);
    left.sort();
    assert_eq!(left, ["Power", "Rent"]);
}
