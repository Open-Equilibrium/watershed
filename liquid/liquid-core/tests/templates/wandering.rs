use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::apps::HABITS;
use super::rows::links;
use super::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, AutomationSetup, Grant, Origin, Place, Request, RoleId,
    Sensitive, Step, Target, Template as Role,
};

fn known<T: serde::de::DeserializeOwned>(id: &str) -> T {
    serde_json::from_value(id.into()).unwrap()
}

type Ids = BTreeSet<String>;
type Copies = BTreeMap<String, String>;
type Owned = BTreeMap<String, (String, Vec<String>)>;

const RUNS: &str = "Runs";
const PLAIN: &str = r#"import { app } from "liquid:app";

export default app({ queries: {}, actions: {} });
"#;

pub(super) struct Random(pub(super) u64);

impl Random {
    pub(super) fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }

    pub(super) fn of<T: Clone>(&mut self, among: &[T]) -> Option<T> {
        (!among.is_empty()).then(|| among[self.below(among.len())].clone())
    }

    fn some<T: Clone>(&mut self, among: &[T]) -> Vec<T> {
        let mut kept = among.to_vec();
        kept.retain(|_| self.below(3) > 0);
        kept
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Kept {
    columns: Ids,
    places: Copies,
}

impl Kept {
    fn read(view: &liquid_core::View) -> Self {
        let told = format!("{:?}", view.joined);
        let (columns, places) = told.split_once("ranks: ").unwrap_or_default();
        let key = |piece: &&str| piece.len() == 65 && piece.as_bytes()[32] == b'/';
        let columns = columns.split('"').filter(key).map(str::to_owned);
        let mut pieces = places.split('"');
        let mut places = Copies::new();
        while let Some(place) = pieces.by_ref().find(key) {
            let beside = pieces.nth(1).unwrap();
            places.insert(place.to_owned(), beside.to_owned());
        }
        Self {
            columns: columns.collect(),
            places,
        }
    }

    fn tables(&self) -> impl Iterator<Item = &str> {
        let keys = self.columns.iter().chain(self.places.keys());
        let beside = self.places.values().map(String::as_str);
        keys.map(|key| table_in(key)).chain(beside)
    }

    fn renamed(&self, new: &impl Fn(&String) -> String, rowless: &Ids) -> Self {
        let turned = |key: &str| {
            let table = new(&table_in(key).to_owned());
            format!("{table}{}", &key[32..])
        };
        let places = self.places.iter().filter(|(place, beside)| {
            !rowless.contains(table_in(place)) && !rowless.contains(*beside)
        });
        Self {
            columns: self.columns.iter().map(|key| turned(key)).collect(),
            places: places
                .map(|(place, beside)| (turned(place), new(beside)))
                .collect(),
        }
    }
}

fn table_in(key: &str) -> &str {
    &key[..32]
}

#[derive(Clone, Debug, PartialEq)]
struct Sheet {
    title: String,
    name: String,
    area: AreaId,
    parent: Option<String>,
    template: bool,
    shows: Vec<String>,
    apps: Vec<String>,
    links: Vec<String>,
    joins: Vec<Kept>,
}

#[derive(Clone, Debug, Default)]
struct Shared {
    name: String,
    tables: Vec<String>,
    on: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Grid {
    name: String,
    area: AreaId,
    template: Option<String>,
    row_pages: Vec<String>,
    makes: Vec<(String, AreaId, Option<String>)>,
}

#[derive(Clone, Default)]
struct State {
    pages: BTreeMap<String, Sheet>,
    tables: BTreeMap<String, Grid>,
    apps: BTreeMap<String, Shared>,
    listed: Copies,
}

impl State {
    fn read(w: &mut Workspace, owned: &Owned) -> Self {
        let mut state = Self::default();
        let sheet = |w: &mut Workspace, page: &PageId| {
            let views = w.views(page, 0, usize::MAX).unwrap();
            let of = |kind| views.iter().filter(move |view| view.kind == kind);
            let tables = of(BlockKind::Database).flat_map(|view| view.tables());
            let apps = of(BlockKind::App).map(|view| view.block.to_string());
            (
                tables.map(BlockId::to_string).collect(),
                apps.collect(),
                links(w, page),
                of(BlockKind::Database).map(Kept::read).collect(),
            )
        };
        for area in w.areas().unwrap() {
            for entry in w.pages(&area.id).unwrap() {
                let (shows, apps, links, joins) = sheet(w, &entry.id);
                let known = Sheet {
                    name: entry.title.clone(),
                    title: entry.title,
                    area: area.id.clone(),
                    parent: entry.parent.map(|parent| parent.to_string()),
                    template: entry.template,
                    shows,
                    apps,
                    links,
                    joins,
                };
                state.pages.insert(entry.id.to_string(), known);
            }
        }
        let tables = w.every_table().unwrap().into_iter();
        for table in tables.filter(|table| table.name != RUNS) {
            let mut kept = Grid {
                name: table.name.clone(),
                area: table.area.clone(),
                template: table.template.map(|own| own.to_string()),
                row_pages: Vec::new(),
                makes: Vec::new(),
            };
            for row in w.rows(&table.id, &all()).unwrap().rows {
                let page = w.row_page(&table.id, &row.id).unwrap();
                let (shows, apps, links, joins) = sheet(w, &page);
                let known = Sheet {
                    title: String::new(),
                    name: format!("row of {}", table.name),
                    area: table.area.clone(),
                    parent: None,
                    template: false,
                    shows,
                    apps,
                    links,
                    joins,
                };
                state.pages.insert(page.to_string(), known);
                kept.row_pages.push(page.to_string());
            }
            state.tables.insert(table.id.to_string(), kept);
        }
        for automation in w.automations().unwrap() {
            let Some(Trigger::RowAdded(table)) = automation.setup.trigger else {
                continue;
            };
            let Some(table) = state.tables.get_mut(table.as_str()) else {
                continue;
            };
            for step in automation.setup.steps {
                if let Step::CreatePage {
                    template,
                    area,
                    parent,
                    ..
                } = step.act
                {
                    let parent = parent.map(|parent| parent.to_string());
                    let parent = parent.filter(|parent| state.pages.contains_key(parent));
                    table.makes.push((template.to_string(), area, parent));
                }
            }
        }
        for (page, sheet) in &state.pages {
            for app in &sheet.apps {
                let known = state.apps.entry(app.clone()).or_insert_with(|| {
                    let (name, tables) = owned.get(app).cloned().unwrap_or_default();
                    Shared {
                        name,
                        tables,
                        on: Vec::new(),
                    }
                });
                known.on.push(page.clone());
            }
        }
        let listed = w.apps().unwrap().into_iter();
        let listed = listed.map(|app| (app.id.to_string(), app.page.to_string()));
        state.listed = listed.collect();
        for (app, page) in &state.listed {
            let shown = state.apps.get(app).map(|app| app.on.contains(page));
            assert_eq!(shown, Some(true), "{app} is listed where it is shown");
        }
        assert_eq!(state.listed.len(), state.apps.len(), "every App is listed");
        state
    }

    fn named<'a>(&self, ids: impl Iterator<Item = &'a String>) -> Vec<BlockId> {
        let mut ids: Vec<&String> = ids.collect();
        ids.sort_by_key(|id| &self.tables[*id].name);
        ids.into_iter().map(|id| known(id)).collect()
    }

    fn path(&self, id: &str) -> Vec<&str> {
        let mut path = Vec::new();
        let mut at = Some(id);
        while let Some(id) = at {
            let (name, above) = match self.tables.get(id) {
                Some(table) => (&table.name, &table.template),
                None => (&self.pages[id].title, &self.pages[id].parent),
            };
            path.push(name.as_str());
            at = above.as_deref();
        }
        path
    }

    fn row_table(&self, page: &str) -> Option<&String> {
        let holds = |table: &Grid| table.row_pages.iter().any(|own| own == page);
        let mut tables = self.tables.iter();
        tables.find(|(_, table)| holds(table)).map(|(id, _)| id)
    }

    fn template_of(&self, page: &str) -> Option<String> {
        if let Some(table) = self.tables.get(page) {
            return table.template.clone();
        }
        if let Some(table) = self.row_table(page) {
            return self.tables[table].template.clone();
        }
        if let Some(app) = self.apps.get(page) {
            if let Some(table) = app.tables.first() {
                return self.tables[table].template.clone();
            }
            let on: Vec<_> = app.on.iter().map(|page| self.around(page)).collect();
            let shared = on[0].iter();
            let mut shared = shared.filter(|own| on.iter().all(|around| around.contains(own)));
            return shared.next().cloned();
        }
        let mut at = Some(page.to_owned());
        while let Some(page) = at.take() {
            let known = self.pages.get(&page)?;
            if known.template {
                return Some(page);
            }
            at.clone_from(&known.parent);
        }
        None
    }

    fn around(&self, page: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut at = self.template_of(page);
        while let Some(own) = at {
            let parent = self.pages[&own].parent.clone();
            at = parent.and_then(|parent| self.template_of(&parent));
            found.push(own);
        }
        found
    }

    pub(super) fn below(&self, root: &str) -> Vec<String> {
        let mut found = vec![root.to_owned()];
        let mut at = 0;
        while at < found.len() {
            let parent = Some(found[at].clone());
            let below = self.pages.iter().filter(|(_, page)| page.parent == parent);
            found.extend(below.map(|(id, _)| id.clone()));
            at += 1;
        }
        found
    }

    fn whole(&self, template: &str) -> Ids {
        let mut whole: Ids = self.below(template).into_iter().collect();
        for (id, table) in &self.tables {
            if table
                .template
                .as_ref()
                .is_some_and(|own| whole.contains(own))
            {
                whole.insert(id.clone());
                whole.extend(table.row_pages.iter().cloned());
            }
        }
        for (id, app) in &self.apps {
            if match app.tables.first() {
                Some(table) => whole.contains(table),
                None => app.on.iter().all(|page| whole.contains(page)),
            } {
                whole.insert(id.clone());
            }
        }
        whole
    }

    fn own(&self, template: &str) -> Ids {
        let mut own = self.whole(template);
        own.retain(|id| match self.tables.get(id) {
            Some(table) => table.template.as_deref() == Some(template),
            None => self.template_of(id).as_deref() == Some(template),
        });
        own
    }

    fn seen(&self, page: &str) -> impl Iterator<Item = String> {
        let page = &self.pages[page];
        page.shows.iter().chain(&page.apps).cloned()
    }

    fn area(&self, id: &str) -> Option<&AreaId> {
        let page = self.pages.get(id).map(|page| &page.area);
        page.or_else(|| self.tables.get(id).map(|table| &table.area))
    }

    fn shown_too(&self, base: &mut Ids, mut next: Vec<String>, around: &[String]) {
        while let Some(id) = next.pop() {
            if let Some(app) = self.apps.get(&id) {
                let own = self.template_of(&id);
                if own.is_some_and(|own| !around.contains(&own)) && base.insert(id) {
                    next.extend(app.tables.iter().cloned());
                }
                continue;
            }
            let Some(table) = self.tables.get(&id) else {
                continue;
            };
            let own = table.template.as_ref();
            if own.is_some_and(|own| !around.contains(own)) && base.insert(id) {
                for page in &table.row_pages {
                    base.insert(page.clone());
                    next.extend(self.seen(page));
                }
            }
        }
    }

    fn refers(&self, within: &Ids) -> Ids {
        let mut refers = Ids::new();
        for id in within {
            if let Some(page) = self.pages.get(id) {
                refers.extend(self.seen(id).chain(page.links.iter().cloned()));
            }
            if let Some(table) = self.tables.get(id) {
                refers.extend(
                    table
                        .makes
                        .iter()
                        .filter_map(|(_, _, parent)| parent.clone()),
                );
            }
        }
        refers.retain(|id| !within.contains(id));
        refers
    }

    fn is_row_of(&self, page: &str, tables: &Ids) -> bool {
        self.row_table(page)
            .is_some_and(|table| tables.contains(table))
    }

    fn offers(&self, template: &str) -> bool {
        let below = self.below(template).into_iter();
        let mut seen = below.flat_map(|page| self.seen(&page).collect::<Vec<_>>());
        seen.any(|part| self.template_of(&part).is_none())
    }

    fn beside(&self, table: &str, row_page: &str) -> bool {
        let Some(own) = &self.tables[table].template else {
            return false;
        };
        let shown = self.row_table(row_page);
        let shown = shown.filter(|table| self.tables[*table].template.is_none());
        let pages = self.below(own);
        shown.is_some_and(|table| pages.iter().any(|id| self.pages[id].shows.contains(table)))
    }

    fn has(&self, key: &str) -> bool {
        self.tables.contains_key(table_in(key))
    }

    fn uses(&self, within: &Ids) -> Vec<String> {
        let tables = within.iter().filter_map(|id| self.tables.get(id));
        let makes = tables.flat_map(|table| &table.makes);
        makes.map(|(template, ..)| template.clone()).collect()
    }
}

impl State {
    fn stays_behind(&self, copy: &Copy, start: &Ids, expected: &Expected) -> bool {
        let around = copy.around(self);
        let kept = |table: &String| {
            let own = self.tables[table].template.as_ref();
            own.is_some_and(|own| !around.contains(own))
        };
        let shows_kept = |along: &Ids| {
            along.iter().any(|id| {
                let far = expected.far.contains(id);
                let shown = self.pages.contains_key(id).then(|| self.seen(id));
                shown.into_iter().flatten().any(|id| {
                    let copy = expected.originals.get(&id).filter(|_| far);
                    let outside =
                        !along.contains(&id) && !copy.is_some_and(|id| along.contains(id));
                    outside
                        && match self.apps.get(&id) {
                            Some(app) => app.tables.iter().any(kept),
                            None => kept(&id),
                        }
                })
            })
        };
        let mut along = copy.base.clone();
        along.extend(expected.wholes.iter().flatten().cloned());
        along.extend(expected.again.iter().flat_map(|own| self.whole(own)));
        shows_kept(start) || shows_kept(&along)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Makes {
    Page,
    Template,
    Same,
}

struct Copy {
    root: String,
    fills: Option<String>,
    base: Ids,
    rowless: Ids,
    makes: Makes,
    within: Option<String>,
    area: AreaId,
}

impl Copy {
    fn around(&self, state: &State) -> Vec<String> {
        match (&self.fills, self.makes) {
            (Some(fills), _) => state.around(fills),
            (None, Makes::Same) => state.around(&self.root),
            (None, _) => Vec::new(),
        }
    }
}

struct Expected {
    originals: Copies,
    far: Ids,
    brought: Ids,
    wholes: Vec<Ids>,
    again: Option<String>,
}

fn model(state: &State, copy: &mut Copy, origins: &HashMap<String, Copies>) -> Expected {
    let left = state.refers(&copy.base);
    loop {
        let expected = brought(state, copy, origins);
        let around = copy.around(state);
        let mut along = copy.base.clone();
        along.extend(expected.wholes.iter().flatten().cloned());
        let mut missing = Ids::new();
        for whole in &expected.wholes {
            let far = whole.iter().any(|id| expected.far.contains(id));
            missing.extend(state.refers(whole).into_iter().map(|id| {
                let own = expected.originals.get(&id).filter(|_| far);
                own.cloned().unwrap_or(id)
            }));
        }
        missing.retain(|id| !along.contains(id) && !left.contains(id));
        let before = copy.base.len();
        state.shown_too(&mut copy.base, missing.into_iter().collect(), &around);
        if copy.base.len() == before {
            return expected;
        }
    }
}

fn brought(state: &State, copy: &Copy, origins: &HashMap<String, Copies>) -> Expected {
    let own = state.template_of(&copy.root);
    let around = state.around(&copy.root);
    let mut originals = own.as_ref().and_then(|own| origins.get(own)).cloned();
    let originals = originals.get_or_insert_default();
    let inside = (own.as_ref()).map_or_else(Ids::new, |own| state.whole(own));
    originals.retain(|_, known| inside.contains(known) || copy.base.contains(known));
    let far = |id: &str| match (&own, state.template_of(id)) {
        (Some(own), Some(by)) => !state.around(&by).contains(own) && !around.contains(&by),
        _ => true,
    };
    let meant = |id: &str, far: bool| match originals.get(id) {
        Some(known) if far && state.pages.get(known).is_some_and(|page| page.template) => {
            known.clone()
        }
        _ => id.to_owned(),
    };
    let moved = |id: &str| copy.makes != Makes::Page && copy.base.contains(id);
    let mut used: Vec<String> = Vec::new();
    for id in &copy.base {
        if let Some(table) = state.tables.get(id) {
            let far = far(id);
            used.extend(
                table
                    .makes
                    .iter()
                    .map(|(template, ..)| meant(template, far)),
            );
        }
    }
    if copy.makes == Makes::Page && copy.fills.is_none() {
        let own = own.iter().filter(|own| **own == copy.root);
        let below = own.flat_map(|own| state.below(own));
        used.extend(below.filter(|page| *page != copy.root && state.pages[page].template));
    }
    let mut all = Ids::new();
    while let Some(template) = used.pop() {
        if !moved(&template) && all.insert(template.clone()) {
            let whole = state.whole(&template);
            let uses = state.uses(&whole).into_iter();
            let uses = uses.filter(|used| !whole.contains(used));
            used.extend(uses.map(|used| meant(&used, far(&template))));
        }
    }
    let mut copied = copy.base.clone();
    if copy.makes == Makes::Same {
        let stays = state.whole(&copy.root);
        copied.retain(|id| !stays.contains(id));
    }
    let mut taken = Ids::new();
    loop {
        let before = taken.len();
        for template in &all {
            let far = far(template);
            let whole = state.whole(template);
            let refers = state.refers(&whole);
            let own = |id: &String| {
                let own = originals.get(id).filter(|_| far);
                own.is_some_and(|own| copied.contains(own) || moved(own))
            };
            let hit = |id: &String| copied.contains(id) || own(id);
            let makes = |used: &String| {
                let known = meant(used, far);
                taken.contains(&known)
                    || moved(&known) && (copy.makes == Makes::Template || known != *used)
            };
            let uses = state.uses(&whole);
            let mut uses = uses.iter().filter(|used| !whole.contains(*used));
            if refers.iter().any(hit) || uses.any(makes) {
                taken.insert(template.clone());
                copied.extend(whole);
            }
        }
        if taken.len() == before {
            break;
        }
    }
    let again = around.iter().rev().find(|id| taken.contains(*id)).cloned();
    taken.retain(|id| !around.contains(id));
    let mut tops = taken.clone();
    tops.retain(|id| {
        let mut others = taken.iter().filter(|other| *other != id);
        !others.any(|other| state.whole(other).contains(id))
    });
    let ids = state.pages.keys().chain(state.tables.keys());
    let ids = ids.chain(state.apps.keys());
    let ids = ids.filter(|id| far(id));
    let wholes = tops.iter().map(|id| state.whole(id)).collect();
    Expected {
        far: ids.cloned().collect(),
        originals: originals.clone(),
        brought: tops,
        wholes,
        again,
    }
}

struct Walk {
    w: Workspace,
    areas: Vec<AreaId>,
    agent: Actor,
    role: RoleId,
    runs: BlockId,
    owned: Owned,
    random: Random,
    names: usize,
    origins: HashMap<String, Copies>,
}

fn source<'a>(named: &'a str, sources: &'a BTreeMap<String, String>) -> Option<&'a String> {
    sources.get(named.split(' ').next()?)
}

impl Walk {
    fn new(seed: u64) -> Self {
        let mut w = workspace();
        run_apps(&mut w);
        let areas: Vec<AreaId> = ["Here", "There", "Secret"]
            .iter()
            .map(|name| area(&mut w, name))
            .collect();
        allow_grant(&mut w, "t", Role::CanEdit, Some(areas[0].clone()), None);
        let profile = AgentProfileId::new("scribe");
        let agent = w
            .agent_actor("desk", "t", Some(&profile), &mut vec![])
            .unwrap();
        let grant = Grant {
            target: Target::Area(areas[0].clone()),
            allows: Allows {
                read: true,
                apply: true,
                ..Allows::default()
            },
        };
        let role = common::role(&mut w, vec![grant], Sensitive::ALL.into());
        let runs = table_in_area(&mut w, &areas[0], RUNS);
        common::row(&mut w, &runs);
        Self {
            w,
            areas,
            agent,
            role,
            runs,
            owned: Owned::new(),
            random: Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            names: 0,
            origins: HashMap::new(),
        }
    }

    fn name(&mut self, kind: &str) -> String {
        self.names += 1;
        format!("{kind}{}", self.names)
    }

    fn any_page(&mut self, state: &State, keep: impl Fn(&str, &Sheet) -> bool) -> Option<PageId> {
        let pages = state.pages.iter().filter(|(id, page)| keep(id, page));
        let mut pages: Vec<(&Sheet, PageId)> = pages.map(|(id, page)| (page, known(id))).collect();
        pages.sort_by_key(|(page, _)| &page.name);
        let pages: Vec<PageId> = pages.into_iter().map(|(_, id)| id).collect();
        self.random.of(&pages)
    }

    fn page_in_a_template(
        &mut self,
        state: &State,
        keep: impl Fn(&Sheet) -> bool,
    ) -> Option<PageId> {
        let inside = |id: &str, page: &Sheet| keep(page) && state.template_of(id).is_some();
        match self.random.below(3) {
            0 => self.any_page(state, |_, page| keep(page)),
            _ => self.any_page(state, inside),
        }
    }

    fn state(&mut self) -> State {
        State::read(&mut self.w, &self.owned)
    }

    fn show_app(&mut self, state: &State) {
        let Some(page) = self.page_in_a_template(state, |_| true) else {
            return;
        };
        let mut apps: Vec<_> = state.apps.iter().collect();
        apps.sort_by_key(|(_, app)| &app.name);
        let apps: Vec<BlockId> = apps.into_iter().map(|(id, _)| known(id)).collect();
        if self.owned.is_empty() {
            let (app, _) = create_app(&mut self.w, &page, HABITS);
            let tables = self.w.every_table().unwrap().into_iter();
            let mut habits = tables.filter(|table| table.name == "Habits");
            let table = habits.next().unwrap().id;
            common::row(&mut self.w, &table);
            let own = vec![table.to_string()];
            let rename = RenameDatabase {
                block: table,
                name: self.name("t"),
            };
            apply(&mut self.w, rename).unwrap();
            let name = self.name("a");
            self.owned.insert(app.to_string(), (name, own));
            let (plain, _) = create_app(&mut self.w, &page, PLAIN);
            let name = self.name("a");
            self.owned.insert(plain.to_string(), (name, Vec::new()));
        } else if let Some(app) = self.random.of(&apps) {
            let show = AddAppView {
                page,
                after: None,
                app,
                title: String::new(),
            };
            let _ = apply(&mut self.w, show);
        }
    }

    fn take_app_off(&mut self, state: &State) {
        let from = self.any_page(state, |_, page| !page.apps.is_empty());
        let Some(page) = from else { return };
        let views = self.w.views(&page, 0, usize::MAX).unwrap();
        let mut views: Vec<_> = views.iter().collect();
        views.retain(|view| view.kind == BlockKind::App);
        let shown = |app: &BlockId| {
            let pages = state.pages.values().flat_map(|page| &page.apps);
            pages.filter(|known| *known == app.as_str()).count()
        };
        views.retain(|view| shown(&view.block) > 1);
        if let Some(view) = self.random.of(&views) {
            let view = view.id.clone();
            apply(&mut self.w, RemoveView { page, view }).unwrap();
        }
    }

    fn show_several(&mut self, state: &State) {
        let Some(page) = self.page_in_a_template(state, |page| !page.shows.is_empty()) else {
            return;
        };
        let mut views = self.w.views(&page, 0, usize::MAX).unwrap();
        views.retain(|view| view.kind == BlockKind::Database);
        let view = self.random.of(&views).unwrap();
        let mut tables = view.tables().to_vec();
        if tables.len() > 2 && self.random.below(2) == 0 {
            tables.remove(self.random.below(tables.len()));
        } else {
            let mut others = state.named(state.tables.keys());
            others.retain(|table| !tables.contains(table));
            for _ in 0..2 {
                if !others.is_empty() {
                    tables.push(others.remove(self.random.below(others.len())));
                }
            }
        }
        let (view, last) = (view.id, tables.last().unwrap().clone());
        let choose = SetViewTables {
            page: page.clone(),
            view: view.clone(),
            tables,
        };
        if apply(&mut self.w, choose).is_err() {
            return;
        }
        let row = self.w.rows(&last, &all()).unwrap().rows;
        if let Some(row) = row.first() {
            let first = MoveViewRow {
                page,
                view,
                block: last,
                row: row.id.clone(),
                place: Place::First,
                group: None,
                from: None,
                sub: None,
            };
            let _ = apply(&mut self.w, first);
        }
    }

    fn edit(&mut self) {
        let state = self.state();
        let tables = state.named(state.tables.keys());
        match self.random.below(12) {
            0 | 1 => {
                let parent = self.any_page(&state, |_, page| !page.title.is_empty());
                let parent = parent.filter(|_| self.random.below(2) == 0);
                let area = match &parent {
                    Some(parent) => state.pages[parent.as_str()].area.clone(),
                    None => self.random.of(&self.areas.clone()).unwrap(),
                };
                let create = CreatePage {
                    table: None,
                    id: None,
                    area,
                    parent,
                    title: self.name("p"),
                };
                let page = page_of(created(&mut self.w, create));
                if self.random.below(3) > 0 {
                    let name = self.name("t");
                    let (own, _) = table(&mut self.w, &page, &name);
                    common::row(&mut self.w, &own);
                }
            }
            2 | 3 => {
                let to = self.page_in_a_template(&state, |_| true);
                if let (Some(to), Some(table)) = (to, self.random.of(&tables)) {
                    let show = AddTableView {
                        page: to,
                        after: None,
                        table,
                        title: String::new(),
                        tabs: Vec::new(),
                    };
                    let _ = apply(&mut self.w, show);
                }
            }
            4 => {
                let from = self.any_page(&state, |_, _| true);
                let to = self.any_page(&state, |_, _| true);
                if let (Some(from), Some(to)) = (from, to) {
                    link_to(&mut self.w, &from, &to);
                }
            }
            5 => self.show_app(&state),
            6 => self.take_app_off(&state),
            7 | 8 => self.show_several(&state),
            _ => self.automate(&state),
        }
    }

    fn automate(&mut self, state: &State) {
        let bare = state
            .tables
            .iter()
            .filter(|(_, table)| table.makes.is_empty());
        let bare = state.named(bare.map(|(id, _)| id));
        let Some(table) = self.random.of(&bare) else {
            return;
        };
        let around = match &state.tables[table.as_str()].template {
            Some(own) => state.around(own),
            None => Vec::new(),
        };
        let usable = |page: &Sheet| match &page.parent {
            Some(parent) => (state.template_of(parent)).is_some_and(|own| around.contains(&own)),
            None => true,
        };
        let mut steps = Vec::new();
        for _ in 0..=self.random.below(2) {
            let template = self.any_page(state, |_, page| page.template && usable(page));
            let Some(template) = template else { return };
            let beside = |id: &str, _: &Sheet| state.beside(table.as_str(), id);
            let parent = match self.random.below(4) {
                0 => self.any_page(state, |_, _| true),
                1 | 2 => self.any_page(state, beside),
                _ => None,
            };
            let area = match &parent {
                Some(parent) => state.pages[parent.as_str()].area.clone(),
                None => self.random.of(&self.areas.clone()).unwrap(),
            };
            let step = Step::CreatePage {
                row: false,
                title: None,
                template,
                area,
                parent,
            };
            steps.push(step.into());
        }
        let setup = Box::new(AutomationSetup {
            outside: false,
            name: "Begin".into(),
            trigger: Some(Trigger::RowAdded(table)),
            conditions: Vec::new(),
            steps,
        });
        apply(&mut self.w, CreateAutomation { setup }).unwrap();
    }

    fn chosen_apps(&mut self, state: &State, pages: &Ids) -> Vec<BlockId> {
        let shown = pages.iter().flat_map(|page| &state.pages[page].apps);
        let shown: Ids = shown.cloned().collect();
        let mut shown: Vec<_> = shown.into_iter().collect();
        shown.retain(|id| state.template_of(id).is_none());
        shown.sort_by_key(|id| &state.apps[id].name);
        let shown: Vec<BlockId> = shown.iter().map(|id| known(id)).collect();
        self.random.some(&shown)
    }

    fn chosen(&mut self, state: &State, pages: &Ids) -> Vec<BlockId> {
        let owned = state.apps.values().flat_map(|app| &app.tables);
        let owned: BTreeSet<&String> = owned.collect();
        let shown = pages.iter().flat_map(|page| &state.pages[page].shows);
        let shown: Ids = shown
            .filter(|id| state.tables[*id].template.is_none())
            .filter(|id| !owned.contains(*id))
            .cloned()
            .collect();
        let shown = state.named(shown.iter());
        self.random.some(&shown)
    }

    fn starting(&mut self, state: &State) -> Option<(Mutation, Copy)> {
        let to = self.any_page(state, |_, page| {
            page.title.is_empty()
                && [&page.shows, &page.apps, &page.links]
                    .iter()
                    .all(|held| held.is_empty())
        })?;
        let fills = to.to_string();
        let around = state.around(&fills);
        let anywhere = self.random.below(2) == 0;
        let source = self.any_page(state, |_, page| {
            let above = page
                .parent
                .as_ref()
                .and_then(|parent| state.template_of(parent));
            page.template && (anywhere || above.is_none_or(|above| around.contains(&above)))
        })?;
        let root = source.to_string();
        let mut base = Ids::from([root.clone()]);
        state.shown_too(&mut base, state.seen(&root).collect(), &around);
        let whole = state.whole(&root);
        base.retain(|id| whole.contains(id));
        let copy = Copy {
            within: around.first().cloned(),
            area: state.pages[&fills].area.clone(),
            fills: Some(fills),
            root,
            base,
            rowless: Ids::new(),
            makes: Makes::Page,
        };
        let start = InsertTemplate {
            page: to,
            after: None,
            template: source,
        };
        Some((start, copy))
    }

    fn copying(&mut self, state: &State) -> Option<(Mutation, Copy)> {
        let kind = [0, 1, 2, 3, 3, 3, 4, 5][self.random.below(8)];
        if kind == 5 {
            return self.starting(state);
        }
        let below = kind == 4 && self.random.below(2) == 0;
        let listed = |_: &str, page: &Sheet| page.template && (below || page.parent.is_none());
        let plain =
            |id: &str, page: &Sheet| !page.title.is_empty() && state.template_of(id).is_none();
        let source = match kind {
            0 | 1 => self.any_page(state, plain)?,
            3 => self.any_page(state, |id, page| listed(id, page) && state.offers(id))?,
            _ => self.any_page(state, listed)?,
        };
        let root = source.to_string();
        let area = state.pages[&root].area.clone();
        let mut base: Ids = state.below(&root).into_iter().collect();
        let chosen = match kind {
            0 | 1 | 3 => self.chosen(state, &base),
            _ => Vec::new(),
        };
        let apps = match kind {
            0 | 1 | 3 => self.chosen_apps(state, &base),
            _ => Vec::new(),
        };
        let mut choose = |part: &BlockId| CopiedPart {
            part: part.clone(),
            rows: self.random.below(3) > 0,
        };
        let with = Copied {
            pages: true,
            tables: chosen.iter().map(&mut choose).collect(),
            apps: apps.iter().map(&mut choose).collect(),
        };
        let mut rowless = Ids::new();
        let mut add = |base: &mut Ids| {
            let owned = |app: &CopiedPart| {
                let tables = state.apps[app.part.as_str()].tables.iter();
                let rows = app.rows;
                tables.map(move |id| (known(id), rows))
            };
            let owned: Vec<_> = with.apps.iter().flat_map(owned).collect();
            base.extend(apps.iter().map(BlockId::to_string));
            let tables = with
                .tables
                .iter()
                .map(|table| (table.part.clone(), table.rows));
            for (table, rows) in tables.chain(owned) {
                base.insert(table.to_string());
                match rows {
                    true => base.extend(state.tables[table.as_str()].row_pages.iter().cloned()),
                    false => drop(rowless.insert(table.to_string())),
                }
            }
        };
        let (mutation, makes, area) = match kind {
            0 | 1 => {
                add(&mut base);
                let template = self.random.below(4) > 0;
                let makes = match template {
                    true => Makes::Template,
                    false => Makes::Page,
                };
                let duplicate = DuplicatePage {
                    id: None,
                    page: source,
                    template,
                    with,
                };
                (duplicate, makes, area)
            }
            2 => {
                base = state.whole(&root);
                let duplicate = DuplicatePage {
                    id: None,
                    page: source,
                    template: true,
                    with: Copied::default(),
                };
                (duplicate, Makes::Template, area)
            }
            3 => {
                if chosen.is_empty() && apps.is_empty() {
                    return None;
                }
                base = state.whole(&root);
                add(&mut base);
                let later = SetTemplateTables { page: source, with };
                (later, Makes::Same, area)
            }
            _ => {
                base = state.own(&root);
                let area = self.random.of(&self.areas.clone())?;
                let create = CreatePageFrom {
                    title: None,
                    id: None,
                    area: area.clone(),
                    parent: None,
                    template: source,
                };
                (create, Makes::Page, area)
            }
        };
        let copy = Copy {
            within: (makes == Makes::Same).then(|| root.clone()),
            fills: None,
            root,
            base,
            rowless,
            makes,
            area,
        };
        Some((mutation, copy))
    }

    fn run(&mut self, state: &State, mutation: &Mutation) -> Option<Result<(), Error>> {
        let (table, step) = match mutation {
            CreatePageFrom { area, template, .. } => {
                let step = Step::CreatePage {
                    row: false,
                    title: None,
                    template: template.clone(),
                    area: area.clone(),
                    parent: None,
                };
                (self.runs.clone(), step)
            }
            InsertTemplate { page, template, .. } => {
                let table = state.row_table(page.as_str())?;
                let step = Step::CreatePage {
                    row: true,
                    title: None,
                    template: template.clone(),
                    area: self.areas[0].clone(),
                    parent: None,
                };
                (known(table), step)
            }
            _ => return None,
        };
        if self
            .w
            .every_table()
            .unwrap()
            .iter()
            .any(|known| known.id == table && known.template.is_some())
        {
            return None;
        }
        let setup = Box::new(AutomationSetup {
            outside: false,
            name: "Run".into(),
            trigger: Some(Trigger::RowAdded(table)),
            conditions: Vec::new(),
            steps: vec![step.into()],
        });
        let Created::Automation(automation) = created(&mut self.w, CreateAutomation { setup })
        else {
            panic!("an Automation")
        };
        let set = SetAutomationRole {
            automation: automation.clone(),
            role: self.role.clone(),
        };
        apply(&mut self.w, set).unwrap();
        let ran = self.w.test(&owner(), &automation).unwrap().outcome;
        apply(&mut self.w, RemoveAutomation { automation }).unwrap();
        Some(ran.map(|_| ()))
    }

    fn told(&mut self, state: &State, mutation: &Mutation, expected: &Expected) {
        let (page, with) = match mutation {
            DuplicatePage {
                page,
                template: true,
                with,
                ..
            } if !state.pages[page.as_str()].template => (page, with),
            SetTemplateTables { page, with } => (page, with),
            _ => return,
        };
        let mut said = self.w.template_along(page, with).unwrap().templates;
        let again = expected.again.iter().map(|id| state.whole(id));
        let along = expected.wholes.iter().cloned().chain(again);
        let along = along
            .flatten()
            .filter_map(|id| state.pages.get(&id).cloned());
        let along = along.filter(|page| page.template).map(|page| page.title);
        let mut along: Vec<String> = along.collect();
        said.sort();
        along.sort();
        assert_eq!(said, along, "the templates named before");
    }

    fn copy(&mut self) {
        let state = self.state();
        for (id, app) in &state.apps {
            if let Some(own) = state.template_of(id) {
                let shown = |page: &String| state.around(page).contains(&own);
                assert!(app.on.iter().all(shown), "an App outside its template");
            }
        }
        for (id, page) in &state.pages {
            for shown in &page.shows {
                let own = state.tables[shown].template.as_ref();
                let inside = own.is_none_or(|own| state.around(id).contains(own));
                assert!(inside, "a Table outside its template");
            }
        }
        let Some((mutation, mut copy)) = self.copying(&state) else {
            return;
        };
        let start = copy.base.clone();
        let expected = model(&state, &mut copy, &self.origins);
        let request = Request {
            actor: self.agent.clone(),
            origin: Origin::Ui,
            mutation: mutation.clone(),
        };
        let waiting = self.w.proposals().unwrap().len();
        let said = self.w.apply(request);
        if said == Err(Error::NoChange) {
            return;
        }
        let proposed = self.w.proposals().unwrap().len() > waiting;
        if state.stays_behind(&copy, &start, &expected) {
            assert!(said.is_err(), "an agent used a template elsewhere");
            assert!(self.run(&state, &mutation).is_none_or(|ran| ran.is_err()));
            assert_eq!(apply(&mut self.w, mutation).unwrap_err(), Error::NotAllowed);
            return;
        }
        self.told(&state, &mutation, &expected);
        let allowed = said.is_ok();
        let mut made = said.ok().filter(|_| !proposed);
        let mut ran = None;
        if made.is_none() {
            ran = self.run(&state, &mutation);
        }
        if made.is_none() && !matches!(ran, Some(Ok(()))) {
            made = match apply(&mut self.w, mutation.clone()) {
                Err(Error::NoChange) => return,
                made => Some(made.unwrap()),
            };
        }
        let after = self.state();
        let root = match (&copy.fills, copy.makes, made) {
            (Some(fills), ..) => fills.clone(),
            (None, Makes::Same, _) => copy.root.clone(),
            (None, _, Some(made)) => page_of(made.created.unwrap()).to_string(),
            (None, _, None) => {
                let title = &state.pages[&copy.root].title;
                let new = |(id, page): &(&String, &Sheet)| {
                    !page.template && page.title == *title && !state.pages.contains_key(*id)
                };
                after.pages.iter().find(new).unwrap().0.clone()
            }
        };
        let (main, again) = check(&state, &after, &copy, &root, &expected);
        let here = |id: &String| state.area(id).is_none_or(|area| *area == self.areas[0]);
        let copies = || main.iter().chain(&again);
        let own = copy.area == self.areas[0] && copies().all(|(from, _)| here(from));
        let fresh = || copies().filter(|(from, made)| from != made);
        let new = fresh().filter_map(|(_, made)| after.pages.get(made));
        let shows = new.clone().flat_map(|page| &page.shows).all(here);
        let links = new.flat_map(|page| &page.links).all(here);
        let tables = copies().filter_map(|(from, made)| {
            let (before, after) = (state.tables.get(from)?, after.tables.get(made)?);
            (from != made || before.makes != after.makes).then_some(after)
        });
        let mut makes = tables.flat_map(|table| &table.makes).peekable();
        let brings = makes.peek().is_some();
        let steps = makes.all(|(template, _, parent)| parent.iter().chain([template]).all(here));
        assert_eq!(
            allowed,
            own && shows && links && steps,
            "what an agent reads"
        );
        let deletes = !went(&state, &copy, &main).is_empty();
        assert_eq!(
            proposed,
            allowed && (brings || deletes),
            "what an agent proposes"
        );
        if let Some(ran) = ran {
            assert_eq!(ran.is_ok(), own && shows, "what a run reads: {ran:?}");
        }
        if let CreatePageFrom { template, .. } = &mutation {
            let mut said = self.w.template_preview(template).unwrap().templates;
            let templates = copies().filter_map(|(from, made)| {
                let page = after.pages.get(made)?;
                page.template.then(|| state.pages[from].title.clone())
            });
            let mut templates: Vec<String> = templates.collect();
            said.sort();
            templates.sort();
            assert_eq!(said, templates, "the templates a Page brings");
        }
        let mut apps: Vec<_> = copies()
            .filter(|(from, made)| from != made)
            .filter_map(|(from, made)| Some((state.apps.get(from)?, made)))
            .collect();
        apps.sort_by_key(|(app, made)| (&app.name, again.values().any(|own| own == *made)));
        for (app, made) in apps {
            let copies = match main.values().any(|own| own == made) {
                true => &main,
                false => &again,
            };
            let tables = app.tables.iter().map(|table| copies[table].clone());
            self.names += 1;
            let name = format!("a{}", self.names);
            self.owned.insert(made.clone(), (name, tables.collect()));
        }
        if copy.makes != Makes::Page {
            self.keep_origins(&state, &copy, root, &main);
        }
        self.rename(&state, &after);
    }

    fn keep_origins(&mut self, state: &State, copy: &Copy, root: String, copies: &Copies) {
        let own = state.template_of(&copy.root);
        let held = own
            .and_then(|own| self.origins.get(&own))
            .cloned()
            .unwrap_or_default();
        let first = |source: &String| {
            let mut held = held.iter();
            held.find(|(_, known)| *known == source)
                .map(|(first, _)| first)
        };
        let (later, now): (Vec<_>, Vec<_>) = copies
            .iter()
            .partition(|(source, _)| first(source).is_some());
        let mut kept = Copies::new();
        for (source, made) in later.into_iter().chain(now) {
            let first = first(source).unwrap_or(source);
            if first != made {
                kept.insert(first.clone(), made.clone());
            }
        }
        let left = copy.rowless.iter();
        let left = left.map(|table| first(table).unwrap_or(table).clone());
        let left: Ids = left.collect();
        kept.retain(|id, _| !state.is_row_of(id, &left));
        self.origins.insert(root, kept);
    }

    fn rename(&mut self, before: &State, after: &State) {
        let pages = after
            .pages
            .iter()
            .filter(|(_, page)| !page.title.is_empty());
        let pages = pages.map(|(id, _)| id);
        let pages = pages.filter(|id| !before.pages.contains_key(*id));
        let mut pages: Vec<&String> = pages.collect();
        pages.sort_by_key(|id| after.path(id));
        for id in pages {
            let rename = RenamePage {
                page: known(id),
                title: self.name("p"),
            };
            apply(&mut self.w, rename).unwrap();
        }
        let tables = after.tables.keys();
        let tables = tables.filter(|id| !before.tables.contains_key(*id));
        let mut tables: Vec<&String> = tables.collect();
        tables.sort_by_key(|id| after.path(id));
        for id in tables {
            let rename = RenameDatabase {
                block: known(id),
                name: self.name("t"),
            };
            apply(&mut self.w, rename).unwrap();
        }
    }
}

fn check(
    before: &State,
    after: &State,
    copy: &Copy,
    root: &str,
    expected: &Expected,
) -> (Copies, Copies) {
    let page = |page: (&String, &Sheet)| (page.1.title.clone(), page.0.clone());
    let table = |table: (&String, &Grid)| (table.1.name.clone(), table.0.clone());
    let mut names: BTreeMap<String, String> = before.pages.iter().map(page).collect();
    names.extend(before.tables.iter().map(table));
    let mut main = Copies::new();
    let mut again = Copies::new();
    if copy.makes == Makes::Same {
        let same = before.whole(root).into_iter();
        main.extend(same.map(|part| (part.clone(), part)));
    } else {
        main.insert(copy.root.clone(), root.to_owned());
    }
    let top = |page: &str| {
        let around = after.around(page).into_iter();
        let mut new = around.filter(|own| !before.pages.contains_key(own));
        new.next_back()
    };
    let mut tops = Ids::new();
    let mut put = |id: &String, from: &String, own: Option<String>| {
        let second = own.as_ref().filter(|own| *own != root).is_some_and(|own| {
            let from = source(&after.pages[own].title, &names);
            from == expected.again.as_ref() && from.is_some()
        });
        let copies = match second {
            true => &mut again,
            false => &mut main,
        };
        let twice = copies.insert(from.clone(), id.clone());
        assert_eq!(twice, None, "{from} is there twice");
    };
    for (id, page) in &after.pages {
        if before.pages.contains_key(id) || id == root || page.title.is_empty() {
            continue;
        }
        let from = source(&page.title, &names).expect("a copy of a Page");
        put(id, from, top(id));
        let parent = page.parent.as_deref();
        let nested = parent.is_some_and(|parent| {
            !before.pages.contains_key(parent) && (parent != root || copy.makes == Makes::Page)
        });
        if page.template && !nested {
            tops.insert(from.clone());
            let owner = (copy.makes == Makes::Template).then_some(root);
            assert_eq!(
                parent,
                owner.or(copy.within.as_deref()),
                "beside the result"
            );
        }
    }
    for (id, table) in &after.tables {
        if before.tables.contains_key(id) {
            continue;
        }
        let from = source(&table.name, &names).expect("a copy of a Table");
        let own = table.template.as_deref().and_then(top);
        put(id, from, own.clone());
        for (page, from) in table.row_pages.iter().zip(&before.tables[from].row_pages) {
            put(page, from, own.clone());
        }
    }
    let mut along = copy.base.clone();
    along.extend(expected.wholes.iter().flatten().cloned());
    let second = expected.again.as_ref().map(|again| before.whole(again));
    let second = second.unwrap_or_default();
    let mut apps = [Copies::new(), Copies::new()];
    for (copies, at) in [(&main, 0), (&again, 1)] {
        let pages = copies
            .iter()
            .filter_map(|(id, made)| Some((id, before.pages.get(id)?, after.pages.get(made)?)));
        for (id, from, made) in pages {
            let far = expected.far.contains(id);
            assert_eq!(from.apps.len(), made.apps.len());
            for (app, made) in from.apps.iter().zip(&made.apps) {
                if before.apps.contains_key(made) {
                    continue;
                }
                let (first, other) = match at {
                    0 => (&along, 1),
                    _ => (&second, 0),
                };
                let meant = expected
                    .originals
                    .get(app)
                    .filter(|_| far && !along.contains(app) && !second.contains(app));
                let app = meant.unwrap_or(app);
                let at = if first.contains(app) { at } else { other };
                let known = apps[at].entry(app.clone()).or_insert_with(|| made.clone());
                assert_eq!(known, made, "one copy of an App");
            }
        }
    }
    let [first, other] = apps;
    main.extend(first);
    again.extend(other);
    let gone = went(before, copy, &main);
    untouched(before, after, &gone, |id| {
        main.get(id) == Some(id) || id == root
    });
    let nested = |id: &&String| copy.base.contains(*id);
    let brought: Ids = tops
        .iter()
        .filter(|id| !nested(id) || copy.makes == Makes::Page)
        .cloned()
        .collect();
    let mut wanted = expected.brought.clone();
    wanted.extend(expected.again.clone());
    assert_eq!(brought, wanted, "the templates that come along");
    for id in &along {
        assert!(main.contains_key(id), "{id} is missing");
    }
    for (copies, others) in [(&main, &again), (&again, &main)] {
        for (from, made) in copies {
            let far = expected.far.contains(from);
            let copy_of = |id: &String| {
                let copied = |id: &String| copies.get(id).or_else(|| others.get(id));
                let meant = expected.originals.get(id).filter(|_| far);
                copied(id).or_else(|| meant.and_then(copied)).cloned()
            };
            let new = |id: &String| copy_of(id).unwrap_or_else(|| id.clone());
            if let Some(page) = after.pages.get(made) {
                let source = &before.pages[from];
                let shows: Vec<_> = source.shows.iter().map(&new).collect();
                assert_eq!(page.shows, shows, "what {from} shows");
                let apps: Vec<_> = source.apps.iter().map(&new).collect();
                assert_eq!(page.apps, apps, "the Apps on {from}");
                let links: Vec<_> = source.links.iter().map(&new).collect();
                assert_eq!(page.links, links, "what {from} links to");
                for (join, was) in page.joins.iter().zip(&source.joins) {
                    if from != made {
                        let shown = |table: &str| page.shows.iter().any(|known| known == table);
                        assert!(join.tables().all(shown), "a place in {from} of no Table");
                        continue;
                    }
                    let was = was.renamed(&new, &copy.rowless);
                    let mut now = join.clone();
                    let own = |key: &String| was.columns.contains(key);
                    let turned = |key: &String| main.values().any(|made| made == table_in(key));
                    now.columns
                        .retain(|key| own(key) || !turned(key) || before.has(key));
                    assert_eq!(now, was, "the Tables a View on {from} was over");
                }
                let ordinary = !source.template && made != root && !source.title.is_empty();
                if ordinary {
                    assert_eq!(page.parent, source.parent.as_ref().map(new), "above {from}");
                }
                continue;
            }
            let Some(table) = before.tables.get(from) else {
                continue;
            };
            let home = match &table.template {
                Some(own) => &before.pages[own].area,
                None => &before.pages[&copy.root].area,
            };
            let stays = from == made;
            let mut makes = Vec::new();
            for (template, area, parent) in &table.makes {
                let mut wholes = expected.wholes.iter();
                let own = wholes.any(|ids| ids.contains(from) && ids.contains(template));
                let meant = expected.originals.get(template).filter(|_| far && !own);
                let meant = meant.filter(|own| before.pages.get(*own).is_some_and(|p| p.template));
                let meant = meant.unwrap_or(template);
                let made = match *meant == copy.root && copy.makes == Makes::Page {
                    true => again.get(meant),
                    false => copies.get(meant).or_else(|| others.get(meant)),
                };
                let above = parent.as_ref().and_then(|parent| {
                    let stays = stays && !before.is_row_of(parent, &copy.rowless);
                    copy_of(parent).or_else(|| stays.then(|| parent.clone()))
                });
                let moves = match stays {
                    true => above.is_some() && above != *parent,
                    false => above.is_some() || area == home,
                };
                let area = match moves {
                    true => copy.area.clone(),
                    false => area.clone(),
                };
                makes.push((made.unwrap_or(meant).clone(), area, above));
            }
            assert_eq!(after.tables[made].makes, makes, "what {from} makes");
        }
    }
    for table in after.tables.values() {
        for (template, area, parent) in &table.makes {
            assert!(after.pages[template].template, "{template} is a template");
            let above = parent.as_ref().map(|parent| &after.pages[parent].area);
            assert!(above.is_none_or(|above| above == area), "beside its parent");
        }
    }
    (main, again)
}

fn went(before: &State, copy: &Copy, main: &Copies) -> Ids {
    let mut gone = Ids::new();
    if copy.makes != Makes::Same {
        return gone;
    }
    let stays = before.whole(&copy.root);
    loop {
        let known = gone.len();
        for (id, app) in &before.apps {
            let turned = main.get(id).is_some_and(|made| made != id);
            let left = |page: &String| turned && stays.contains(page) || gone.contains(page);
            if app.on.iter().all(left) {
                gone.insert(id.clone());
                for table in &app.tables {
                    gone.insert(table.clone());
                    gone.extend(before.tables[table].row_pages.iter().cloned());
                }
            }
        }
        if gone.len() == known {
            return gone;
        }
    }
}

fn untouched(before: &State, after: &State, gone: &Ids, turned: impl Fn(&String) -> bool) {
    for id in gone {
        let known = after.pages.contains_key(id) || after.tables.contains_key(id);
        assert!(
            !known && !after.apps.contains_key(id),
            "{id} is still there"
        );
    }
    let lives = |id: &String| !gone.contains(id);
    for (id, page) in &before.pages {
        if !lives(id) || turned(id) {
            continue;
        }
        let mut page = page.clone();
        page.shows.retain(lives);
        if page.shows.len() < before.pages[id].shows.len() {
            page.joins.clone_from(&after.pages[id].joins);
        }
        assert_eq!(after.pages[id], page, "a Page nobody asked for changed");
    }
    for (id, table) in &before.tables {
        if !lives(id) || turned(id) {
            continue;
        }
        let mut table = table.clone();
        for (_, _, parent) in &mut table.makes {
            *parent = parent.take().filter(lives);
        }
        assert_eq!(after.tables[id], table, "a Table nobody asked for changed");
    }
    for (app, page) in &before.listed {
        if lives(app) && after.apps[app].on.contains(page) {
            assert_eq!(&after.listed[app], page, "an App moved in the list");
        }
    }
}

fn walked(seed: u64) {
    let mut walk = Walk::new(seed);
    for _ in 0..60 {
        if walk.state().pages.len() > 90 {
            return;
        }
        match walk.random.below(3) {
            0 => walk.copy(),
            _ => walk.edit(),
        }
    }
}

#[test]
fn whatever_is_copied_leads_to_no_original() {
    let seeds = std::env::var("TEMPLATE_SEEDS")
        .ok()
        .and_then(|seeds| seeds.parse().ok());
    let mut faults = Vec::new();
    for seed in 1..=seeds.unwrap_or(10) {
        if std::panic::catch_unwind(|| walked(seed)).is_err() {
            faults.push(seed);
        }
    }
    assert_eq!(faults, Vec::<u64>::new());
}
