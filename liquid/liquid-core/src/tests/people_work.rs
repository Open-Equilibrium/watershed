use std::collections::{BTreeMap, HashMap, HashSet};

use super::wander::{Dice, joined_by};
use super::*;
use crate::{
    Cell, Filter, Match, NewField, OptionId, RowId, RowQuery, SectionEdit, Sort, TabId, TabSetup,
    View, Work, WorkedOn,
};

const PEOPLE: usize = 1_000;

const APP: &str = r#"
import { app, connection } from "liquid:app";
export default app({ connections: { ours: connection(), theirs: connection() }, actions: {} });
"#;

type Within = Vec<(WorkedOn, String)>;
type Facts = BTreeMap<String, Within>;

struct Crew {
    here: Workspace<Flaky>,
    dice: Dice,
    page: PageId,
    agent: Actor,
    next: usize,
    ours: HashSet<OptionId>,
    rows: HashSet<RowId>,
    copied: HashSet<String>,
    named: HashMap<String, OptionId>,
    renamed: HashSet<String>,
    typed: HashMap<OptionId, String>,
    stranded: HashSet<String>,
    kinds: HashMap<ActionId, usize>,
    apps: usize,
}

struct Shown {
    pages: Vec<PageId>,
    tables: Vec<BlockId>,
}

fn person() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

fn everything() -> RowQuery {
    RowQuery {
        sorts: Vec::new(),
        filters: Vec::new(),
        unit: crate::GroupUnit::default(),
        within: None,
        start: 0,
        limit: 90,
        search: None,
        totals: Vec::new(),
    }
}

fn is_ours(text: &str) -> bool {
    let number = text.trim_start_matches('p').parse::<usize>();
    number.is_ok_and(|number| number >= PEOPLE)
}

fn is_named(name: &str) -> bool {
    name.starts_with('p') && is_ours(name)
}

fn our_words(text: &str) -> Vec<String> {
    let words = text.split(|ch: char| !ch.is_alphanumeric());
    words
        .filter(|word| is_ours(word))
        .map(str::to_owned)
        .collect()
}

fn at(path: &[&dyn std::fmt::Display]) -> String {
    let path: Vec<String> = path.iter().map(ToString::to_string).collect();
    path.join("/")
}

