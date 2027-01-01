use std::path::PathBuf;

use liquid_core::{CalloutKind, TextStyle, Tile};

use super::opening::Memory;
use super::space::{Space, mutation as change, query as asked};
use crate::api::database::BridgeLayout;
use crate::api::replica::LiquidWorkspace;
use crate::api::section::{
    BridgeCallout, BridgeMark, BridgeMarkKind, BridgeSectionEdit, BridgeSectionEditKind,
};
use crate::api::workspace::{
    BridgeBlockKind, BridgeMutation, BridgeMutationKind, BridgeQuery, BridgeQueryKind,
    BridgeTextStyle, BridgeView, MAX_WINDOW,
};
use crate::given::window;
use crate::mirror::Mirror;

pub(super) struct Folder(pub(super) PathBuf);

impl Folder {
    pub(super) fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "liquid-bridge-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn open(name: &str) -> (Folder, LiquidWorkspace) {
    open_keyed(name, &Memory::default())
}

pub(super) fn open_keyed(name: &str, keys: &Memory) -> (Folder, LiquidWorkspace) {
    let folder = Folder::new(name);
    let workspace = LiquidWorkspace::open_with(&folder.0, keys).unwrap();
    (folder, workspace)
}

pub(super) fn mutation(kind: BridgeMutationKind) -> BridgeMutation {
    BridgeMutation {
        named: None,
        id: None,
        kind,
        address: None,
        agent: None,
        prefix: None,
        sub: None,
        comment: None,
        rows: Vec::new(),
        moves: Vec::new(),
        views: Vec::new(),
        turn: None,
        area: None,
        page: None,
        parent: None,
        block: None,
        view: None,
        after: None,
        replace: None,
        last: false,
        text: None,
        at: 0,
        delete: 0,
        edits: Vec::new(),
        field: None,
        row: None,
        field_kind: None,
        link: None,
        color: 0,
        option: None,
        format: None,
        cell: None,
        from: None,
        tab: None,
        tile: None,
        last_view: None,
        layout: BridgeLayout::Table,
        tabs: Vec::new(),
        media_type: None,
        attachment: None,
        drawing_style: None,
        drawing: None,
        line: None,
        line_setup: None,
        chart: None,
        conversation: None,
        embed: None,
        height: None,
        automation: None,
        automation_setup: None,
        on: false,
        path: None,
        version: 0,
        confirm: false,
        role: None,
        role_setup: None,
        roles: Vec::new(),
        template: None,
        source: None,
        table: None,
        tables: Vec::new(),
        column: None,
        value: None,
        values: Vec::new(),
        after_table: None,
        cells: Vec::new(),
    }
}

pub(super) fn query(kind: BridgeQueryKind) -> BridgeQuery {
    BridgeQuery {
        kind,
        area: None,
        page: None,
        block: None,
        start: 0,
        limit: MAX_WINDOW,
        field: None,
        sorts: Vec::new(),
        filters: Vec::new(),
        within: Vec::new(),
        group_unit: None,
        row: None,
        search: None,
        totals: Vec::new(),
        view: None,
        tables: Vec::new(),
        step: None,
        sub: None,
        empty_groups: None,
    }
}

pub(super) fn query_on(page: &str, block: &str, kind: BridgeQueryKind) -> BridgeQuery {
    BridgeQuery {
        page: Some(page.into()),
        block: Some(block.into()),
        ..query(kind)
    }
}

pub(super) fn section_edit(kind: BridgeSectionEditKind, at: i64, end: i64) -> BridgeSectionEdit {
    BridgeSectionEdit {
        kind,
        at,
        end,
        text: String::new(),
        style: BridgeTextStyle::Paragraph,
        marks: Vec::new(),
        level: 0,
        callout: None,
    }
}

pub(super) fn typed(page: &str, block: &str, at: i64, text: &str) -> BridgeMutation {
    let edit = BridgeSectionEdit {
        text: text.into(),
        ..section_edit(BridgeSectionEditKind::Splice, at, at)
    };
    change!(EditSection, page = page, block = block, edits = vec![edit])
}

