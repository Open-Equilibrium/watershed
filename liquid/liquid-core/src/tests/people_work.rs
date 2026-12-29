use std::collections::{BTreeMap, HashMap, HashSet};

use super::wander::{Dice, joined_by};
use super::*;
use crate::formula::Formula;
use crate::{
    Cell, FieldSetup, Filter, Match, OptionId, RowId, RowQuery, SectionEdit, Sort, TabId, TabSetup,
    TextMark, View, WorkDone, WorkedOn,
};

const PEOPLE: usize = 1_000;

const KINDS: [FieldKind; 5] = [
    FieldKind::Text,
    FieldKind::Number,
    FieldKind::Select,
    FieldKind::Date,
    FieldKind::Checkbox,
];

const APP: &str = r#"
import { app, connection } from "liquid:app";
export default app({ connections: { ours: connection(), theirs: connection() }, actions: {} });
"#;

const PEOPLES: [char; 5] = ['p', 'm', 'o', 'r', 'e'];

const TICK: &str = "a tick";

type Within = Vec<(WorkedOn, String)>;
type Facts = BTreeMap<String, Fact>;

#[derive(Clone, Debug, Default)]
struct Fact {
    within: Within,
    uses: Within,
}

impl From<Within> for Fact {
    fn from(within: Within) -> Self {
        Self {
            within,
            uses: Within::new(),
        }
    }
}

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
    hidden: HashSet<String>,
    linked: HashSet<String>,
    referred: HashSet<String>,
    kinds: HashMap<ActionId, usize>,
    apps: usize,
    started_again: bool,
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
        within: Vec::new(),
        empty_groups: None,
        start: 0,
        limit: 90,
        search: None,
        totals: Vec::new(),
    }
}

fn plain(text: &str) -> String {
    if matches!(text, "yes" | "true" | "1") {
        return TICK.to_owned();
    }
    let text = text.strip_suffix("-01-01").unwrap_or(text);
    match text.split_once(',') {
        Some((thousands, rest)) if rest.len() == 3 => format!("{thousands}{rest}"),
        _ => text.to_owned(),
    }
}

fn is_ours(text: &str) -> bool {
    let text = plain(text);
    let number = text.trim_start_matches('p').parse::<usize>();
    text == TICK || number.is_ok_and(|number| number >= PEOPLE)
}

fn cell_of(fact: &str) -> Option<&str> {
    fact.split_once("/=/").map(|(cell, _)| cell)
}

fn stays(facts: &Facts, fact: &str) -> bool {
    let ticked = fact.ends_with(TICK);
    let cell = cell_of(fact).filter(|_| ticked);
    let of_cell = |cell| facts.keys().any(|known| cell_of(known) == Some(cell));
    let mut in_text = ["/link/", "/word/"].into_iter();
    let in_text = in_text.find_map(|part| fact.find(part).map(|at| &fact[at..]));
    let elsewhere = |part| facts.keys().any(|known| known.ends_with(part));
    facts.contains_key(fact) || cell.is_some_and(of_cell) || in_text.is_some_and(elsewhere)
}

fn is_named(name: &str) -> bool {
    name.starts_with('p') && is_ours(name)
}

fn our_words(text: &str) -> Vec<String> {
    let signs: Vec<char> = text.chars().collect();
    let words = signs.chunk_by(|one, next| {
        let in_word = [one, next].iter().all(|sign| sign.is_alphanumeric());
        in_word && !(one.is_numeric() && next.is_alphabetic())
    });
    words
        .map(String::from_iter)
        .filter(|word| is_ours(word))
        .collect()
}

fn at(path: &[&dyn std::fmt::Display]) -> String {
    let path: Vec<String> = path.iter().map(ToString::to_string).collect();
    path.join("/")
}