impl Crew {
    fn new(seed: u64) -> Self {
        let mut here = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut here);
        let table = commands::table_on(&mut here, &page, "Tasks");
        for name in ["Press", "Beta"] {
            let field = here.database(&table).unwrap().unwrap().fields[0].id.clone();
            let add = Mutation::AddRow {
                block: table.clone(),
                place: Place::Last,
                cells: vec![(field, Cell::Text(name.into()))],
            };
            apply(&mut here, add).unwrap();
        }
        let agent = commands::agent(&mut here, Template::CanManage.id());
        Self {
            here,
            dice: Dice(seed),
            page,
            agent,
            next: 0,
            ours: HashSet::new(),
            rows: HashSet::new(),
            copied: HashSet::new(),
            named: HashMap::new(),
            renamed: HashSet::new(),
            typed: HashMap::new(),
            stranded: HashSet::new(),
            kinds: HashMap::new(),
            apps: 0,
        }
    }

    fn shown(&mut self) -> Shown {
        let mut pages = Vec::new();
        for area in self.here.areas().unwrap() {
            pages.extend(
                self.here
                    .pages(&area.id)
                    .unwrap()
                    .into_iter()
                    .map(|page| page.id),
            );
        }
        let tables = self.here.tables().unwrap();
        Shown {
            pages,
            tables: tables.into_iter().map(|table| table.id).collect(),
        }
    }

    fn views(&mut self, page: &PageId) -> Vec<View> {
        self.here.views(page, 0, 50).unwrap_or_default()
    }

    fn text_facts(&mut self, page: &PageId, within: &Within, facts: &mut Facts) {
        for view in self.views(page) {
            let mut inside = within.clone();
            inside.push((WorkedOn::Block, String::new()));
            for paragraph in self
                .here
                .section(page, &view.block)
                .unwrap()
                .into_iter()
                .flatten()
            {
                for word in our_words(&paragraph.text()) {
                    facts.insert(at(&[&view.block, &word]), inside.clone());
                }
            }
            inside.push((WorkedOn::View, view.title.clone()));
            if view.kind == BlockKind::Database {
                let shown = self.here.database(&view.block).unwrap();
                inside.extend(shown.map(|shown| (WorkedOn::Table, shown.name)));
            }
            if is_ours(&view.title) {
                facts.insert(at(&[&view.id, &view.title]), inside.clone());
            }
            for tab in &view.tabs {
                let mut inside = inside.clone();
                inside.push((WorkedOn::Tab, tab.setup.name.clone()));
                let key = |what: &dyn std::fmt::Display| at(&[&view.id, &tab.id, what]);
                if is_ours(&tab.setup.name) {
                    facts.insert(key(&tab.setup.name), inside.clone());
                }
                for filter in &tab.setup.filters {
                    if let Match::Contains(text) = &filter.matches
                        && is_ours(text)
                    {
                        facts.insert(key(text), inside.clone());
                    }
                }
            }
            if view.kind != BlockKind::App {
                continue;
            }
            let inside = [within.clone(), vec![(WorkedOn::App, view.title.clone())]].concat();
            let app = self.here.app(page, &view.block).unwrap();
            if app.connections.contains_key("ours") {
                facts.insert(at(&[&view.block, &"ours"]), inside.clone());
            }
            for version in self.here.app_versions(&view.block).unwrap() {
                let kept = self.here.actions(std::slice::from_ref(&version.action));
                let kept = kept.is_ok_and(|kept| kept[0].actor == person());
                if version.in_use && kept {
                    facts.insert(at(&[&view.block, &"kept"]), inside.clone());
                }
            }
        }
    }

    fn facts(&mut self) -> Facts {
        self.here.docs.clear();
        let mut facts = Facts::new();
        let Shown { pages, tables } = self.shown();
        for page in pages {
            let area = self.here.area_of(&page).unwrap();
            let title = self.here.page_entry(&area, &page).unwrap().unwrap().title;
            let within = vec![(WorkedOn::Page, title.clone())];
            if is_ours(&title) {
                facts.insert(at(&[&page, &title]), within.clone());
            }
            self.text_facts(&page, &within, &mut facts);
        }
        for table in tables {
            let read = self.here.database(&table).unwrap().unwrap();
            let within = vec![(WorkedOn::Table, read.name.clone())];
            if is_ours(&read.name) {
                facts.insert(at(&[&table, &read.name]), within.clone());
            }
            let inside = |more: &[(WorkedOn, &str)]| -> Within {
                let more = more.iter().map(|(on, name)| (*on, (*name).to_owned()));
                within.iter().cloned().chain(more).collect()
            };
            for field in &read.fields {
                let of = (WorkedOn::Field, &*field.name);
                if is_ours(&field.name) {
                    facts.insert(at(&[&table, &field.id, &field.name]), inside(&[of]));
                }
                for option in field.options.iter().filter(|known| is_named(&known.name)) {
                    let kind = (WorkedOn::Kind, &*field.name);
                    let within = inside(&[of, kind, (WorkedOn::Option, &option.name)]);
                    facts.insert(at(&[&table, &option.id, &option.name]), within);
                }
            }
            for row in self.here.rows(&table, &everything()).unwrap().rows {
                let title = self.here.row_title(&table, &row.id).unwrap();
                let of = (WorkedOn::Row, &*title);
                if self.rows.contains(&row.id) {
                    facts.insert(at(&[&table, &row.id]), inside(&[of]));
                }
                for (field, cell) in &row.cells {
                    let Some(field) = read.fields.iter().find(|known| known.id == *field) else {
                        continue;
                    };
                    let field_name = &*field.name;
                    let within = [
                        of,
                        (WorkedOn::Field, field_name),
                        (WorkedOn::Kind, field_name),
                    ];
                    let key = |value: &dyn std::fmt::Display| {
                        at(&[&table, &row.id, &field.id, &"=", value])
                    };
                    for option in crate::values::ids(cell) {
                        let known = field
                            .options
                            .iter()
                            .find(|known| known.id.as_str() == option);
                        if let Some(known) = known
                            && let Some(held) = self.chosen_by_people(&known.id, &known.name)
                        {
                            let within = [&within[..], &[(WorkedOn::Option, &known.name)]].concat();
                            facts.insert(key(&held), inside(&within));
                        }
                    }
                    let text = cell.text(field);
                    if crate::values::ids(cell).is_empty() {
                        for name in crate::values::split_names(&text) {
                            let option = self.named.get(&name);
                            if let Some(held) =
                                option.and_then(|option| self.chosen_by_people(option, &name))
                            {
                                facts.insert(key(&held), inside(&within));
                            } else if is_ours(&name) && !self.renamed.contains(&name) {
                                facts.insert(key(&name), inside(&within));
                            }
                        }
                    }
                }
                if row.page {
                    let own = self.here.row_page(&table, &row.id).unwrap();
                    self.text_facts(&own, &inside(&[of]), &mut facts);
                }
            }
        }
        facts.retain(|fact, _| !self.copied.contains(fact));
        facts
    }

    fn chosen_by_people(&self, option: &OptionId, name: &str) -> Option<String> {
        let typed = self.typed.get(option).cloned();
        let ours = self.ours.contains(option).then(|| option.to_string());
        let name = (is_ours(name) && !is_named(name)).then(|| name.to_owned());
        typed.or(ours).or(name)
    }

    fn change(&mut self, by_person: bool) {
        self.next += 1;
        let Some(mutation) = self.some_change(by_person) else {
            return;
        };
        let adds_option = match &mutation {
            Mutation::AddOption { name, .. } => Some(name.clone()),
            _ => None,
        };
        let sets_kind = matches!(
            mutation,
            Mutation::SetFieldKind { .. } | Mutation::SetFieldSeveral { .. }
        );
        let copies = matches!(mutation, Mutation::DuplicateTable { .. });
        let before = copies.then(|| self.facts());
        if let Mutation::SetOption {
            block,
            field,
            option,
            name,
            ..
        } = &mutation
        {
            let read = self.here.database(block).unwrap().unwrap();
            let known = read.fields.iter().find(|known| known.id == *field);
            let known = known.and_then(|known| known.options.iter().find(|of| of.id == *option));
            if let Some(held) = known.and_then(|of| self.chosen_by_people(option, &of.name)) {
                self.named.insert(name.clone(), option.clone());
                if !self.ours.contains(option) {
                    self.typed.insert(option.clone(), held);
                }
            } else {
                self.renamed.insert(name.clone());
            }
        }
        let request = Request {
            actor: [self.agent.clone(), person()][usize::from(by_person)].clone(),
            origin: Origin::Ui,
            mutation,
        };
        let applied = self.here.apply(request);
        if let (Ok(applied), true) = (&applied, sets_kind) {
            self.kinds.insert(applied.action.clone(), self.next);
        }
        match applied.map(|applied| applied.created) {
            Ok(Some(Created::Option(option))) if self.next.is_multiple_of(2) => {
                self.named
                    .extend(adds_option.map(|name| (name, option.clone())));
                self.ours.insert(option);
            }
            Ok(Some(Created::Row(row))) if by_person => {
                self.rows.insert(row);
            }
            _ => {}
        }
        if let Some(before) = before {
            let copied = self.facts().into_keys();
            self.copied
                .extend(copied.filter(|fact| !before.contains_key(fact)));
        }
    }

    fn some_change(&mut self, by_person: bool) -> Option<Mutation> {
        let Shown { pages, tables } = self.shown();
        let number = self.next + if by_person { PEOPLE } else { 0 };
        let name = format!("{}{number}", if by_person { "p" } else { "a" });
        let block = self.dice.one_of(&tables)?.clone();
        let read = self.here.database(&block).unwrap().unwrap();
        let rows = self.here.rows(&block, &everything()).unwrap().rows;
        let field = self.dice.one_of(&read.fields[1..]).cloned();
        let options = field.iter().flat_map(|field| &field.options);
        let options = options.filter(|known| {
            let held = self.chosen_by_people(&known.id, &known.name);
            let theirs = held.is_none() && !is_ours(&known.name);
            [theirs, self.ours.contains(&known.id)][usize::from(by_person)]
        });
        let options: Vec<OptionId> = options.map(|known| known.id.clone()).collect();
        let dice = &mut self.dice;
        let row = dice.one_of(&rows).map(|row| row.id.clone());
        let mut page = dice.one_of(&pages)?.clone();
        let choice = dice.below(24);
        match choice {
            0..=6 => {
                let (field, row) = (field?, row?);
                let value = match field.kind {
                    _ if dice.below(9) == 0 => Cell::Empty,
                    FieldKind::Text => Cell::Text(number.to_string()),
                    FieldKind::Number => Cell::Number(number as f64),
                    FieldKind::Select if field.several => {
                        let held = rows.iter().find(|known| known.id == row)?.cell(&field.id);
                        let held = held.map(crate::values::ids).unwrap_or_default();
                        let held = held.into_iter().map(OptionId::stored);
                        let mut held: Vec<OptionId> = held.collect();
                        let more = dice.one_of(&options)?;
                        if !held.contains(more) {
                            held.push(more.clone());
                        }
                        Cell::Options(held)
                    }
                    FieldKind::Select => Cell::Select(dice.one_of(&options)?.clone()),
                    _ => return None,
                };
                let field = field.id;
                return Some(Mutation::SetCell {
                    block,
                    row,
                    field,
                    value,
                });
            }
            7 | 8 => {
                let title = (read.fields[0].id.clone(), Cell::Text(name));
                return Some(Mutation::AddRow {
                    block,
                    place: Place::Last,
                    cells: vec![title],
                });
            }
            9 => {
                let (field, color) = (field?.id, 1);
                return Some(Mutation::AddOption {
                    block,
                    field,
                    name,
                    color,
                });
            }
            10 => {
                let field = field?;
                let option = dice.one_of(&field.options)?.id.clone();
                let (field, color) = (field.id, 1);
                return Some(Mutation::SetOption {
                    block,
                    field,
                    option,
                    name,
                    color,
                });
            }
            11 => {
                let field = field?.id;
                return Some(Mutation::RenameField { block, field, name });
            }
            12 => {
                let kinds = [FieldKind::Text, FieldKind::Number, FieldKind::Select];
                return Some(Mutation::SetFieldKind {
                    block,
                    field: field?.id,
                    kind: *dice.one_of(&kinds)?,
                    several: false,
                });
            }
            13 => {
                let field = field?;
                return Some(Mutation::SetFieldSeveral {
                    block,
                    several: !field.several,
                    field: field.id,
                    rest: None,
                });
            }
            14 if dice.below(2) == 0 => page = self.here.row_page(&block, &row?).unwrap(),
            14 if by_person => return Some(Mutation::RenamePage { page, title: name }),
            15 if by_person => return Some(Mutation::RenameDatabase { block, name }),
            15 | 16 if !by_person => {
                let kinds = [FieldKind::Text, FieldKind::Number, FieldKind::Select];
                return Some(Mutation::AddField {
                    block,
                    place: Place::Last,
                    name,
                    kind: *dice.one_of(&kinds)?,
                });
            }
            _ => {}
        }
        let views = self.here.views(&page, 0, 50).unwrap_or_default();
        let view = self.dice.one_of(&views).cloned();
        let tables = usize::from(tables.len() < 4);
        match (choice, by_person) {
            (17, false) if tables > 0 => Some(match self.dice.below(2) {
                0 => Mutation::DuplicateTable {
                    page: self.page.clone(),
                    after: None,
                    table: block,
                    name,
                    tabs: vec![TabSetup::of(Layout::Table)],
                    id: None,
                },
                _ => Mutation::AddTableBlock {
                    page: self.page.clone(),
                    name,
                    fields: vec![NewField {
                        name: "Kind".into(),
                        kind: FieldKind::Select,
                        several: false,
                        options: vec!["One".into(), "Two".into()],
                        table: None,
                        formula: None,
                        prefix: None,
                    }],
                },
            }),
            (18, false) if self.apps < 2 => {
                self.apps += 1;
                Some(Mutation::CreateApp {
                    page: self.page.clone(),
                    after: None,
                    name,
                    entry: "app.ts".into(),
                    files: BTreeMap::from([("app.ts".into(), APP.into())]),
                })
            }
            (19, false) => Some(Mutation::AddTableView {
                page,
                after: None,
                table: block,
                title: name,
                tabs: vec![TabSetup::of(Layout::Table)],
            }),
            (18 | 19, _) if view.as_ref()?.kind == BlockKind::App => {
                let block = view?.block;
                Some(match (by_person, self.dice.below(2)) {
                    (true, 0) => Mutation::BindAppConnection {
                        page,
                        block,
                        alias: "ours".into(),
                        table: self.shown().tables[0].clone(),
                    },
                    (true, _) => Mutation::ApplyAppDraft {
                        page,
                        block,
                        number: 0,
                        confirm: false,
                    },
                    _ => Mutation::SetAppDraftFile {
                        page,
                        block,
                        path: "notes.ts".into(),
                        text: format!("export const note = {number};"),
                    },
                })
            }
            (20 | 21, _) if view.as_ref()?.kind == BlockKind::Database => {
                let view = view?;
                let tab = self.dice.one_of(&view.tabs)?.id.clone();
                self.tab_change((page, view), tab, name)
            }
            _ => {
                let sections: Vec<View> = views
                    .into_iter()
                    .filter(|view| view.kind == BlockKind::Section)
                    .collect();
                let Some(section) = self.dice.one_of(&sections) else {
                    return Some(Mutation::AddSection {
                        page,
                        after: None,
                        text: name,
                        id: None,
                    });
                };
                let insert = format!("{name} ");
                Some(Mutation::EditSection {
                    page,
                    block: section.block.clone(),
                    edits: vec![SectionEdit::Splice {
                        at: 1,
                        delete: 0,
                        insert,
                    }],
                })
            }
        }
    }

    fn tab_change(
        &mut self,
        (page, view): (PageId, View),
        tab: TabId,
        name: String,
    ) -> Option<Mutation> {
        let table = self.here.database(&view.block).unwrap()?;
        let field = table.fields[0].id.clone();
        let view = view.id;
        let change = match self.dice.below(5) {
            0 => Mutation::RenameTab {
                page,
                view,
                tab,
                name,
            },
            1 => Mutation::RenameView {
                page,
                view,
                title: name,
            },
            2 => Mutation::AddTab {
                page,
                view,
                after: None,
                setup: Box::new(TabSetup {
                    name,
                    ..TabSetup::of(Layout::Table)
                }),
            },
            3 => Mutation::SetTabSort {
                page,
                view,
                tab,
                sorts: vec![Sort {
                    field,
                    descending: true,
                }],
            },
            _ => Mutation::SetTabFilter {
                page,
                view,
                tab,
                filters: vec![Filter {
                    field,
                    matches: Match::Contains(name),
                }],
            },
        };
        Some(change)
    }

    fn meet(&mut self) {
        let base = self.here.store.inner.clone();
        let there = Workspace::open(Flaky {
            inner: base.clone(),
            ..Flaky::default()
        });
        for _ in 0..3 {
            let by_person = self.dice.below(2) == 0;
            self.change(by_person);
        }
        let mut written = self.facts();
        let here = std::mem::replace(&mut self.here, there.unwrap());
        for _ in 0..3 {
            let by_person = self.dice.below(2) == 0;
            self.change(by_person);
        }
        written.append(&mut self.facts());
        let mut there = std::mem::replace(&mut self.here, here);
        joined_by(&mut self.here, &mut there, base);
        let read = self.facts();
        let unread = written.into_keys().filter(|fact| fact.contains("/=/"));
        self.stranded
            .extend(unread.filter(|fact| !read.contains_key(fact)));
    }

    fn chosen(&mut self) -> Vec<ActionId> {
        let pending = self.here.store.review_ids().unwrap();
        let mut chosen: Vec<ActionId> = Vec::new();
        for _ in 0..=self.dice.below(3) {
            let next = self.dice.one_of(&pending).cloned();
            chosen.extend(next.filter(|next| !chosen.contains(next)));
        }
        chosen
    }
}