#[test]
fn malformed_requests_are_refused_naming_the_field() {
    let space = Space::new("refuse");
    let (area, page, block) = (&space.area, &space.page, &space.block);
    for (write, field) in [
        (change!(AddSection, page = "trips", text = "x"), "page"),
        (change!(RenamePage, page = page), "text"),
        (
            change!(EditText, page = page, block = block, text = "x", at = -1),
            "at",
        ),
        (
            change!(CreatePage, area = area, text = "Porto", id = "none"),
            "id",
        ),
        (
            change!(AddRow, block = block, after = block, last = true),
            "after and last",
        ),
        (change!(SetTab), "page"),
        (
            change!(SetTab, page = page, view = &space.view, tab = page),
            "tabs",
        ),
        (change!(CreateRole), "role_setup"),
        (change!(AddTab, page = page, view = &space.view), "tabs"),
        (change!(MovePage, page = page, parent = page), "itself"),
        (
            change!(RemoveViews, page = page, view = &space.view),
            "last view",
        ),
        (
            change!(
                SetFieldLink,
                block = block,
                field = "00".repeat(16),
                link = "none"
            ),
            "table",
        ),
    ] {
        assert!(space.apply(write).unwrap_err().contains(field), "{field}");
    }
    let read = space.query(asked!(Areas, start = -1));
    assert!(read.unwrap_err().contains("start"));
    let bad = || "none".to_owned();
    let tab = space.remove_source_tab("00".repeat(16), bad());
    for (refused, field) in [
        (tab.err(), "View tab"),
        (space.read_attachment(bad()).err(), "attachment"),
        (space.import_markdown(bad(), None, vec![]).err(), "area"),
        (
            space
                .import_markdown(area.clone(), Some(bad()), vec![])
                .err(),
            "parent",
        ),
        (space.export_markdown(bad(), true).err(), "page"),
        (
            space.markdown_of_views(page.clone(), bad(), bad()).err(),
            "first",
        ),
    ] {
        assert!(refused.unwrap().contains(field), "{field}");
    }

    assert_eq!(window(3, MAX_WINDOW + 1), Ok((3, MAX_WINDOW as usize)));
    assert_eq!(window(0, 5), Ok((0, 5)));
    assert!(window(0, -1).is_err());
}

#[test]
fn pages_take_icons_move_copy_and_go_with_their_subpages() {
    let space = Space::new("pages");
    let page = &space.page;
    space.make(change!(RenameArea, area = &space.area, text = "Travel"));
    space.make(change!(SetPageIcon, page = page, text = "🧳"));
    space.make(change!(SetPageSpelling, page = page, text = "de-DE"));
    let budget = change!(CreatePage, area = &space.area, text = "Budget");
    let budget = space.make(budget).page.unwrap();
    space.make(change!(MovePage, page = &budget, parent = page));
    let team = change!(CreatePage, area = &space.area, text = "Team");
    let team = space.make(team).page.unwrap();
    let (own, shared) = (space.table("Expenses"), space.table("People"));
    let name = super::database::first_field(&space, &own);
    let lunch = super::space::written(crate::api::database::BridgeCellKind::Text, "Lunch");
    space.fill(&own, &space.row(&own), &name, lunch);
    space.table_view(page, &own);
    space.table_view(page, &shared);
    space.table_view(&team, &shared);
    let copy = space.make(change!(DuplicatePage, page = page, on = true));
    let shown = space.pages();
    let template = shown.iter().find(|page| page.template).unwrap();
    assert_eq!(Some(&template.id), copy.page.as_ref());
    assert_eq!(template.spelling.as_deref(), Some("de-DE"));
    let preview = space.template_preview(template.id.clone()).unwrap();
    let names: Vec<_> = preview.tables.iter().map(|table| &table.name).collect();
    assert_eq!(names, ["Expenses"]);
    assert_eq!(preview.shared, ["People"]);
    let tables = space.find(asked!(Tables)).tables;
    let copied = tables
        .iter()
        .find(|table| table.template.as_ref() == Some(&template.id))
        .unwrap();
    assert!(space.find(asked!(Rows, block = &copied.id)).rows.is_empty());
    space.make(change!(SetPageSpelling, page = page));
    assert_eq!(
        space
            .pages()
            .iter()
            .find(|p| p.id == *page)
            .unwrap()
            .spelling,
        None
    );
    let from = change!(CreatePageFrom, area = &space.area, template = &template.id);
    space.make(from);
    let kept = shown.iter().find(|shown| shown.id == *page).unwrap();
    assert_eq!((kept.title.as_str(), kept.icon.as_str()), ("Lisbon", "🧳"));
    let inside = shown.iter().find(|page| page.id == budget).unwrap();
    assert_eq!(inside.parent.as_ref(), Some(page));
    let one = space.find(asked!(Pages, area = &space.area, page = &budget));
    assert_eq!((one.count, &one.pages[0].id), (1, &budget));
    space.make(change!(DeletePage, page = page));
    let left = space.pages();
    assert!(
        left.iter()
            .all(|left| left.id != *page && left.id != budget)
    );
    assert_eq!(space.find(asked!(Areas)).areas[0].name, "Travel");
}