impl Crew {
    fn new(seed: u64) -> Self {
        let mut here = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        run_apps(&mut here);
        let (_, page) = new_page(&mut here);
        let tables = ["Tasks", "Clients"].map(|name| {
            let table = commands::table_on(&mut here, &page, name);
            for name in ["Press", "Beta"] {
                let field = here.database(&table).unwrap().unwrap().fields[0].id.clone();
                let add = Mutation::AddRow {
                    block: table.clone(),
                    place: Place::Last,
                    cells: vec![(field, Cell::Text(name.into()))],
                };
                apply(&mut here, add).unwrap();
            }
            table
        });
        for (from, to) in [(0, 1), (1, 0)] {
            let add = Mutation::AddField {
                block: tables[from].clone(),
                place: Place::Last,
                name: "Of".into(),
                kind: FieldKind::Link,
            };
            let Created::Field(field) = created(&mut here, add) else {
                panic!("a field")
            };
            let link = Mutation::SetFieldLink {
                block: tables[from].clone(),
                field,
                table: Some(tables[to].clone()),
            };
            apply(&mut here, link).unwrap();
        }
        let area = here.area_of(&page).unwrap();
        let draft = commands::page_in(&mut here, &area, "Plan");
        add_text(&mut here, &draft, None, "Agenda");
        let save = Mutation::DuplicatePage {
            page: draft.clone(),
            template: true,
            with: crate::Copied::default(),
            id: None,
        };
        let Created::Page(template) = created(&mut here, save) else {
            panic!("a template")
        };
        apply(&mut here, Mutation::DeletePage { page: draft }).unwrap();
        let set = Mutation::SetPageTemplate {
            block: tables[0].clone(),
            template: Some(template),
        };
        apply(&mut here, set).unwrap();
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
            hidden: HashSet::new(),
            linked: HashSet::new(),
            referred: HashSet::new(),
            kinds: HashMap::new(),
            apps: 0,
            started_again: false,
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

    fn links_on_other_words(&mut self, to: &(WorkedOn, String)) -> usize {
        let pages = self.shown().pages;
        let mut blocks = HashSet::new();
        for page in pages {
            for view in self.views(&page) {
                let section = self.here.section(&page, &view.block).unwrap();
                let runs = section.into_iter().flatten().flat_map(|known| known.runs);
                for run in runs.filter(|run| !run.text.contains(PEOPLES)) {
                    for mark in &run.marks {
                        if let TextMark::Link(link) = mark
                            && let Some(page) = link.strip_prefix(crate::PAGE_LINK)
                            && let Some(uses) = self.named_page(&PageId::stored(page))
                            && uses.contains(to)
                        {
                            blocks.insert(view.block.clone());
                        }
                    }
                }
            }
        }
        blocks.len()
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
                    facts.insert(at(&[&view.block, &"word", &word]), inside.clone().into());
                }
                let marks = paragraph.runs.iter();
                let marks = marks.flat_map(|run| run.marks.iter().map(|mark| (&run.text, mark)));
                let of_row = within.iter().any(|(on, _)| *on == WorkedOn::Row);
                for (_, mark) in marks.filter(|(words, _)| words.contains(PEOPLES)) {
                    let from_template = |to: &&str| of_row && *to == page.as_str();
                    if let TextMark::Link(link) = mark
                        && let Some(page) = link.strip_prefix(crate::PAGE_LINK)
                        && !from_template(&page)
                        && let Some(uses) = self.named_page(&PageId::stored(page))
                    {
                        let known = facts.entry(at(&[&view.block, &"link", &page])).or_default();
                        known.within.extend(inside.clone());
                        known.uses.extend(uses);
                    }
                }
            }
            inside.push((WorkedOn::View, view.title.clone()));
            let mut fields = Vec::new();
            if view.kind == BlockKind::Database {
                let shown = self.here.database(&view.block).unwrap();
                inside.extend(
                    shown
                        .iter()
                        .map(|shown| (WorkedOn::Table, shown.name.clone())),
                );
                fields = shown.map(|shown| shown.fields).unwrap_or_default();
            }
            if is_ours(&view.title) {
                facts.insert(at(&[&view.id, &view.title]), inside.clone().into());
            }
            for tab in &view.tabs {
                let mut inside = inside.clone();
                inside.push((WorkedOn::Tab, tab.setup.name.clone()));
                let key = |what: &dyn std::fmt::Display| at(&[&view.id, &tab.id, what]);
                if is_ours(&tab.setup.name) {
                    facts.insert(key(&tab.setup.name), inside.clone().into());
                }
                for filter in &tab.setup.filters {
                    if let Match::Contains(text) = &filter.matches
                        && is_ours(text)
                    {
                        facts.insert(key(text), inside.clone().into());
                    }
                }
                let filtered = tab.setup.filters.iter().map(|filter| &filter.field);
                let sorted = tab.setup.sorts.iter().map(|sort| &sort.field);
                let used = filtered.chain(sorted).chain(&tab.setup.group);
                for field in fields
                    .iter()
                    .skip(1)
                    .filter(|field| used.clone().any(|id| *id == field.id))
                {
                    let fact = Fact {
                        within: inside.clone(),
                        uses: vec![(WorkedOn::Field, field.name.clone())],
                    };
                    facts.insert(key(&at(&[&"->", &field.id])), fact);
                }
            }
            if view.joined.is_some() {
                self.joined_facts((page, &view), &inside, facts);
            }
            if view.kind != BlockKind::App {
                continue;
            }
            let inside = [within.clone(), vec![(WorkedOn::App, view.title.clone())]].concat();
            let app = self.here.app(page, &view.block).unwrap();
            if app.connections.contains_key("ours") {
                facts.insert(at(&[&view.block, &"ours"]), inside.clone().into());
            }
            for version in self.here.app_versions(&view.block).unwrap() {
                let kept = self.here.actions(std::slice::from_ref(&version.action));
                let kept = kept.is_ok_and(|kept| kept[0].actor == person());
                if version.in_use && kept {
                    facts.insert(at(&[&view.block, &"kept"]), inside.clone().into());
                }
            }
        }
    }

    fn named_page(&mut self, page: &PageId) -> Option<Within> {
        let known = |title: String| vec![(WorkedOn::Page, title)];
        if let Some((table, row)) = self.here.row_of(page).unwrap() {
            let title = self.here.row_title(&table, &row).ok()?;
            let name = self.here.any_table_name(&table).unwrap_or_default();
            let live = self.here.live_row_page(page).unwrap().is_some();
            return live.then(|| vec![(WorkedOn::Row, title), (WorkedOn::Table, name)]);
        }
        let area = self.here.area_of(page).ok()?;
        let entry = self.here.page_entry(&area, page).unwrap();
        entry.map(|entry| known(entry.title))
    }

    fn joined_facts(&mut self, (page, view): (&PageId, &View), within: &Within, facts: &mut Facts) {
        let shown = self.here.joined_tables(&Permission::Owner, page, &view.id);
        let shown = shown.unwrap();
        let joined = shown.tables.iter().filter(|table| table.id != view.block);
        let joined: Vec<_> = joined.collect();
        for table in &joined {
            let fact = Fact {
                within: within.clone(),
                uses: vec![(WorkedOn::Table, table.name.clone())],
            };
            facts.insert(at(&[&view.id, &"joins", &table.id]), fact);
        }
        for column in shown
            .columns
            .iter()
            .filter(|column| is_ours(&column.field.name))
        {
            let mut uses = Within::new();
            for member in column.members.iter().filter(|_| column.named) {
                let fields = self.here.database(&member.table).unwrap().unwrap().fields;
                let name = fields.into_iter().find(|field| field.id == member.field);
                uses.extend(name.map(|field| (WorkedOn::Field, field.name)));
                let table = self.here.any_table_name(&member.table).unwrap_or_default();
                uses.push((WorkedOn::Table, table));
            }
            if !uses.is_empty() {
                if let [only] = joined[..] {
                    uses.push((WorkedOn::Table, only.name.clone()));
                }
                let within = within.clone();
                let key = at(&[&view.id, &"column", &column.field.name]);
                facts.insert(key, Fact { within, uses });
            }
        }
    }

    fn facts(&mut self) -> Facts {
        self.here.docs.clear();
        let mut facts = Facts::new();
        let Shown { pages, tables } = self.shown();
        for page in pages {
            let area = self.here.area_of(&page).unwrap();
            let entry = self.here.page_entry(&area, &page).unwrap().unwrap();
            let title = entry.title;
            let mut within = vec![(WorkedOn::Page, title.clone())];
            let mut next = entry.parent.clone();
            while let Some(above) = next.take() {
                let above = self.here.page_entry(&area, &above).unwrap();
                if let Some(above) = above.filter(|_| within.len() < 99) {
                    within.push((WorkedOn::Page, above.title));
                    next = above.parent;
                }
            }
            if is_ours(&title) {
                facts.insert(at(&[&page, &title]), within.clone().into());
            }
            let above = entry
                .parent
                .map(|above| (at(&[&page, &"under", &above]), above));
            if let Some((key, above)) = above.filter(|(key, _)| self.referred.contains(key)) {
                let uses = self.named_page(&above).unwrap_or_default();
                let within = within.clone();
                facts.insert(key, Fact { within, uses });
            }
            self.text_facts(&page, &within, &mut facts);
        }
        for table in tables {
            let read = self.here.database(&table).unwrap().unwrap();
            let within = vec![(WorkedOn::Table, read.name.clone())];
            if is_ours(&read.name) {
                facts.insert(at(&[&table, &read.name]), within.clone().into());
            }
            let inside = |more: &[(WorkedOn, &str)]| -> Within {
                let more = more.iter().map(|(on, name)| (*on, (*name).to_owned()));
                within.iter().cloned().chain(more).collect()
            };
            for field in &read.fields {
                let of = (WorkedOn::Field, &*field.name);
                if is_ours(&field.name) {
                    facts.insert(at(&[&table, &field.id, &field.name]), inside(&[of]).into());
                }
                let formula = Formula::parse(&field.formula);
                let named = formula.iter().flat_map(|formula| formula.references());
                for id in named.flat_map(|named| named.ids()) {
                    let used = read.fields.iter().find(|known| known.id.as_str() == *id);
                    let key = at(&[&field.id, &table, &"reads", id]);
                    let (_, number) = field.formula.rsplit_once(' ').unwrap_or_default();
                    if let Some(used) = used.filter(|_| is_ours(number)) {
                        let fact = Fact {
                            within: inside(&[of]),
                            uses: vec![(WorkedOn::Field, used.name.clone())],
                        };
                        facts.insert(key, fact);
                    }
                }
                for option in field.options.iter().filter(|known| is_named(&known.name)) {
                    let kind = (WorkedOn::Kind, &*field.name);
                    let within = inside(&[of, kind, (WorkedOn::Option, &option.name)]);
                    facts.insert(at(&[&table, &option.id, &option.name]), within.into());
                }
            }
            for row in self.here.rows(&table, &everything()).unwrap().rows {
                let title = self.here.row_title(&table, &row.id).unwrap();
                let of = (WorkedOn::Row, &*title);
                if self.rows.contains(&row.id) {
                    facts.insert(at(&[&table, &row.id]), inside(&[of]).into());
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
                    if let Cell::Links(rows) = cell {
                        let target = field.link.clone().unwrap();
                        let named = self.here.any_table_name(&target).unwrap();
                        for to in rows {
                            let title = self.here.row_title(&target, to).unwrap();
                            let fact = Fact {
                                within: inside(&within),
                                uses: vec![
                                    (WorkedOn::Row, title),
                                    (WorkedOn::Table, named.clone()),
                                ],
                            };
                            facts.insert(key(to), fact);
                        }
                        continue;
                    }
                    if let Cell::Agent(worker) = cell {
                        facts.insert(key(&worker.thread), inside(&within).into());
                        continue;
                    }
                    for option in crate::values::ids(cell) {
                        let known = field
                            .options
                            .iter()
                            .find(|known| known.id.as_str() == option);
                        if let Some(known) = known
                            && let Some(held) = self.chosen_by_people(&known.id, &known.name)
                        {
                            let within = [&within[..], &[(WorkedOn::Option, &known.name)]].concat();
                            facts.insert(key(&plain(&held)), inside(&within).into());
                        }
                    }
                    let text = cell.text(field);
                    if crate::values::ids(cell).is_empty() {
                        let names = match cell {
                            Cell::Checkbox(ticked) => {
                                ticked.then(|| "yes".to_owned()).into_iter().collect()
                            }
                            _ if is_ours(&text) => vec![text],
                            _ => crate::values::split_names(&text),
                        };
                        for name in names {
                            let option = self.named.get(&name);
                            if let Some(held) =
                                option.and_then(|option| self.chosen_by_people(option, &name))
                            {
                                facts.insert(key(&plain(&held)), inside(&within).into());
                            } else if is_ours(&name) && !self.renamed.contains(&name) {
                                facts.insert(key(&plain(&name)), inside(&within).into());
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
        let copies = match &mutation {
            Mutation::DuplicateTable { table, .. } => Some(table.clone()),
            _ => None,
        };
        let before = copies
            .is_some()
            .then(|| (self.facts(), self.shown().tables));
        if let Mutation::SetCell {
            block,
            row,
            field,
            value: Cell::Links(to),
        } = &mutation
        {
            let links = to.iter().map(|to| at(&[block, row, field, &"=", to]));
            self.linked.extend(links);
        }
        if let Mutation::MovePage {
            page,
            parent: Some(above),
            ..
        } = &mutation
        {
            self.referred.insert(at(&[page, &"under", above]));
        }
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
        let is_new = above_in(&mutation);
        let request = Request {
            actor: [self.agent.clone(), person()][usize::from(by_person)].clone(),
            origin: Origin::Ui,
            mutation,
        };
        let starts_again = matches!(request.mutation, Mutation::StartPagesAgain { .. });
        let applied = match self.here.apply(request) {
            Ok(Applied {
                created: Some(Created::Proposal(proposal)),
                ..
            }) if starts_again => {
                let owner = Permission::Owner;
                self.here.approve(&person(), &owner, &proposal)
            }
            applied => applied,
        };
        self.started_again |= starts_again && !by_person && applied.is_ok();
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
            Ok(Some(Created::Page(page))) if by_person => {
                let under = is_new.map(|above| at(&[&page, &"under", &above]));
                self.referred.extend(under);
            }
            _ => {}
        }
        if let (Some((before, known)), Some(from)) = (before, copies) {
            let copied = self.facts().into_keys();
            let copied = copied.filter(|fact| !before.contains_key(fact));
            self.copied.extend(copied);
            let tables = self.shown().tables.into_iter();
            for table in tables.filter(|table| !known.contains(table)) {
                let links = self.linked.iter();
                let links = links.filter_map(|link| link.strip_prefix(from.as_str()));
                self.copied
                    .extend(links.map(|link| format!("{table}{link}")));
            }
        }
    }

    fn run(&mut self) {
        for table in self.shown().tables {
            let read = self.here.database(&table).unwrap().unwrap();
            let links = read.fields.iter().filter(|field| field.link.is_some());
            let links: Vec<_> = links.collect();
            let rows = self.here.rows(&table, &everything()).unwrap().rows;
            let (Some(field), Some(row)) = (self.dice.one_of(&links), self.dice.one_of(&rows))
            else {
                continue;
            };
            let target = field.link.clone().unwrap();
            let Ok(found) = self.here.rows(&target, &everything()) else {
                continue;
            };
            let Some(to) = self.dice.one_of(&found.rows).map(|row| row.id.clone()) else {
                continue;
            };
            let (doc, index) = self.here.database_index(&table).unwrap();
            let to_cell = Cell::Links(vec![to.clone()]);
            crate::database::set_cell(
                doc,
                index,
                &table,
                &row.id,
                &field.id,
                &to_cell,
                (false, &[]),
            )
            .unwrap();
            self.linked
                .insert(at(&[&table, &row.id, &field.id, &"=", &to]));
            let run = self.here.record_run(
                &crate::AutomationId::new().unwrap(),
                Permission::Owner,
                vec![Document::Table(table)],
                Vec::new(),
                crate::automation::Told::default(),
                &mut Vec::new(),
            );
            run.unwrap();
            return;
        }
    }

    fn assign(&mut self) {
        self.next += 1;
        for table in self.shown().tables {
            let read = self.here.database(&table).unwrap().unwrap();
            let mut fields = read.fields.iter();
            let field = fields.find(|field| field.kind == FieldKind::Agent);
            let rows = self.here.rows(&table, &everything()).unwrap().rows;
            let (Some(field), Some(row)) = (field, self.dice.one_of(&rows)) else {
                continue;
            };
            let worker = crate::Worker {
                host: "desk".into(),
                host_name: "Desk".into(),
                thread: (self.next + PEOPLE).to_string(),
                agent: None,
                message: String::new(),
                shared: false,
                rows: 0,
            };
            let (doc, index) = self.here.database_index(&table).unwrap();
            crate::database::set_worker(doc, index, &table, &row.id, &field.id, &worker).unwrap();
            let run = self.here.record_run(
                &crate::AutomationId::new().unwrap(),
                Permission::Owner,
                vec![Document::Table(table)],
                Vec::new(),
                crate::automation::Told::default(),
                &mut Vec::new(),
            );
            run.unwrap();
            return;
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
        let read_block = block.clone();
        let mut page = dice.one_of(&pages)?.clone();
        let choice = dice.below(33);
        match choice {
            0..=6 => {
                let (field, row) = (field?, row?);
                let value = match field.kind {
                    _ if dice.below(9) == 0 => Cell::Empty,
                    FieldKind::Text if by_person => Cell::Text(match dice.below(4) {
                        0 => "yes".into(),
                        1 => format!("{number:04}-01-01"),
                        2 => format!("{},{:03}", number / 1_000, number % 1_000),
                        _ => number.to_string(),
                    }),
                    FieldKind::Text => Cell::Text(name),
                    FieldKind::Number if by_person => Cell::Number(number as f64),
                    FieldKind::Number => Cell::Number(0.),
                    FieldKind::Date => Cell::Date(format!("{number:04}-01-01")),
                    FieldKind::Checkbox => Cell::Checkbox(by_person),
                    FieldKind::Link if by_person => {
                        let rows = self.here.rows(&field.link?, &everything()).unwrap().rows;
                        Cell::Links(vec![self.dice.one_of(&rows)?.id.clone()])
                    }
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
            7 if !by_person => {
                let id = |from: usize| format!("{:032x}", self.next * 100 + from);
                let added = crate::FieldChange {
                    field: FieldId::stored(&id(1)),
                    added: true,
                    name: name.clone(),
                    kind: FieldKind::Text,
                    several: false,
                    format: crate::NumberFormat::default(),
                    link: None,
                    formula: String::new(),
                    found: dice.below(2) == 0,
                };
                let held = field.as_ref().map(|field| field.kind);
                let own = match held {
                    Some(FieldKind::Text) => field.map(|field| field.id),
                    _ => None,
                };
                let more = dice.below(3) == 0;
                let into = own.or(more.then(|| added.field.clone()));
                let into = into.unwrap_or_else(|| read.fields[0].id.clone());
                let cells = |at: usize| vec![(into.clone(), Cell::Text(format!("{name}x{at}")))];
                let mut written: Vec<_> = rows
                    .iter()
                    .take(1 + dice.below(3))
                    .enumerate()
                    .map(|(at, row)| crate::RowChange::of(row.id.clone(), cells(at)))
                    .collect();
                let new = RowId::stored(&id(2));
                written.push(crate::RowChange::new(new, cells(9)));
                let change = crate::TableChange {
                    fields: Vec::from_iter(more.then_some(added)),
                    rows: written,
                    ..crate::TableChange::of(block)
                };
                let tables = vec![change];
                return Some(Mutation::ChangeTables { tables });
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
                let kinds = KINDS;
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
            31 => {
                let written = rows.iter().filter(|row| row.page);
                let written: Vec<_> = written.map(|row| row.id.clone()).collect();
                return Some(Mutation::StartPagesAgain {
                    block,
                    rows: vec![dice.one_of(&written)?.clone()],
                    template: None,
                });
            }
            32 => page = self.here.row_page(&block, &row?).unwrap(),
            14 if dice.below(2) == 0 => page = self.here.row_page(&block, &row?).unwrap(),
            14 if by_person => return Some(Mutation::RenamePage { page, title: name }),
            15 if by_person => return Some(Mutation::RenameDatabase { block, name }),
            15 | 16 if !by_person => {
                let kinds = [&KINDS[..], &[FieldKind::Agent]].concat();
                return Some(Mutation::AddField {
                    block,
                    place: Place::Last,
                    name,
                    kind: *dice.one_of(&kinds)?,
                });
            }
            24 => {
                let known = read.fields.iter();
                let known = known.filter(|field| field.kind == FieldKind::Formula);
                let known: Vec<_> = known.collect();
                let Some(set) = dice.one_of(&known) else {
                    return by_person.then_some(Mutation::AddField {
                        block,
                        place: Place::Last,
                        name,
                        kind: FieldKind::Formula,
                    });
                };
                let read = field.filter(|field| field.kind != FieldKind::Formula)?;
                return Some(Mutation::SetFieldFormula {
                    block,
                    field: set.id.clone(),
                    formula: format!("{{{}}} & {number}", read.id),
                });
            }
            25 if by_person => {
                let above = dice.one_of(&pages)?.clone();
                return Some(match dice.below(2) {
                    0 => Mutation::MovePage {
                        page,
                        parent: Some(above),
                        place: Place::Last,
                    },
                    _ if pages.len() > 6 => return None,
                    _ => Mutation::CreatePage {
                        area: self.here.area_of(&above).unwrap(),
                        parent: Some(above),
                        title: name,
                        id: None,
                        table: None,
                    },
                });
            }
            25 if pages.len() < 5 => {
                return Some(Mutation::CreatePage {
                    area: self.here.area_of(&page).unwrap(),
                    parent: None,
                    title: name,
                    id: None,
                    table: None,
                });
            }
            _ => {}
        }
        let mut to = self.dice.one_of(&pages)?.clone();
        if let Some(row) = some_row(&mut self.dice, &rows) {
            to = self.here.row_page(&read_block, &row).unwrap();
        }
        let mut views = self.here.views(&page, 0, 50).unwrap_or_default();
        if matches!(choice, 18 | 19) && self.apps > self.dice.below(2) {
            page = self.page.clone();
            views = self.here.views(&page, 0, 50).unwrap_or_default();
            views.retain(|view| view.kind == BlockKind::App);
        }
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
                    fields: vec![FieldSetup {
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
                let versions = self.here.app_versions(&block).unwrap_or_default().len();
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
                        number: u32::try_from(versions).unwrap() + 1,
                        confirm: false,
                    },
                    (false, 0) => Mutation::SetAppDraftCheck {
                        page,
                        block,
                        summary: "Works".into(),
                    },
                    _ => Mutation::SetAppDraftFile {
                        page,
                        block,
                        path: "notes.ts".into(),
                        text: format!("export const note = {number};"),
                    },
                })
            }
            (26, true) if view.as_ref()?.kind == BlockKind::Section => {
                let block = view?.block;
                let text = text_of(&mut self.here, &page, &block)?;
                let lines: Vec<&str> = text.split('\n').collect();
                let line = self.dice.below(lines.len());
                let above = lines[..line].iter().map(|line| 1 + line.chars().count());
                let above: usize = above.sum();
                let end = above + 1 + lines[line].chars().count();
                let start = above + 1 + self.dice.below(end - above);
                Some(Mutation::EditSection {
                    page,
                    block,
                    edits: vec![SectionEdit::Mark {
                        start: start.min(end - 1).max(above + 1),
                        end,
                        mark: TextMark::Link(format!("{}{to}", crate::PAGE_LINK)),
                    }],
                })
            }
            (27, _) if view.as_ref()?.kind == BlockKind::Section => {
                let view = view?;
                let text = text_of(&mut self.here, &page, &view.block)?;
                let starts = text.chars().enumerate().filter(|(_, ch)| *ch == '\n');
                let starts: Vec<usize> = starts.map(|(at, _)| at + 1).collect();
                Some(Mutation::BreakSection {
                    page,
                    view: view.id,
                    at: *self.dice.one_of(&starts)?,
                    id: None,
                })
            }
            (28, _) if view.as_ref()?.kind == BlockKind::Section => Some(Mutation::JoinSection {
                page,
                view: view?.id,
            }),
            (29 | 30, true) if view.as_ref()?.kind == BlockKind::Database => {
                let view = view?;
                let shown = self.here.joined_tables(&Permission::Owner, &page, &view.id);
                let column = shown.ok().and_then(|shown| {
                    let column = self.dice.one_of(&shown.columns)?;
                    Some(column.field.id.clone())
                });
                Some(match column.filter(|_| view.joined.is_some()) {
                    Some(column) => Mutation::NameColumn {
                        page,
                        view: view.id,
                        column,
                        name,
                    },
                    None => Mutation::SetViewTables {
                        page,
                        view: view.id,
                        tables: vec![view.block, block],
                    },
                })
            }
            (20 | 21, _) if view.as_ref()?.kind == BlockKind::Database => {
                let view = view?;
                let tab = self.dice.one_of(&view.tabs)?.id.clone();
                self.tab_change((page, view), tab, (name, by_person))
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
                        text: format!("more\n{name}"),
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
        (name, by_person): (String, bool),
    ) -> Option<Mutation> {
        let table = self.here.database(&view.block).unwrap()?;
        let mut field = table.fields[0].id.clone();
        if by_person {
            field = self.dice.one_of(&table.fields)?.id.clone();
        }
        let view = view.id;
        let change = match self.dice.below(if by_person { 7 } else { 5 }) {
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
            5 | 6 => Mutation::SetTabGroup {
                page,
                view,
                tab,
                group: Some(field),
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
        let mut there = Workspace::open(Flaky {
            inner: base.clone(),
            ..Flaky::default()
        })
        .unwrap();
        run_apps(&mut there);
        for _ in 0..3 {
            let by_person = self.dice.below(2) == 0;
            self.change(by_person);
        }
        let mut written = self.facts();
        let here = std::mem::replace(&mut self.here, there);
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
            .extend(unread.filter(|fact| !stays(&read, fact)));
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

fn above_in(mutation: &Mutation) -> Option<PageId> {
    match mutation {
        Mutation::CreatePage { parent, .. } => parent.clone(),
        _ => None,
    }
}

fn some_row(dice: &mut Dice, rows: &[crate::Row]) -> Option<RowId> {
    let row = dice.one_of(rows)?.id.clone();
    (dice.below(2) == 0).then_some(row)
}

fn names(work: &[WorkDone], fact: &Fact) -> bool {
    let told = |of: &Within, counts: fn(&WorkDone) -> bool| {
        let named = |(on, name): &(WorkedOn, String)| {
            let mut same = work
                .iter()
                .filter(|work| work.on == *on && work.name == *name);
            same.any(counts)
        };
        of.iter().any(named)
    };
    told(&fact.within, |work| work.shaped || work.values > 0)
        || told(&fact.uses, |work| work.uses > 0)
}

fn was_hidden(crew: &Crew, chosen: &[ActionId], (fact, known): (&str, &Fact)) -> bool {
    if crew.stranded.contains(fact) {
        return true;
    }
    let is_option = matches!(known.within.last(), Some((WorkedOn::Option, _)));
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
    let holds = |fact: &Fact| {
        let mut within = fact.within.iter();
        within.any(|(known, of)| *known == on && of == name)
    };
    let cells = facts
        .iter()
        .filter(|(key, fact)| key.contains("/=/") && holds(fact));
    let mut tables: HashMap<&str, HashSet<&str>> = HashMap::new();
    for (cell, _) in cells.filter_map(|(key, _)| key.split_once("/=/")) {
        let table = cell.split('/').next().unwrap_or_default();
        tables.entry(table).or_default().insert(cell);
    }
    tables.values().map(HashSet::len).collect()
}

fn unseen(crew: &Crew, facts: &Facts) -> usize {
    let held = (crew.linked.iter())
        .chain(&crew.stranded)
        .chain(&crew.hidden);
    let held = held.filter(|fact| !stays(facts, fact));
    held.filter_map(|fact| cell_of(fact))
        .collect::<HashSet<_>>()
        .len()
}

fn uses_in(facts: &Facts, on: WorkedOn, name: &str) -> usize {
    let holds = |fact: &Fact| {
        fact.uses
            .iter()
            .any(|(known, of)| *known == on && of == name)
    };
    let used = facts.iter().filter(|(_, fact)| holds(fact));
    let places = used.map(|(key, _)| cell_of(key).or(key.split('/').next()));
    places.collect::<HashSet<_>>().len()
}

fn reverts_take_no_work_untold(seed: u64) -> HashMap<&'static str, usize> {
    let mut crew = Crew::new(seed);
    let mut done: HashMap<&'static str, usize> = HashMap::new();
    let mut count = |what| *done.entry(what).or_default() += 1;
    for step in 0..75 {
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
                let of_app =
                    |fact: &String| ["/ours", "/kept"].iter().any(|part| fact.ends_with(part));
                if before.keys().any(of_app) {
                    count("in an App");
                }
                let work = crew.here.work_reverted_with(&chosen).unwrap();
                let work = work.map(|taken| taken.work).unwrap_or_default();
                let unseen = unseen(&crew, &before);
                for work in work.iter().filter(|work| work.on == WorkedOn::Row) {
                    let named = (work.on, work.name.clone());
                    let used = uses_in(&before, work.on, &work.name)
                        + crew.links_on_other_words(&named)
                        + unseen;
                    assert!(
                        work.uses <= used,
                        "seed {seed} step {step}: {used} used, {work:?}"
                    );
                }
                for work in work.iter().filter(|work| work.values > 0) {
                    let mut stand = values_in(&before, work.on, &work.name);
                    stand.push(0);
                    let fits = |stand: &usize| {
                        work.values <= stand + unseen
                            && (work.on == WorkedOn::Kind || work.values >= *stand)
                    };
                    let fits = stand.iter().any(fits);
                    assert!(
                        fits,
                        "seed {seed} step {step}: {stand:?} and {unseen}, {work:?}"
                    );
                }
                if crew.here.revert(&person(), &chosen).is_err() {
                    continue;
                }
                let after = crew.facts();
                let hides = |work: &&WorkDone| [WorkedOn::Kind, WorkedOn::Table].contains(&work.on);
                let hides: Vec<WorkDone> = work.iter().filter(hides).cloned().collect();
                for (fact, known) in before {
                    if cell_of(&fact).is_some() && !stays(&after, &fact) && names(&hides, &known) {
                        crew.hidden.insert(fact.clone());
                    }
                    let hidden = was_hidden(&crew, &chosen, (&fact, &known));
                    let told = hidden || stays(&after, &fact) || names(&work, &known);
                    assert!(
                        told,
                        "seed {seed} step {step}: {fact} in {known:?} {work:?}"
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
                for (fact, known) in before {
                    let hidden = was_hidden(&crew, &chosen, (&fact, &known));
                    let kept = hidden || stays(&after, &fact);
                    assert!(kept, "seed {seed} step {step} all: {fact} in {known:?}");
                }
                count(if all.stayed.is_empty() {
                    "all"
                } else {
                    "stayed"
                });
            }
            5 if crew.dice.below(3) == 0 => crew.assign(),
            6 if crew.dice.below(3) == 0 => crew.run(),
            choice => crew.change(choice % 2 == 0),
        }
    }
    if crew.started_again {
        count("started again");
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
    for what in ["in an App", "started again"] {
        assert!(done.contains_key(what), "{done:?}");
    }
}
