use std::slice::from_ref;

use liquid_core::{
    ActionId, Actor, Applied, AreaId, BlockId, Created, Document, Error, FieldId, FieldKind,
    Layout, Left, LineId, LineSetup, LineStyle, Mutation, Origin, PageId, Place, Purge, Request,
    RowId, TabId, TabSetup, Template, ViewId,
};

use crate::common::*;

const LISTS: [List; 6] = [
    List::Views,
    List::Pages,
    List::Rows,
    List::Fields,
    List::Lines,
    List::Tabs,
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum List {
    Views,
    Pages,
    Rows,
    Fields,
    Lines,
    Tabs,
}

struct Lists {
    w: Workspace,
    area: AreaId,
    page: PageId,
    table: BlockId,
    view: ViewId,
    lines: BlockId,
}

fn place<T>(after: Option<&str>, id: impl Fn(&str) -> T) -> Place<T> {
    after.map_or(Place::First, |after| Place::After(id(after)))
}

fn line(label: &str) -> LineSetup {
    LineSetup {
        label: label.into(),
        formula: "1".into(),
        style: LineStyle::Plain,
    }
}

impl Lists {
    fn new() -> Self {
        let (mut w, area, page) = private_page("Trip");
        let (table, view) = table(&mut w, &page, "Costs");
        let (lines, _) = calculation(&mut w, &page);
        Self {
            w,
            area,
            page,
            table,
            view,
            lines,
        }
    }

    fn adding(&self, list: List, after: Option<&str>) -> Mutation {
        let (page, block) = (self.page.clone(), self.table.clone());
        match list {
            List::Views => Mutation::AddSection {
                id: None,
                page,
                after: after.map(|id| ViewId::parse(id).unwrap()),
                text: "Pack".into(),
            },
            List::Pages => Mutation::CreatePage {
                area: self.area.clone(),
                parent: None,
                title: "Packing".into(),
                id: None,
                table: None,
            },
            List::Rows => Mutation::AddRow {
                block,
                place: place(after, |id| RowId::parse(id).unwrap()),
                cells: Vec::new(),
            },
            List::Fields => Mutation::AddField {
                block,
                place: place(after, |id| FieldId::parse(id).unwrap()),
                name: "Cost".into(),
                kind: FieldKind::Number,
            },
            List::Lines => Mutation::AddLine {
                page,
                block: self.lines.clone(),
                after: after.map(|id| LineId::parse(id).unwrap()),
                line: line("Rent"),
            },
            List::Tabs => Mutation::AddTab {
                page,
                view: self.view.clone(),
                after: after.map(|id| TabId::parse(id).unwrap()),
                setup: Box::new(TabSetup::of(Layout::Table)),
            },
        }
    }

    fn add(&mut self, list: List, after: Option<&str>) -> String {
        let mutation = self.adding(list, after);
        let id = match created(&mut self.w, mutation) {
            Created::Block { view, .. } => view.to_string(),
            Created::Page(page) => page.to_string(),
            Created::Row(row) => row.to_string(),
            Created::Field(field) => field.to_string(),
            Created::Line(line) => line.to_string(),
            Created::Tab(tab) => tab.to_string(),
            other => panic!("{list:?} made {other:?}"),
        };
        if list == List::Pages {
            self.shift(list, &id, after);
        }
        id
    }

    fn shift(&mut self, list: List, id: &str, after: Option<&str>) {
        let page = |id: &str| PageId::parse(id).unwrap();
        let view = |id: &str| ViewId::parse(id).unwrap();
        let row = |id: &str| RowId::parse(id).unwrap();
        let moved = match list {
            List::Views => Mutation::MoveViews {
                page: self.page.clone(),
                first: view(id),
                last: view(id),
                after: after.map(view),
            },
            List::Pages => Mutation::MovePage {
                page: page(id),
                parent: None,
                place: place(after, page),
            },
            _ => Mutation::MoveRow {
                block: self.table.clone(),
                row: row(id),
                place: place(after, row),
                group: None,
                from: None,
                sub: None,
            },
        };
        apply(&mut self.w, moved).unwrap();
    }

    fn remove(&mut self, list: List, id: &str) -> ActionId {
        let (page, block) = (self.page.clone(), self.table.clone());
        let removed = match list {
            List::Views => Mutation::RemoveView {
                page,
                view: ViewId::parse(id).unwrap(),
            },
            List::Pages => Mutation::DeletePage {
                page: PageId::parse(id).unwrap(),
            },
            List::Rows => Mutation::RemoveRow {
                block,
                row: RowId::parse(id).unwrap(),
            },
            List::Fields => Mutation::RemoveField {
                block,
                field: FieldId::parse(id).unwrap(),
            },
            List::Lines => Mutation::RemoveLine {
                page,
                block: self.lines.clone(),
                line: LineId::parse(id).unwrap(),
            },
            List::Tabs => Mutation::RemoveTab {
                page,
                view: self.view.clone(),
                tab: TabId::parse(id).unwrap(),
            },
        };
        apply(&mut self.w, removed).unwrap().action
    }

    fn shown(&mut self, list: List) -> Vec<String> {
        let w = &mut self.w;
        match list {
            List::Views => {
                let views = w.views(&self.page, 0, usize::MAX).unwrap();
                views.iter().map(|view| view.id.to_string()).collect()
            }
            List::Pages => {
                let pages = w.pages(&self.area).unwrap();
                pages.iter().map(|page| page.id.to_string()).collect()
            }
            List::Rows => {
                let rows = w.rows(&self.table, &all()).unwrap().rows;
                rows.iter().map(|row| row.id.to_string()).collect()
            }
            List::Fields => {
                let fields = w.database(&self.table).unwrap().unwrap().fields;
                fields.iter().map(|field| field.id.to_string()).collect()
            }
            List::Lines => {
                let read = w.calculation(&self.page, &self.lines).unwrap().unwrap();
                read.lines.iter().map(|line| line.id.to_string()).collect()
            }
            List::Tabs => {
                let view = w.view(&self.page, &self.view).unwrap().unwrap();
                view.tabs.iter().map(|tab| tab.id.to_string()).collect()
            }
        }
    }

    fn revert(&mut self, action: &ActionId) {
        self.w.revert(&owner(), from_ref(action)).unwrap();
    }

    fn document(&self, list: List) -> Document {
        match list {
            List::Pages => Document::Area(self.area.clone()),
            List::Rows | List::Fields => Document::Table(self.table.clone()),
            _ => Document::Page(self.page.clone()),
        }
    }

    fn device(&mut self) -> Self {
        let store = self.w.replace_store(Default::default());
        self.w.replace_store(store.clone());
        Self {
            w: Workspace::open(store).unwrap(),
            area: self.area.clone(),
            page: self.page.clone(),
            table: self.table.clone(),
            view: self.view.clone(),
            lines: self.lines.clone(),
        }
    }

    fn receive(&mut self, list: List, other: &mut Self) {
        let document = self.document(list);
        receive(&mut self.w, &mut other.w, &document);
        if list == List::Pages {
            for page in other.shown(list) {
                let page = Document::Page(PageId::parse(&page).unwrap());
                receive(&mut self.w, &mut other.w, &page);
            }
        }
    }

    fn tied(&mut self, list: List) -> [String; 4] {
        let first = self.add(list, None);
        let last = self.add(list, Some(&first));
        let mut other = self.device();
        let here = self.add(list, Some(&first));
        let there = other.add(list, Some(&first));
        self.exchange(list, &mut other);
        let shown = self.shown(list);
        assert!(shown[1..3].contains(&here) && shown[1..3].contains(&there));
        assert_eq!((&shown[0], &shown[3]), (&first, &last), "{list:?}");
        shown[..4].to_vec().try_into().unwrap()
    }

    fn exchange(&mut self, list: List, other: &mut Self) {
        self.receive(list, other);
        other.receive(list, self);
        assert_eq!(self.shown(list), other.shown(list), "{list:?}");
    }
}

#[test]
fn what_comes_back_stands_below_what_was_added_in_its_place() {
    for list in LISTS {
        for _ in 0..6 {
            let mut lists = Lists::new();
            let first = lists.add(list, None);
            let middle = lists.add(list, Some(&first));
            let last = lists.add(list, Some(&middle));
            let removed = lists.remove(list, &middle);
            let added = lists.add(list, Some(&first));
            lists.revert(&removed);
            let shown = lists.shown(list);
            assert_eq!(shown[..4], [&*first, &added, &middle, &last], "{list:?}");
            let below = lists.add(list, Some(&middle));
            let above = lists.add(list, Some(&added));
            let shown = lists.shown(list);
            let expected = [&*first, &added, &above, &middle, &below, &last];
            assert_eq!(shown[..6], expected, "{list:?}");
        }
    }
}

#[test]
fn what_is_added_at_an_end_stays_there_when_a_deleted_neighbour_returns() {
    for list in [List::Rows, List::Pages, List::Views] {
        for _ in 0..6 {
            let mut lists = Lists::new();
            let gone = lists.add(list, None);
            let removed = lists.remove(list, &gone);
            let added = lists.add(list, None);
            lists.revert(&removed);
            assert_eq!(lists.shown(list)[..2], [added, gone], "{list:?}");
        }
    }
    for _ in 0..6 {
        let mut lists = Lists::new();
        let last = |lists: &mut Lists| {
            let page = lists.adding(List::Pages, None);
            let Created::Page(page) = created(&mut lists.w, page) else {
                panic!("a Page")
            };
            page.to_string()
        };
        let gone = last(&mut lists);
        let removed = lists.remove(List::Pages, &gone);
        let added = last(&mut lists);
        lists.revert(&removed);
        let shown = lists.shown(List::Pages);
        assert_eq!(shown[shown.len() - 2..], [gone, added]);
    }
}

#[test]
fn what_two_devices_add_at_once_has_one_order_and_takes_more_in_between() {
    for list in LISTS {
        let mut lists = Lists::new();
        let [first, one, two, last] = lists.tied(list);
        let between = lists.add(list, Some(&one));
        let shown = lists.shown(list);
        let expected = [&*first, &one, &between, &two, &last];
        assert_eq!(shown[..5], expected, "{list:?}");

        let mut other = lists.device();
        let here = lists.add(list, Some(&one));
        let there = other.add(list, Some(&one));
        lists.exchange(list, &mut other);
        let shown = lists.shown(list);
        assert_eq!((&shown[1], &shown[4]), (&one, &between), "{list:?}");
        assert!(shown[2..4].contains(&here) && shown[2..4].contains(&there));
        let mut expected = shown.clone();
        for at in [2, 3, 5] {
            let added = lists.add(list, Some(&expected[at]));
            expected.insert(at + 1, added);
            assert_eq!(lists.shown(list), expected, "{list:?}");
        }
        other.receive(list, &mut lists);
        assert_eq!(other.shown(list), expected, "{list:?}");
    }
}

#[test]
fn adding_between_two_equals_is_undone_after_one_of_them_moved() {
    for list in [List::Views, List::Pages, List::Rows] {
        for moved in 0..2 {
            let mut lists = Lists::new();
            let [_, one, two, last] = lists.tied(list);
            let between = lists.add(list, Some(&one));
            let added = lists.w.history(None, 1).unwrap()[0].id.clone();
            lists.shift(list, [&one, &two][moved], Some(&last));
            let mut expected = lists.shown(list);
            let done = match list {
                List::Pages => {
                    let ids = lists.w.history(None, 3).unwrap();
                    assert_eq!(ids[1].id, added);
                    lists.w.revert(&owner(), &[added, ids[2].id.clone()])
                }
                _ => lists.w.revert(&owner(), from_ref(&added)),
            };
            assert_eq!(done.unwrap().left, Left::default(), "{list:?}");
            expected.retain(|id| *id != between);
            assert_eq!(lists.shown(list), expected, "{list:?}");
        }
    }
}

#[test]
fn an_order_stays_when_the_entry_above_moves_is_deleted_or_is_purged() {
    for list in [List::Views, List::Pages, List::Rows] {
        for by in ["move", "delete", "purge"] {
            if by == "purge" && list != List::Pages {
                continue;
            }
            let mut lists = Lists::new();
            let [first, one, two, last] = lists.tied(list);
            let between = lists.add(list, Some(&one));
            let more = lists.add(list, Some(&between));
            if by == "move" {
                lists.shift(list, &one, Some(&last));
            } else {
                lists.remove(list, &one);
            }
            if by == "purge" {
                let page = Purge::Page(PageId::parse(&one).unwrap());
                lists.w.purge(&owner(), &page).unwrap();
            }
            for _ in 0..2 {
                let shown = lists.shown(list);
                let expected = [&*first, &between, &more, &two, &last];
                assert_eq!(shown[..5], expected, "{list:?} {by}");
                lists = lists.device();
            }
            let added = lists.add(list, Some(&between));
            let shown = lists.shown(list);
            assert_eq!(shown[1..4], [between, added, more], "{list:?} {by}");
        }
    }
}

#[test]
fn a_copied_page_keeps_the_order_of_equals() {
    let named = |lists: &mut Lists, page: &PageId| texts(&mut lists.w, page).concat();
    for _ in 0..6 {
        let mut lists = Lists::new();
        let [_, one, two, _] = lists.tied(List::Views);
        lists.add(List::Views, Some(&one));
        for (id, text) in [(one, "one"), (two, "two")] {
            let views = lists.w.views(&lists.page, 0, usize::MAX).unwrap();
            let view = views.iter().find(|view| view.id.to_string() == id).unwrap();
            let edit = splice(&lists.page, &view.block, 1, 0, text);
            apply(&mut lists.w, edit).unwrap();
        }
        let copy = Mutation::DuplicatePage {
            page: lists.page.clone(),
            template: false,
            with: Default::default(),
            id: None,
        };
        let Created::Page(copy) = created(&mut lists.w, copy) else {
            panic!("a Page")
        };
        let page = lists.page.clone();
        assert_eq!(named(&mut lists, &copy), named(&mut lists, &page));
    }
}

#[test]
fn adding_between_equals_changes_nothing_of_another_author() {
    for table_view in [false, true] {
        for _ in 0..4 {
            let mut lists = Lists::new();
            let agent = scribe(&mut lists.w, Template::CanEdit);
            let list = if table_view { List::Rows } else { List::Views };
            let first = lists.add(list, None);
            let own = lists.add(list, Some(&first));
            let last = lists.add(list, Some(&own));
            lists.shift(list, &own, Some(&last));
            let moved = lists.w.history(None, 1).unwrap()[0].id.clone();
            let theirs = lists.adding(list, Some(&first));
            let theirs = by(&mut lists.w, &agent, theirs).unwrap();
            lists.revert(&moved);
            let marks = lists.w.review_marks(&lists.page).unwrap();
            let shown = lists.shown(list);

            let added = lists.add(list, Some(&shown[1]));
            let step = lists.w.history(None, 1).unwrap()[0].id.clone();
            assert_eq!(lists.shown(list)[1..4], [&*shown[1], &added, &shown[2]]);
            assert_eq!(lists.w.review_marks(&lists.page).unwrap(), marks);
            let pending = lists.w.to_review().unwrap();
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0].action, theirs.action);
            let kept = lists.w.later_change(from_ref(&theirs.action)).unwrap();
            assert!(kept.is_none());
            let undone = lists.w.undo(&owner()).unwrap().unwrap();
            assert_eq!(undone.left, Left::default());
            assert_eq!(lists.shown(list), shown);
            lists.revert(&undone.action);
            assert_eq!(lists.shown(list)[1..4], [&*shown[1], &added, &shown[2]]);
            assert!(lists.w.later_change(from_ref(&step)).unwrap().is_none());
        }
    }
}

#[test]
fn an_agent_that_may_edit_adds_between_two_equals() {
    for list in LISTS.into_iter().filter(|list| *list != List::Pages) {
        let mut lists = Lists::new();
        let agent = scribe(&mut lists.w, Template::CanEdit);
        let [_, one, two, last] = lists.tied(list);
        let between = lists.adding(list, Some(&one));
        by(&mut lists.w, &agent, between).unwrap();
        let shown = lists.shown(list);
        assert_eq!([&shown[1], &shown[3], &shown[4]], [&one, &two, &last]);
        let pending = lists.w.to_review().unwrap();
        assert_eq!(pending.len(), 1, "{list:?}");
    }
}

fn by(w: &mut Workspace, actor: &Actor, mutation: Mutation) -> Result<Applied, Error> {
    w.apply(Request {
        actor: actor.clone(),
        origin: Origin::Cli,
        mutation,
    })
}