#[test]
fn an_edit_of_a_section_that_changes_nothing_succeeds_and_leaves_no_action() {
    use BridgeSectionEditKind::{Clear, Indent, Mark, Splice, Style, Unmark};
    let space = Space::new("same-again");
    let (page, block) = (&space.page, &space.block);
    let marks = |kind, url: Option<&str>| BridgeSectionEdit {
        marks: vec![BridgeMark {
            kind,
            url: url.map(Into::into),
            formula: None,
            shown: None,
            problem: None,
        }],
        ..section_edit(Mark, 1, 5)
    };
    let bold = marks(BridgeMarkKind::Bold, None);
    let link = marks(BridgeMarkKind::Link, Some("https://a.example"));
    let edit = |edit: &BridgeSectionEdit| {
        let edits = vec![edit.clone()];
        space.apply(change!(
            EditSection,
            page = page,
            block = block,
            edits = edits
        ))
    };
    let stored = || {
        let answer = space.find(asked!(Section, page = page, block = block));
        let actions = space.with_core(|core| core.history(None, 50).unwrap());
        (answer.section, actions.unwrap().len())
    };
    let unmark = BridgeSectionEdit {
        kind: Unmark,
        ..bold.clone()
    };
    let clear = section_edit(Clear, 1, 5);
    let splice = section_edit(Splice, 2, 2);
    let rest = [section_edit(Style, 0, 0), section_edit(Indent, 0, 0)];
    let on_plain = [vec![clear.clone(), unmark, splice], rest.to_vec()].concat();
    for (made, again) in [
        (None, on_plain),
        (Some(&bold), vec![bold.clone()]),
        (Some(&link), vec![link.clone(), bold.clone()]),
        (Some(&clear), vec![clear.clone()]),
    ] {
        if let Some(made) = made {
            assert_ne!(edit(made).unwrap().action, "");
        }
        let before = stored();
        for same in again.iter().chain(&again) {
            let done = edit(same).map(|done| done.action);
            assert_eq!(done, Ok(String::new()), "{same:?}");
        }
        assert_eq!(stored(), before);
    }
    assert!(
        space
            .apply(change!(
                EditText,
                page = page,
                block = block,
                text = "Five days"
            ))
            .is_err()
    );
}

#[test]
fn a_section_keeps_its_styles_and_marks_and_breaks_and_joins() {
    use BridgeSectionEditKind::{
        Append, Callout, Indent, Insert, Mark, Split, Style, Unmark, Value,
    };
    let space = Space::new("text");
    let (page, block) = (&space.page, &space.block);
    let mark = |kind| BridgeMark {
        kind,
        url: (kind == BridgeMarkKind::Link).then(|| "https://a.example".into()),
        formula: None,
        shown: None,
        problem: None,
    };
    let marked = |kind, at, end, mark| BridgeSectionEdit {
        marks: vec![mark],
        ..section_edit(kind, at, end)
    };
    let styled = |kind, at, style| BridgeSectionEdit {
        style,
        ..section_edit(kind, at, 0)
    };
    let written = |edit, text: &str| BridgeSectionEdit {
        text: text.into(),
        ..edit
    };
    let bold = mark(BridgeMarkKind::Bold);
    let link = mark(BridgeMarkKind::Link);
    let callout = BridgeCallout {
        kind: CalloutKind::Caution,
        id: "0a".repeat(16),
    };
    let edits = vec![
        styled(Split, 5, BridgeTextStyle::Todo),
        marked(Mark, 1, 5, bold.clone()),
        marked(Mark, 1, 5, mark(BridgeMarkKind::Italic)),
        marked(Unmark, 1, 5, mark(BridgeMarkKind::Italic)),
        styled(Append, 0, BridgeTextStyle::Paragraph),
        written(marked(Insert, 12, 12, link.clone()), "map"),
        styled(Style, 11, BridgeTextStyle::Quote),
        BridgeSectionEdit {
            level: 1,
            ..section_edit(Indent, 5, 5)
        },
        BridgeSectionEdit {
            callout: Some(callout.clone()),
            ..section_edit(Callout, 11, 11)
        },
        written(section_edit(Value, 15, 15), "1 + 1"),
    ];
    space.make(change!(
        EditSection,
        page = page,
        block = block,
        edits = edits
    ));
    let lines = space
        .find(asked!(Section, page = page, block = block))
        .section;
    let shown: Vec<_> = lines
        .iter()
        .map(|line| (line.style, line.indent, line.runs[0].text.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            (BridgeTextStyle::Paragraph, 0, "Five"),
            (BridgeTextStyle::Todo, 1, " days"),
            (BridgeTextStyle::Quote, 0, "map"),
        ]
    );
    assert_eq!(lines[0].runs[0].marks, [bold]);
    assert_eq!(lines[2].runs[0].marks, [link]);
    assert_eq!(
        (&lines[1].callout, &lines[2].callout),
        (&None, &Some(callout))
    );
    let value = &lines[2].runs[1].marks[0];
    assert_eq!(value.kind, BridgeMarkKind::Value);
    assert_eq!(value.formula.as_deref(), Some("1 + 1"));

    let space = Space::new("join");
    let (page, block) = (&space.page, &space.block);
    let split = vec![section_edit(Split, 5, 0)];
    space.make(change!(
        EditSection,
        page = page,
        block = block,
        edits = split
    ));
    let broken = change!(BreakSection, page = page, view = &space.view, at = 5);
    let broken = space.make(broken);
    assert_eq!(space.text(block), ["Five"]);
    assert_eq!(space.text(&broken.block.unwrap()), [""]);
    let join = |view: &str| space.apply(change!(JoinSection, page = page, view = view));
    assert!(join(&space.view).is_err());
    join(&broken.view.unwrap()).unwrap();
    assert_eq!(space.text(block), ["Five", ""]);
}