fn names(work: &[Work], within: &Within) -> bool {
    let named = |(on, name): &(WorkedOn, String)| {
        work.iter().any(|work| work.on == *on && work.name == *name)
    };
    within.iter().any(named)
}

fn was_hidden(crew: &Crew, chosen: &[ActionId], (fact, within): (&str, &Within)) -> bool {
    if crew.stranded.contains(fact) {
        return true;
    }
    let is_option = matches!(within.last(), Some((WorkedOn::Option, _)));
    if !is_option || fact.contains("/=/") {
        return false;
    }
    let name = fact.rsplit('/').next().unwrap_or_default();
    let number = name.trim_start_matches('p').parse::<usize>();
    let kinds = chosen.iter().filter_map(|action| crew.kinds.get(action));
    let mut kinds = kinds.map(|at| at + PEOPLE);
    number.is_ok_and(|number| kinds.any(|at| at > number))
}

fn values_in(facts: &Facts, on: WorkedOn, name: &str) -> Vec<usize> {
    let holds = |within: &Within| within.iter().any(|(known, of)| *known == on && of == name);
    let cells = facts
        .iter()
        .filter(|(key, within)| key.contains("/=/") && holds(within));
    let mut tables: HashMap<&str, HashSet<&str>> = HashMap::new();
    for (cell, _) in cells.filter_map(|(key, _)| key.split_once("/=/")) {
        let table = cell.split('/').next().unwrap_or_default();
        tables.entry(table).or_default().insert(cell);
    }
    tables.values().map(HashSet::len).collect()
}

