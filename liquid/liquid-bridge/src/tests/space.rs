use std::ops::Deref;
use std::sync::{Arc, Mutex};

use liquid_core::{
    Actor, AgentProfileId, FieldKind, Mutation, Origin, PageId, PersonId, Request, Template,
};

use super::opening::Memory;
use super::workspace::{Folder, open_keyed};
use crate::api::cells::BridgeRegion;
use crate::api::chart::BridgeChartSetup;
use crate::api::database::{
    BridgeCell, BridgeCellKind, BridgeFilter, BridgeLinkedRow, BridgeMatch,
};
use crate::api::history::{BridgeEntry, BridgeEntryQuery};
use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::{
    BridgeAnswer, BridgeApplied, BridgeChange, BridgeMutation, BridgePage, BridgeQuery,
    BridgeResource, BridgeResourceKind, BridgeView,
};

pub(super) fn region() -> BridgeRegion {
    BridgeRegion {
        decimal: ",".into(),
        group: ".".into(),
        day_first: true,
        currency: "EUR".into(),
        language: "de".into(),
        months: Vec::new(),
    }
}

pub(super) trait Sets<T> {
    fn set(self) -> T;
}

impl<T> Sets<T> for T {
    fn set(self) -> T {
        self
    }
}

impl<T> Sets<Option<T>> for T {
    fn set(self) -> Option<T> {
        Some(self)
    }
}

impl Sets<Option<String>> for &str {
    fn set(self) -> Option<String> {
        Some(self.to_owned())
    }
}

impl Sets<Option<String>> for &String {
    fn set(self) -> Option<String> {
        Some(self.clone())
    }
}

macro_rules! mutation {
    ($kind:ident $(, $field:ident = $value:expr)* $(,)?) => {
        crate::api::workspace::BridgeMutation {
            $($field: crate::tests::space::Sets::set($value),)*
            ..crate::tests::workspace::mutation(crate::api::workspace::BridgeMutationKind::$kind)
        }
    };
}
pub(super) use mutation;

macro_rules! query {
    ($kind:ident $(, $field:ident = $value:expr)* $(,)?) => {
        crate::api::workspace::BridgeQuery {
            $($field: crate::tests::space::Sets::set($value),)*
            ..crate::tests::workspace::query(crate::api::workspace::BridgeQueryKind::$kind)
        }
    };
}
pub(super) use query;

pub(super) struct Space {
    pub(super) workspace: LiquidWorkspace,
    pub(super) folder: Folder,
    pub(super) area: String,
    pub(super) page: String,
    pub(super) block: String,
    pub(super) view: String,
}

impl Deref for Space {
    type Target = LiquidWorkspace;

    fn deref(&self) -> &LiquidWorkspace {
        &self.workspace
    }
}

impl Space {
    pub(super) fn new(name: &str) -> Self {
        Self::keyed(name, &Memory::default())
    }

    pub(super) fn keyed(name: &str, keys: &Memory) -> Self {
        let (folder, workspace) = open_keyed(name, keys);
        Self::filled(folder, workspace)
    }

    pub(super) fn filled(folder: Folder, workspace: LiquidWorkspace) -> Self {
        let area = workspace.make(mutation!(CreateArea, text = "Trips"));
        let area = area.area.unwrap();
        let page = workspace.make(mutation!(CreatePage, area = &area, text = "Lisbon"));
        let page = page.page.unwrap();
        let section = workspace.make(mutation!(AddSection, page = &page, text = "Five days"));
        Self {
            block: section.block.unwrap(),
            view: section.view.unwrap(),
            workspace,
            folder,
            area,
            page,
        }
    }

    pub(super) fn table(&self, name: &str) -> String {
        let made = self.make(mutation!(CreateTable, area = &self.area, text = name));
        made.block.unwrap()
    }

    pub(super) fn pages(&self) -> Vec<BridgePage> {
        self.find(query!(Pages, area = &self.area)).pages
    }

    pub(super) fn version(&self, page: &str) -> LiquidWorkspace {
        let of_page = BridgeEntryQuery {
            page: Some(page.into()),
            ..every_entry()
        };
        let newest = self.entries(of_page).remove(0).actions.remove(0);
        let version = self.preview(page.into(), newest, Some(Vec::new()));
        version.unwrap().unwrap().workspace
    }

    pub(super) fn views(&self) -> Vec<BridgeView> {
        self.find(query!(Views, page = &self.page)).views
    }

    pub(super) fn text(&self, block: &str) -> Vec<String> {
        let asked = query!(Section, page = &self.page, block = block);
        let lines = self.find(asked).section.into_iter();
        lines
            .map(|line| line.runs.iter().map(|run| run.text.as_str()).collect())
            .collect()
    }

    pub(super) fn file(&self, name: &str, bytes: impl AsRef<[u8]>) -> String {
        let path = self.folder.0.join("files").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().to_owned()
    }

    pub(super) fn as_scribe(&self, mutation: Mutation) -> liquid_core::Applied {
        self.scribe_tries(mutation).unwrap()
    }

    pub(super) fn scribe_tries(
        &self,
        mutation: Mutation,
    ) -> Result<liquid_core::Applied, liquid_core::Error> {
        let owner = self.with_core(|core| core.owner().clone()).unwrap();
        let allow = Mutation::AllowAgentGrant {
            host: "desk".into(),
            thread: "thread-scribe".into(),
            profile: AgentProfileId::new("scribe"),
            role: Template::CanManage.id(),
            area: None,
            expires: None,
        };
        self.as_actor(Actor::Person(owner.clone()), allow)?;
        self.as_actor(scribe(owner), mutation)
    }