#[test]
fn views_are_tiled_moved_copied_and_turned_into_other_kinds() {
    let space = Space::new("arrange");
    let (page, view) = (&space.page, &space.view);
    let board = space.make(change!(AddWhiteboardBlock, page = page, after = view));
    let board = board.view.unwrap();
    let tile = Tile {
        column: 4,
        span: 8,
        rows: None,
    };
    space.make(change!(SetTile, page = page, view = &board, tile = tile));
    space.make(change!(
        MoveViews,
        page = page,
        view = &board,
        last_view = &board
    ));
    let answer = space.find(asked!(Views, page = page));
    assert!(answer.arranged);
    let shown: Vec<_> = answer
        .views
        .iter()
        .map(|view| (&view.id, view.tile))
        .collect();
    assert_eq!(shown, [(&board, Some(tile)), (view, None)]);

    let copied = change!(CopyBlock, page = page, source = page, view = view);
    space.make(copied);
    let math = space.make(change!(TurnIntoMath, page = page, view = view));
    let math = math.block.unwrap();
    let latex = space.find(asked!(Math, page = page, block = &math));
    assert_eq!(latex.text.as_deref(), Some("Five days"));
    let text = space.make(change!(TurnIntoText, page = page, block = &math));
    let view = text.view.unwrap();
    let code = space.make(change!(TurnIntoCode, page = page, view = &view));
    let code = code.block.unwrap();
    space.make(change!(
        SetCodeLanguage,
        page = page,
        block = &code,
        text = "rust"
    ));
    let read = space.find(asked!(Code, page = page, block = &code));
    assert_eq!(read.language.as_deref(), Some("rust"));
    let kinds = || -> Vec<_> { space.views().iter().map(|view| view.kind).collect() };
    assert!(kinds().contains(&BridgeBlockKind::Code));
    space.make(change!(
        RemoveViews,
        page = page,
        view = &board,
        last_view = &board
    ));
    assert!(!kinds().contains(&BridgeBlockKind::Whiteboard));
}

#[test]
fn a_block_kind_this_version_does_not_know_is_reported_by_its_name() {
    let view: BridgeView = crate::mirror::Mirror::mirror(liquid_core::View {
        id: liquid_core::ViewId::parse(&"01".repeat(16)).unwrap(),
        block: liquid_core::BlockId::parse(&"02".repeat(16)).unwrap(),
        title: String::new(),
        kind: liquid_core::BlockKind::Unknown("future".into()),
        tabs: Vec::new(),
        tile: None,
        joined: None,
    });
    assert_eq!(view.kind, BridgeBlockKind::Unknown);
    assert_eq!(view.kind_name.as_deref(), Some("future"));
}

#[test]
fn every_text_style_survives_the_way_to_the_core_and_back() {
    for style in [
        BridgeTextStyle::Paragraph,
        BridgeTextStyle::Heading1,
        BridgeTextStyle::Heading2,
        BridgeTextStyle::Heading3,
        BridgeTextStyle::Bullet,
        BridgeTextStyle::Numbered,
        BridgeTextStyle::Todo,
        BridgeTextStyle::Done,
        BridgeTextStyle::Quote,
        BridgeTextStyle::Toggle,
        BridgeTextStyle::Folded,
    ] {
        let kept: TextStyle = style.mirror();
        assert_eq!(Mirror::<BridgeTextStyle>::mirror(kept), style);
    }
    let deep: BridgeTextStyle = TextStyle::Heading(6).mirror();
    assert_eq!(deep, BridgeTextStyle::Heading3);
}