fn reverts_take_no_work_untold(seed: u64) -> HashMap<&'static str, usize> {
    let mut crew = Crew::new(seed);
    let mut done: HashMap<&'static str, usize> = HashMap::new();
    let mut count = |what| *done.entry(what).or_default() += 1;
    for step in 0..60 {
        match crew.dice.below(12) {
            0 => {
                if matches!(crew.here.undo(&person()), Ok(Some(_))) {
                    count("undone");
                }
            }
            1 => {
                if matches!(crew.here.redo(&person()), Ok(Some(_))) {
                    count("redone");
                }
            }
            2 if crew.dice.below(3) == 0 => {
                crew.meet();
                count("met");
            }
            3 => {
                let chosen = crew.chosen();
                if chosen.is_empty() {
                    continue;
                }
                let before = crew.facts();
                let work = crew.here.work_reverted_with(&chosen).unwrap();
                let work = work.map(|taken| taken.work).unwrap_or_default();
                for work in work.iter().filter(|work| work.values > 0) {
                    let stand = values_in(&before, work.on, &work.name);
                    let fits = |stand: &usize| match work.on {
                        WorkedOn::Kind => work.values <= *stand,
                        _ => work.values == *stand,
                    };
                    let fits = stand.iter().any(fits);
                    assert!(fits, "seed {seed} step {step}: {stand:?} stand, {work:?}");
                }
                if crew.here.revert(&person(), &chosen).is_err() {
                    continue;
                }
                let after = crew.facts();
                for (fact, within) in before {
                    let hidden = was_hidden(&crew, &chosen, (&fact, &within));
                    let told = hidden || after.contains_key(&fact) || names(&work, &within);
                    assert!(
                        told,
                        "seed {seed} step {step}: {fact} in {within:?} {work:?}"
                    );
                }
                count(if work.is_empty() { "reverted" } else { "asked" });
            }
            4 => {
                let chosen = crew.chosen();
                if chosen.is_empty() {
                    continue;
                }
                let before = crew.facts();
                let Ok(all) = crew.here.revert_all(&person(), &chosen) else {
                    continue;
                };
                let after = crew.facts();
                for (fact, within) in before {
                    let hidden = was_hidden(&crew, &chosen, (&fact, &within));
                    let stays = hidden || after.contains_key(&fact);
                    assert!(stays, "seed {seed} step {step} all: {fact} in {within:?}");
                }
                count(if all.stayed.is_empty() {
                    "all"
                } else {
                    "stayed"
                });
            }
            choice => crew.change(choice % 2 == 0),
        }
    }
    done
}

#[test]
fn nothing_a_person_wrote_goes_with_a_revert_that_did_not_name_it() {
    let mut done: HashMap<&'static str, usize> = HashMap::new();
    for seed in 0..60 {
        for (what, times) in reverts_take_no_work_untold(seed) {
            *done.entry(what).or_default() += times;
        }
    }
    for what in [
        "undone", "redone", "met", "reverted", "asked", "all", "stayed",
    ] {
        assert!(done.get(what).is_some_and(|times| *times > 9), "{done:?}");
    }
}