    fn as_actor(
        &self,
        actor: Actor,
        mutation: Mutation,
    ) -> Result<liquid_core::Applied, liquid_core::Error> {
        let request = Request {
            actor,
            origin: Origin::Cli,
            mutation,
        };
        self.with_core(|core| core.apply(request)).unwrap()
    }

    pub(super) fn page_id(&self) -> PageId {
        PageId::parse(&self.page).unwrap()
    }
}

fn scribe(owner: PersonId) -> Actor {
    Actor::Agent {
        profile: AgentProfileId::new("scribe"),
        for_person: owner,
        host: "desk".into(),
        host_name: String::new(),
        thread: "thread-scribe".into(),
    }
}

impl LiquidWorkspace {
    pub(super) fn make(&self, mutation: BridgeMutation) -> BridgeApplied {
        let kind = mutation.kind;
        self.apply(mutation)
            .unwrap_or_else(|error| panic!("{kind:?}: {error}"))
    }

    pub(super) fn find(&self, query: BridgeQuery) -> BridgeAnswer {
        let kind = query.kind;
        self.query(query)
            .unwrap_or_else(|error| panic!("{kind:?}: {error}"))
    }

    pub(super) fn field(&self, table: &str, name: &str, kind: FieldKind) -> String {
        let field = mutation!(
            AddField,
            block = table,
            last = true,
            text = name,
            field_kind = kind
        );
        self.make(field).field.unwrap()
    }

    pub(super) fn link(&self, table: &str, field: &str, to: &str) {
        let link = mutation!(SetFieldLink, block = table, field = field, link = to);
        self.make(link);
    }

    pub(super) fn linked_field(&self, table: &str, name: &str, to: &str) -> String {
        let field = self.field(table, name, FieldKind::Link);
        self.link(table, &field, to);
        field
    }

    pub(super) fn table_view(&self, page: &str, table: &str) -> String {
        let view = mutation!(AddTableView, page = page, block = table, text = "All");
        self.make(view).view.unwrap()
    }

    pub(super) fn turn_on(&self, automation: &str) {
        let automations = self.find(query!(Automations)).automations.into_iter();
        let marks = automations.filter(|kept| kept.id == automation);
        let named: Vec<_> = marks.map(|kept| kept.mark).collect();
        let on = mutation!(
            SetAutomationOn,
            automation = automation,
            on = true,
            named = named
        );
        assert!(!self.make(on).action.is_empty());
    }

    pub(super) fn draw_chart(&self, page: &str, block: &str, chart: BridgeChartSetup) {
        let drawn = mutation!(SetChart, page = page, block = block, chart = chart);
        self.make(drawn);
    }

    pub(super) fn row(&self, table: &str) -> String {
        let row = mutation!(AddRow, block = table, last = true);
        self.make(row).row.unwrap()
    }

    pub(super) fn fill(
        &self,
        table: &str,
        row: &str,
        field: &str,
        cell: BridgeCell,
    ) -> BridgeApplied {
        self.make(mutation!(
            SetCell,
            block = table,
            row = row,
            field = field,
            cell = cell
        ))
    }

    pub(super) fn entries(&self, asked: BridgeEntryQuery) -> Vec<BridgeEntry> {
        self.history(asked).unwrap().entries
    }

    pub(super) fn hear(&self, id: i64, resource: BridgeResource) -> Arc<Mutex<Vec<BridgeChange>>> {
        let heard: Arc<Mutex<Vec<BridgeChange>>> = Arc::default();
        let sink = heard.clone();
        self.watch(id, resource, move |change| {
            sink.lock().unwrap().push(change);
            true
        })
        .unwrap();
        heard
    }
}

pub(super) fn every_entry() -> BridgeEntryQuery {
    BridgeEntryQuery {
        page: None,
        automation: None,
        mine: false,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 50,
    }
}

pub(super) fn all_of(kind: BridgeResourceKind) -> BridgeResource {
    BridgeResource {
        kind,
        area: None,
        page: None,
        block: None,
    }
}

pub(super) fn cell(kind: BridgeCellKind) -> BridgeCell {
    BridgeCell {
        kind,
        text: None,
        number: 0.0,
        checked: false,
        files: Vec::new(),
        links: Vec::new(),
        options: Vec::new(),
        worker: None,
        shared: false,
    }
}

pub(super) fn written(kind: BridgeCellKind, text: &str) -> BridgeCell {
    BridgeCell {
        text: Some(text.into()),
        ..cell(kind)
    }
}

pub(super) fn filter(field: &str, matches: BridgeMatch, value: Option<BridgeCell>) -> BridgeFilter {
    BridgeFilter {
        field: field.into(),
        matches,
        value,
        until: None,
        moving: None,
    }
}

pub(super) fn links_to(row: &str) -> BridgeCell {
    BridgeCell {
        links: vec![BridgeLinkedRow {
            id: row.into(),
            name: String::new(),
            page: false,
            shown_id: None,
            table: None,
            moved: None,
        }],
        ..cell(BridgeCellKind::Links)
    }
}

pub(super) fn number(number: f64) -> BridgeCell {
    BridgeCell {
        number,
        ..cell(BridgeCellKind::Number)
    }
}
