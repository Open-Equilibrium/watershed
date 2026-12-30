use std::collections::{BTreeMap, BTreeSet, HashSet};

use automerge::{ObjId, ObjType, ReadDoc, ScalarValue, Value as Held};
use serde_json::{Value, json};

use super::*;
use crate::review_uses::{Id, Sought, ids_in, references_written};
use crate::{Cell, OptionId, SectionEdit, TextMark};

const REFERS: &[&str] = &[
    "AddAppView",
    "AddColumn",
    "AddComment",
    "AddFields",
    "AddLine",
    "AddRepositories",
    "AddRow",
    "AddRows",
    "AddSource",
    "AddTab",
    "AddTableBlock",
    "AddTableView",
    "AddViewRow",
    "ApplyAppDraft",
    "BindAppConnection",
    "BreakSection",
    "ChangeTables",
    "ChangeValues",
    "CopyBlock",
    "CreateAutomation",
    "CreatePage",
    "CreatePageFrom",
    "CreateRole",
    "DuplicatePage",
    "DuplicateTable",
    "EditPage",
    "EditSection",
    "ImportMarkdown",
    "ImportTables",
    "InsertTemplate",
    "JoinField",
    "JoinSection",
    "JoinValue",
    "MovePage",
    "MoveRow",
    "MoveRows",
    "MoveSource",
    "MoveViewRow",
    "NameColumn",
    "OrderValues",
    "PasteMarkdown",
    "PasteTable",
    "ProtectPage",
    "ProtectTable",
    "RestoreAppVersion",
    "SetAppDraftConnection",
    "SetAutomation",
    "SetCell",
    "SetCells",
    "SetChart",
    "SetFieldFormula",
    "SetFieldLink",
    "SetLine",
    "SetOutsideRow",
    "SetPageTemplate",
    "SetRole",
    "SetRows",
    "SetTab",
    "SetTabCards",
    "SetTabDate",
    "SetTabEmptyGroups",
    "SetTabFilter",
    "SetTabFolded",
    "SetTabGroup",
    "SetTabHidden",
    "SetTabLimit",
    "SetTabSort",
    "SetTabSubFolded",
    "SetTabSubGroup",
    "SetTabTotal",
    "SetViewTable",
    "SetViewTables",
    "ShowColumn",
];

const PLAIN: &[&str] = &[
    "AddCalculationBlock",
    "AddChartBlock",
    "AddConversationBlock",
    "AddDatabaseBlock",
    "AddField",
    "AddIdField",
    "AddMediaBlock",
    "AddOption",
    "AddSection",
    "AddSkillFile",
    "AddSourceTab",
    "AddWhiteboardBlock",
    "AllowAgentGrant",
    "ChangeRepository",
    "CreateApp",
    "CreateArea",
    "CreateCapabilities",
    "CreateSet",
    "CreateTable",
    "DeleteCapability",
    "DeleteCli",
    "DeleteComment",
    "DeleteFolder",
    "DeletePage",
    "DeleteSet",
    "DeleteTable",
    "DenyAgentGrant",
    "DiscardAppDraft",
    "EditCli",
    "EditComment",
    "EditDrawing",
    "EditTemplate",
    "EditText",
    "FollowConversationTitle",
    "FollowRepositoryRename",
    "LeaveAutomationsOff",
    "MoveSourceTab",
    "MoveTab",
    "MoveToFolder",
    "MoveViews",
    "NewCli",
    "NewFolder",
    "NewInstruction",
    "NewMcpServer",
    "NewSkill",
    "ProtectSource",
    "RemoveAppDraftConnection",
    "RemoveAppDraftFile",
    "RemoveAutomation",
    "RemoveField",
    "RemoveLine",
    "RemoveOption",
    "RemoveRole",
    "RemoveRow",
    "RemoveRows",
    "RemoveSource",
    "RemoveSourceTab",
    "RemoveTab",
    "RemoveView",
    "RemoveViews",
    "RenameArea",
    "RenameCapability",
    "RenameDatabase",
    "RenameField",
    "RenameFolder",
    "RenamePage",
    "RenameSet",
    "RenameSource",
    "RenameTab",
    "RenameView",
    "RenameWorkspace",
    "RequestAgentGrant",
    "ResolveComment",
    "RevokeAgentGrant",
    "SetAgentRole",
    "SetAppDraftAsset",
    "SetAppDraftCheck",
    "SetAppDraftFile",
    "SetAppDraftSummary",
    "SetAutomationOn",
    "SetAutomationRole",
    "SetCodeLanguage",
    "SetCodeText",
    "SetConversation",
    "SetConversationHeight",
    "SetDefaultSet",
    "SetDrawingStyle",
    "SetFieldAddress",
    "SetFieldFormat",
    "SetFieldKind",
    "SetFieldSeveral",
    "SetFirstCell",
    "SetOption",
    "SetPageIcon",
    "SetPrefix",
    "SetSkillByName",
    "SetSkillDescription",
    "SetTabGroupUnit",
    "SetTabLayout",
    "SetTabWeek",
    "SetTableIcon",
    "SetTemplateRemoved",
    "SetTemplateTables",
    "SetTile",
    "SetTools",
    "SetWorkspaceIcon",
    "SkipVersion",
    "StartCapabilities",
    "StartPagesAgain",
    "SwitchSetEntry",
    "TakeOver",
    "TurnIntoCode",
    "TurnIntoMath",
    "TurnIntoText",
    "UnbindAppConnection",
    "UnlinkAgentGrants",
    "UnprotectPage",
    "UnprotectSource",
    "UnprotectTable",
    "UpdateSourceTab",
];

struct Bench {
    w: Workspace<Flaky>,
    given: BTreeMap<&'static str, Value>,
    agents: Vec<ActionId>,
    ids: HashSet<Id>,
}

fn every_mutation() -> Vec<String> {
    let unknown = serde_json::from_value::<Mutation>(json!({ "": {} })).unwrap_err();
    let unknown = unknown.to_string();
    let names = unknown.split('`').skip(3).step_by(2);
    names.map(str::to_owned).collect()
}

impl Bench {
    fn new() -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        run_apps(&mut w);
        let (area, page) = new_page(&mut w);
        let table = commands::table_on(&mut w, &page, "Tasks");
        let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let agent = commands::agent(&mut w, Template::CanManage.id());
        let mut agents = Vec::new();
        let mut act = |w: &mut Workspace<Flaky>, mutation: Mutation| {
            let request = Request {
                actor: agent.clone(),
                origin: Origin::Cli,
                mutation,
            };
            let applied = w.apply(request).unwrap();
            agents.push(applied.action);
            applied.created
        };
        let create = Mutation::CreatePage {
            area: area.clone(),
            parent: None,
            title: "Notes".into(),
            id: None,
            table: None,
        };
        let Some(Created::Page(notes)) = act(&mut w, create) else {
            panic!("a Page")
        };
        let field = |name: &str, kind| {
            json!({"name": name, "kind": kind, "several": false, "options":
                if name == "State" { vec!["Done"] } else { Vec::new() }})
        };
        let add = json!({"AddTableBlock": {"page": page, "name": "Clients", "fields": [
            field("Name", "Text"), field("State", "Select"), field("Budget", "Number"),
        ]}});
        let add = serde_json::from_value(add).unwrap();
        let Some(Created::Block { block: clients, .. }) = act(&mut w, add) else {
            panic!("a Table")
        };
        let mut fields = BTreeMap::new();
        for (name, kind) in [
            ("budget", FieldKind::Number),
            ("due", FieldKind::Date),
            ("state", FieldKind::Select),
        ] {
            let add = Mutation::AddField {
                block: table.clone(),
                place: Place::Last,
                name: name.into(),
                kind,
            };
            let Some(Created::Field(field)) = act(&mut w, add) else {
                panic!("a field")
            };
            fields.insert(name, field);
        }
        let add = Mutation::AddOption {
            block: table.clone(),
            field: fields["state"].clone(),
            name: "Done".into(),
            color: 1,
        };
        let Some(Created::Option(done)) = act(&mut w, add) else {
            panic!("an option")
        };
        let add = Mutation::AddRow {
            block: clients.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        let Some(Created::Row(mara)) = act(&mut w, add) else {
            panic!("a row")
        };
        let own = Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: vec![(name, Cell::Text("Press".into()))],
        };
        let Created::Row(row) = created(&mut w, own) else {
            panic!("a row")
        };
        let mut own = |name: &str, kind| {
            let add = Mutation::AddField {
                block: table.clone(),
                place: Place::Last,
                name: name.into(),
                kind,
            };
            match created(&mut w, add) {
                Created::Field(field) => field,
                _ => panic!("a field"),
            }
        };
        let (twice, client, free) = (
            own("Twice", FieldKind::Formula),
            own("Client", FieldKind::Link),
            own("Free", FieldKind::Link),
        );
        let link = Mutation::SetFieldLink {
            block: table.clone(),
            field: client.clone(),
            table: Some(clients.clone()),
        };
        apply(&mut w, link).unwrap();
        let view = w.views(&page, 0, 50).unwrap().remove(0);
        let views = w.views(&page, 0, 50).unwrap();
        let view = views
            .iter()
            .find(|view| view.block == table)
            .cloned()
            .unwrap_or(view);
        let mut ids: HashSet<Id> = HashSet::new();
        let linked = w.database(&clients).unwrap().unwrap().fields;
        let known = [
            notes.as_str(),
            clients.as_str(),
            done.as_str(),
            mara.as_str(),
        ];
        ids.extend(known.iter().flat_map(|id| ids_in(id)));
        ids.extend(fields.values().flat_map(|field| ids_in(field.as_str())));
        ids.extend(linked.iter().flat_map(|field| ids_in(field.id.as_str())));
        let options = linked.iter().flat_map(|field| &field.options);
        ids.extend(options.flat_map(|option| ids_in(option.id.as_str()).collect::<Vec<_>>()));
        ids.extend(ids_in(crate::row_page::id_of(&clients, &mara).as_str()));
        for field in fields.values() {
            ids.extend(ids_in(crate::joined::own_column(&table, field).as_str()));
        }
        ids.extend(ids_in(crate::joined::own_value(&table, &done).as_str()));
        let setup = json!({"name": "T", "layout": "Table", "group": fields["state"],
            "group_unit": "Day",
            "date": fields["due"], "week": false, "cards": [fields["budget"]], "filters": [],
            "totals": [],
            "sorts": [{"field": fields["budget"], "descending": true}], "folded": []});
        let given = BTreeMap::from([
            ("area", json!(area)),
            ("parent", json!(notes)),
            ("title", json!("T")),
            ("name", json!("N")),
            ("text", json!(format!("See [notes](liquid://page/{notes})"))),
            ("insert", json!("x")),
            ("page", json!(page)),
            ("view", json!(view.id)),
            ("tab", json!(view.tabs[0].id)),
            ("block", json!(table)),
            ("own", json!(table)),
            ("table", json!(clients)),
            ("tables", json!([table, clients])),
            ("field", json!(fields["budget"])),
            (
                "fields",
                json!([{"name": "Of", "kind": "Link", "several": false, "table": clients}]),
            ),
            ("option", json!(done)),
            ("row", json!(row)),
            ("mara", json!(mara)),
            ("client", json!(client)),
            ("free", json!(free)),
            ("twice", json!(twice)),
            ("chosen", json!(fields["state"])),
            ("due", json!(fields["due"])),
            ("place", json!("Last")),
            ("after", Value::Null),
            ("at", json!(1)),
            ("delete", json!(0)),
            ("group", json!(fields["state"])),
            ("date", json!(fields["due"])),
            ("cards", json!([fields["budget"]])),
            (
                "sorts",
                json!([{"field": fields["budget"], "descending": true}]),
            ),
            (
                "filters",
                json!([{"field": fields["budget"], "matches": "NotEmpty"}]),
            ),
            ("folded", json!([{"Select": done}])),
            ("total", json!("Sum")),
            ("setup", setup.clone()),
            (
                "change",
                json!({"sorts": [{"field": fields["budget"], "descending": false}]}),
            ),
            ("template", json!(notes)),
            ("source", json!(page)),
            ("tabs", json!([setup])),
            ("cells", json!([[client, {"Links": [mara]}]])),
            ("value", json!({"Links": [mara]})),
            ("kind", json!("Text")),
            ("shown", json!(true)),
            ("unit", json!("Week")),
            ("week", json!(true)),
            ("layout", json!("Board")),
            ("icon", json!("bug")),
            ("color", json!(2)),
            ("several", json!(true)),
            ("confirm", json!(false)),
            ("with", json!({"pages": false, "tables": [], "apps": []})),
            ("format", json!("Percent")),
            ("tile", Value::Null),
            ("on", json!(true)),
            ("budgeted", json!(linked[2].id)),
            ("stated", json!(linked[1].id)),
            ("ready", json!(linked[1].options[0].id)),
            ("notes", json!(notes)),
            ("prefix", json!("T")),
            ("roles", json!([])),
            ("clients", json!(clients)),
        ]);
        Self {
            w,
            given,
            agents,
            ids,
        }
    }

    fn text(&self, name: &str) -> String {
        self.given[name].as_str().unwrap().to_owned()
    }

    fn do_as_person(&mut self, name: &str, more: &[(&'static str, Value)]) -> Option<Created> {
        let mut given = self.given.clone();
        given.extend(more.iter().cloned());
        let mutation = serde_json::from_value(json!({ name: given })).unwrap();
        apply(&mut self.w, mutation)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"))
            .created
    }

    fn block_of(&mut self, name: &str, more: &[(&'static str, Value)]) -> (Value, Value) {
        match self.do_as_person(name, more) {
            Some(Created::Block { block, view }) => (json!(block), json!(view)),
            other => panic!("{name}: {other:?}"),
        }
    }

    fn linked_text(&mut self) -> (BlockId, ViewId) {
        let page = PageId::stored(&self.text("page"));
        let (block, view) = add_text(&mut self.w, &page, None, "First\nThen\nSee the notes");
        let link = Mutation::EditSection {
            page,
            block: block.clone(),
            edits: vec![SectionEdit::Mark {
                start: 20,
                end: 25,
                mark: TextMark::Link(format!("liquid://page/{}", self.text("notes"))),
            }],
        };
        apply(&mut self.w, link).unwrap();
        (block, view)
    }

    fn action(&mut self) -> ActionId {
        self.w.store.history(None, 1).unwrap().remove(0).id
    }

    fn joined(&mut self) {
        self.do_as_person("SetViewTables", &[]);
        let page = PageId::stored(&self.text("page"));
        let view = ViewId::stored(&self.text("view"));
        let shown = self.w.joined_tables(&Permission::Owner, &page, &view);
        for column in shown.unwrap().columns {
            match &*column.field.name {
                "budget" => self.given.insert("column", json!(column.field.id)),
                "client" => self.given.insert("client", json!(column.field.id)),
                "state" => {
                    let value = &column.field.options[0].id;
                    self.given.insert("values", json!([value]));
                    self.given.insert("state", json!(column.field.id))
                }
                _ => None,
            };
        }
    }

    fn app_version(&mut self, app: &Value, table: &str, number: u32) {
        let version = [
            ("block", app.clone()),
            ("alias", json!("ours")),
            ("table", self.given[table].clone()),
            ("summary", json!("Works")),
            ("number", json!(number)),
        ];
        for name in ["SetAppDraftConnection", "SetAppDraftCheck", "ApplyAppDraft"] {
            self.do_as_person(name, &version);
        }
    }

    fn own_app(&mut self) -> Value {
        let source = r#"
import { app, connection } from "liquid:app";
export default app({ connections: { ours: connection() }, actions: {} });
"#;
        let files = json!({"app.ts": source});
        let (block, _) =
            self.block_of("CreateApp", &[("entry", json!("app.ts")), ("files", files)]);
        block
    }

    fn template(&mut self) -> Value {
        self.linked_text();
        let made = self.do_as_person("DuplicatePage", &[("template", json!(true))]);
        match made {
            Some(Created::Page(page)) => json!(page),
            other => panic!("{other:?}"),
        }
    }

    fn role(&mut self, on: &str) -> Vec<(&'static str, Value)> {
        let allows = json!({"read": true, "comment": false, "propose": false, "apply": false,
            "approve": false, "manage": false});
        let grants = json!([{"target": {"Table": self.text(on)}, "allows": allows}]);
        vec![(
            "setup",
            json!({"name": "R", "grants": grants, "sensitive": []}),
        )]
    }

    fn automation(&self, on: &str) -> Vec<(&'static str, Value)> {
        let trigger = json!({"RowAdded": self.text(on)});
        let step = json!({"Notify": {"message": "New"}});
        let setup = json!({"name": "A", "trigger": trigger, "conditions": [], "steps": [step]});
        vec![("setup", setup)]
    }

    fn prepared(&mut self, name: &str) -> Vec<(&'static str, Value)> {
        let of = |name: &'static str, value: Value| (name, value);
        let formula = format!("SUM({{{}.{}}})", self.text("own"), self.text("field"));
        let line = json!({"label": "L", "formula": formula, "style": "Plain"});
        match name {
            "AddColumn" | "AddViewRow" | "NameColumn" | "ShowColumn" => {
                self.joined();
                let mut more = vec![of("shown", json!(false))];
                if name == "AddColumn" {
                    more.push(of("column", Value::Null));
                }
                let links = json!([[self.given["client"], {"Links": [self.given["mara"]]}]]);
                more.push(of("cells", links));
                more
            }
            "AddLine" | "SetLine" => {
                let (block, _) = self.block_of("AddCalculationBlock", &[]);
                if name == "AddLine" {
                    return vec![of("block", block), of("line", line)];
                }
                let plain = json!({"label": "L", "formula": "1", "style": "Plain"});
                let made = [of("block", block.clone()), of("line", plain)];
                let Some(Created::Line(made)) = self.do_as_person("AddLine", &made) else {
                    panic!("a line")
                };
                vec![
                    of("block", block),
                    of("line", json!(made)),
                    of("setup", line),
                ]
            }
            "AddAppView" => {
                let app = self.own_app();
                self.ids.extend(ids_in(app.as_str().unwrap()));
                vec![of("app", app)]
            }
            "AddTableBlock" => {
                let mut fields = self.given["fields"].clone();
                let first = json!({"name": "Name", "kind": "Text", "several": false});
                fields.as_array_mut().unwrap().insert(0, first);
                vec![of("fields", fields)]
            }
            "AddTableView" => vec![of("tabs", json!([]))],
            "ApplyAppDraft"
            | "BindAppConnection"
            | "RestoreAppVersion"
            | "SetAppDraftConnection" => {
                let app = self.own_app();
                let of_app = |number: u32| {
                    vec![
                        of("block", app.clone()),
                        of("alias", json!("ours")),
                        of("number", json!(number)),
                    ]
                };
                match name {
                    "ApplyAppDraft" => {
                        self.do_as_person("SetAppDraftConnection", &of_app(2));
                        let summary = [of_app(2), vec![of("summary", json!("Works"))]].concat();
                        self.do_as_person("SetAppDraftCheck", &summary);
                    }
                    "RestoreAppVersion" => {
                        self.app_version(&app, "clients", 2);
                        self.app_version(&app, "own", 3);
                    }
                    _ => {}
                }
                of_app(2)
            }
            "BreakSection" => {
                let (_, view) = self.linked_text();
                vec![of("view", json!(view)), of("at", json!(6))]
            }
            "ChangeValues" => {
                let add = json!({"Links": [self.given["mara"]]});
                let values =
                    json!([{"field": self.given["client"], "add": add, "remove": "Empty"}]);
                vec![of("cells", json!([])), of("values", values)]
            }
            "CopyBlock" => {
                let (_, view) = self.linked_text();
                vec![of("view", json!(view))]
            }
            "CreateAutomation" => self.automation("clients"),
            "SetAutomation" => {
                let own = self.automation("own");
                let Some(Created::Automation(made)) = self.do_as_person("CreateAutomation", &own)
                else {
                    panic!("an Automation")
                };
                [
                    self.automation("clients"),
                    vec![of("automation", json!(made))],
                ]
                .concat()
            }
            "CreatePage" => vec![of("table", Value::Null)],
            "CreatePageFrom" | "InsertTemplate" => {
                let template = self.template();
                vec![of("template", template), of("parent", Value::Null)]
            }
            "SetPageTemplate" => {
                let copy = [
                    ("page", self.given["notes"].clone()),
                    ("template", json!(true)),
                ];
                let Some(Created::Page(made)) = self.do_as_person("DuplicatePage", &copy) else {
                    panic!("a template")
                };
                self.ids.extend(ids_in(made.as_str()));
                vec![of("template", json!(made))]
            }
            "CreateRole" => self.role("clients"),
            "ProtectPage" | "ProtectTable" => {
                let own = self.role("own");
                let Some(Created::Role(role)) = self.do_as_person("CreateRole", &own) else {
                    panic!("a Role")
                };
                vec![
                    of("roles", json!([role])),
                    of("page", self.given["notes"].clone()),
                ]
            }
            "SetRole" => {
                let own = self.role("own");
                let Some(Created::Role(made)) = self.do_as_person("CreateRole", &own) else {
                    panic!("a Role")
                };
                [self.role("clients"), vec![of("role", json!(made))]].concat()
            }
            "DuplicatePage" => {
                self.linked_text();
                vec![of("template", json!(false))]
            }
            "DuplicateTable" => vec![
                of("table", self.given["own"].clone()),
                of("tabs", json!([])),
            ],
            "EditPage" => {
                let page = PageId::stored(&self.text("page"));
                add_text(&mut self.w, &page, None, "Read this");
                let new = format!("Read [notes](liquid://page/{})", self.text("notes"));
                let read = self.action();
                let passages = json!([{"old": "Read this", "new": new}]);
                vec![of("read", json!(read)), of("passages", passages)]
            }
            "EditSection" => {
                let page = PageId::stored(&self.text("page"));
                let (block, _) = add_text(&mut self.w, &page, None, "See the notes");
                let link = format!("liquid://page/{}", self.text("notes"));
                let edit = json!({"Mark": {"start": 9, "end": 14, "mark": {"Link": link}}});
                vec![of("block", json!(block)), of("edits", json!([edit]))]
            }
            "ImportMarkdown" => {
                let files = json!([{"path": "a.md", "text": self.given["text"]}]);
                vec![of("files", files), of("images", json!([]))]
            }
            "JoinField" => {
                self.joined();
                let field = self.given["budgeted"].clone();
                vec![of("field", field), of("column", Value::Null)]
            }
            "JoinValue" | "OrderValues" => {
                self.joined();
                let state = self.given["state"].clone();
                let other = self.given["ready"].clone();
                match name {
                    "JoinValue" => vec![of("option", other), of("value", Value::Null)],
                    _ => vec![of("column", state)],
                }
            }
            "JoinSection" => {
                let (_, second) = self.linked_text();
                let page = PageId::stored(&self.text("page"));
                add_text(&mut self.w, &page, None, "First");
                vec![of("view", json!(second))]
            }
            "AddRepositories" | "AddSource" | "MoveSource" => {
                let repositories = json!([{"owner": "ours", "name": "notes"}]);
                let file = vec![of("kind", json!("File")), of("repositories", repositories)];
                if name != "MoveSource" {
                    return file;
                }
                let file = [file, vec![of("parent", Value::Null)]].concat();
                let Some(Created::Source(source)) = self.do_as_person("AddSource", &file) else {
                    panic!("a Source")
                };
                vec![of("source", json!(source))]
            }
            "MoveRow" => {
                let done = json!({"Select": self.given["option"]});
                vec![of("group", json!([self.given["chosen"], done]))]
            }
            "MoveViewRow" => {
                self.joined();
                let done = json!({"Select": self.given["values"][0]});
                vec![of("group", json!([self.given["state"], done]))]
            }
            "PasteMarkdown" => {
                let page = PageId::stored(&self.text("page"));
                let (_, view) = add_text(&mut self.w, &page, None, "Here");
                vec![of("view", json!(view))]
            }
            "SetCell" => vec![of("field", self.given["client"].clone())],
            "SetChart" => {
                let (block, _) = self.block_of("AddChartBlock", &[]);
                let source = json!({"Table": self.given["clients"]});
                let setup =
                    json!({"kind": "Bar", "source": source, "group": null, "value": "Count"});
                vec![of("block", block), of("setup", setup)]
            }
            "SetFieldFormula" => {
                let formula = format!("{{{}}} * 2", self.text("field"));
                vec![
                    of("field", self.given["twice"].clone()),
                    of("formula", json!(formula)),
                ]
            }
            "SetFieldLink" => vec![of("field", self.given["free"].clone())],
            "SetTabHidden" | "SetTabLimit" => vec![
                of("field", self.given["chosen"].clone()),
                of("value", json!({"Select": self.given["option"]})),
                of("hidden", json!(true)),
                of("rows", json!(3)),
            ],
            "AddRows" => {
                let cells = json!([[self.given["client"], {"Links": [self.given["mara"]]}]]);
                vec![of("rows", json!([cells]))]
            }
            "SetOutsideRow" => {
                let table = BlockId::stored(&self.text("own"));
                let field = FieldId::stored(&self.text("chosen"));
                let done = Cell::Select(OptionId::stored(&self.text("option")));
                let row = self.w.receive_row(&table, &[(field, done)]).unwrap().0;
                vec![of("row", json!(row)), of("state", json!("LetThrough"))]
            }
            "ChangeTables" | "ImportTables" | "PasteTable" => {
                let field = FieldId::new().unwrap();
                let made = name == "PasteTable";
                let table = match made {
                    true => json!(BlockId::new().unwrap()),
                    false => self.given["own"].clone(),
                };
                let row = match made {
                    true => json!(crate::RowId::new().unwrap()),
                    false => self.given["row"].clone(),
                };
                let change = json!({
                    "table": table,
                    "fields": [{"field": field, "added": true, "name": "Client", "kind": "Link",
                        "several": true, "format": {}, "found": false,
                        "link": self.given["clients"]}],
                    "rows": [{"row": row, "added": made,
                        "cells": [[field, {"Links": [self.given["mara"]]}]]}],
                });
                vec![
                    of("tables", json!([change.clone()])),
                    of("change", change),
                    of("file", json!("a.csv")),
                    of("place", Value::Null),
                ]
            }
            "SetRows" => {
                let links = json!([[self.given["client"], {"Links": [self.given["mara"]]}]]);
                vec![of("sets", json!([[[self.given["row"]], links]]))]
            }
            "MoveRows" => {
                let client = self.given["client"].clone();
                self.do_as_person("SetCell", &[of("field", client.clone())]);
                vec![
                    of("from", self.given["own"].clone()),
                    of("rows", json!([self.given["row"]])),
                    of("to", self.given["clients"].clone()),
                    of("fields", json!([[client, "Add"]])),
                ]
            }
            "SetTabFolded" => {
                self.do_as_person("SetTabGroup", &[]);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

type At = Vec<String>;

fn told(value: &ScalarValue) -> Vec<Id> {
    match value {
        ScalarValue::Str(text) => ids_in(text).collect(),
        _ => Vec::new(),
    }
}

fn everywhere(
    doc: &AutoCommit,
    (object, path): (&ObjId, &mut At),
    heads: &[automerge::ChangeHash],
    found: &mut BTreeSet<(Id, At)>,
) {
    let kind = doc.object_type(object).unwrap();
    if kind == ObjType::Text {
        for mark in crate::marks::of(doc, object, Some(heads)).unwrap() {
            found.extend(told(mark.value()).into_iter().map(|id| (id, path.clone())));
        }
        return;
    }
    let mut each = |key: Option<String>, value: Held, id: ObjId| {
        if let Some(key) = &key {
            path.push(key.clone());
            found.extend(ids_in(key).map(|id| (id, path.clone())));
        }
        match value {
            Held::Object(_) => everywhere(doc, (&id, path), heads, found),
            Held::Scalar(value) => {
                found.extend(told(&value).into_iter().map(|id| (id, path.clone())));
            }
        }
        if key.is_some() {
            path.pop();
        }
    };
    if kind == ObjType::List {
        for at in 0..doc.length_at(object, heads) {
            let (value, id) = doc.get_at(object, at, heads).unwrap().unwrap();
            each(None, value.into_owned(), id);
        }
        return;
    }
    for key in doc.keys_at(object, heads).collect::<Vec<_>>() {
        let (value, id) = doc.get_at(object, key.as_str(), heads).unwrap().unwrap();
        each(Some(key), value.into_owned(), id);
    }
}

fn is_a_record(document: &Document, path: &[String]) -> bool {
    let first = path[0].as_str();
    let last = path[path.len() - 1].as_str();
    let is_name = path.len() > 2
        && !last.contains('/')
        && ["fields", "rows", "options", "cells", "tabs"].contains(&path[path.len() - 2].as_str());
    let is_derived = match document {
        Document::Workspace => {
            ["links", "section-values", "tables", "apps", "proposals"].contains(&first)
        }
        Document::Table(_) if last.starts_with("not_sorted.") => true,
        Document::Table(_) | Document::App(_) => first == "views",
        Document::Page(_) if last.starts_with("ranks/") => true,
        _ => first.starts_with("origin/"),
    };
    is_derived || is_name && ids_in(last).next().is_some()
}

fn untold(w: &mut Workspace<Flaky>, action: &ActionId, ids: &HashSet<Id>) -> Vec<String> {
    let action = w.actions(std::slice::from_ref(action)).unwrap().remove(0);
    let mut missing = Vec::new();
    for (document, hash) in &action.changes {
        let doc = w.doc(document).unwrap();
        let deps = doc.get_change_by_hash(hash).unwrap().deps().to_vec();
        let read = |heads: &[automerge::ChangeHash]| {
            let mut found = BTreeSet::new();
            everywhere(doc, (&ROOT, &mut At::new()), heads, &mut found);
            found
        };
        let (before, after) = (read(&deps), read(&[*hash]));
        let written = references_written(doc, document, hash).puts;
        for (id, path) in after.difference(&before) {
            let known = written.iter().any(|(known, place)| {
                known == id && path.join("\n").starts_with(&place.join("\n"))
            });
            if ids.contains(id) && !known && !is_a_record(document, path) {
                missing.push(format!("{document:?} {path:?} {id:032x}"));
            }
        }
    }
    missing
}

#[test]
fn every_change_that_writes_a_reference_is_known_with_the_place_it_wrote() {
    let known: HashSet<&str> = REFERS.iter().chain(PLAIN).copied().collect();
    let mut wrong = Vec::new();
    for name in every_mutation() {
        if !known.contains(&*name) {
            wrong.push(format!("{name}: say whether it can write a reference"));
        }
        let mut bench = Bench::new();
        let refers = REFERS.contains(&&*name);
        let more = if refers {
            bench.prepared(&name)
        } else {
            Vec::new()
        };
        let mut given = bench.given.clone();
        given.extend(more);
        if name == "AddRow" {
            given.remove("after");
        }
        let mutation = serde_json::from_value(json!({ &*name: given }));
        let done = mutation.map(|mutation| apply(&mut bench.w, mutation));
        let applied = match done {
            Ok(Ok(applied)) => applied,
            other => {
                if refers {
                    wrong.push(format!("{name}: {other:?}"));
                }
                continue;
            }
        };
        let missing = untold(&mut bench.w, &applied.action, &bench.ids);
        wrong.extend(
            missing
                .iter()
                .map(|missing| format!("{name}: untold {missing}")),
        );
        let sought = Sought {
            own: bench.ids,
            ..Sought::default()
        };
        bench.w.read_mentions(&bench.agents[0]).unwrap();
        let found = bench.w.uses_of(&sought).unwrap();
        let used = found.iter().any(|used| used.writer.id == applied.action);
        if used != refers {
            wrong.push(format!("{name}: a reference is found: {used}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
