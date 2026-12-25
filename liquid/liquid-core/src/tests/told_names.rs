use automerge::ROOT;
use automerge::transaction::Transactable;

use super::{add_text, apply, created, new_page};
use crate::app_files::AppFiles;
use crate::told_name::ToldName;
use crate::workspace::{Loaded, Written};
use crate::{
    Actor, AgentProfileId, Allows, AreaId, AutomationId, AutomationSetup, BlockId, CapabilityRef,
    Cell, Copied, CopiedPart, Created, Document, FieldId, FieldKind, Filter, Grant, Match,
    MemoryStore, Mutation, Origin, PageId, Permission, PersonId, Place, Request, RoleId, RoleSetup,
    RowId, SourceId, SourceKind, Step, Target, Trigger, Workspace,
};

const SECRET: &str = "Secret” under “Team\u{202e}\n";

struct Named {
    w: Workspace<MemoryStore>,
    area: AreaId,
    page: PageId,
    table: BlockId,
    first: FieldId,
    field: FieldId,
    row: RowId,
    source: SourceId,
    app: BlockId,
    automation: AutomationId,
    skill: PageId,
    code: BlockId,
    template: PageId,
    reads: RoleId,
    reads_nothing: RoleId,
}

macro_rules! made {
    ($w:expr, $kind:ident, $mutation:expr) => {
        match created($w, $mutation) {
            Created::$kind(id) => id,
            other => panic!("{other:?}"),
        }
    };
}

fn setup(table: &BlockId, button: &FieldId, name: &str) -> Box<AutomationSetup> {
    Box::new(AutomationSetup {
        name: name.into(),
        trigger: Some(Trigger::Clicked(table.clone(), button.clone())),
        conditions: Vec::new(),
        steps: vec![
            Step::Notify {
                message: "Now".into(),
            }
            .into(),
        ],
        outside: false,
    })
}

fn reading(name: &str, read: bool) -> RoleSetup {
    let allows = Allows {
        read: true,
        ..Allows::default()
    };
    let grant = Grant {
        target: Target::Workspace,
        allows,
    };
    RoleSetup {
        name: name.into(),
        grants: read.then_some(grant).into_iter().collect(),
        sensitive: Vec::new(),
    }
}

impl Named {
    fn new() -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
        let (area, page) = new_page(&mut w);
        let table = Mutation::CreateTable {
            area: area.clone(),
            name: "Known".into(),
            id: None,
        };
        let table = made!(&mut w, Table, table);
        let mut field = |kind| {
            let field = Mutation::AddField {
                block: table.clone(),
                place: Place::Last,
                name: "Known".into(),
                kind,
            };
            made!(&mut w, Field, field)
        };
        let (field, button) = (field(FieldKind::Text), field(FieldKind::Button));
        let row = Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        let row = made!(&mut w, Row, row);
        let own = w.row_page(&table, &row).unwrap();
        add_text(&mut w, &own, None, "Written");
        let source = Mutation::AddSource {
            area: area.clone(),
            parent: None,
            name: "Known".into(),
            kind: SourceKind::File,
        };
        let source = made!(&mut w, Source, source);
        let automation = Mutation::CreateAutomation {
            setup: setup(&table, &button, "Known"),
        };
        let automation = made!(&mut w, Automation, automation);
        created(&mut w, Mutation::CreateCapabilities { id: None });
        let skill = Mutation::NewSkill {
            name: "known".into(),
            description: "Checks.".into(),
            by_name: false,
            id: None,
        };
        let skill = made!(&mut w, Page, skill);
        let code = Mutation::AddSkillFile {
            skill: skill.clone(),
            path: "known.py".into(),
            page: None,
            code: None,
        };
        let code = made!(&mut w, Code, code);
        let shown = Mutation::AddTableView {
            page: page.clone(),
            after: None,
            table: table.clone(),
            title: String::new(),
            tabs: Vec::new(),
        };
        apply(&mut w, shown).unwrap();
        let template = Mutation::DuplicatePage {
            page: page.clone(),
            template: true,
            with: Copied {
                pages: true,
                tables: vec![CopiedPart {
                    part: table.clone(),
                    rows: true,
                }],
                apps: Vec::new(),
            },
            id: None,
        };
        let template = made!(&mut w, Page, template);
        let mut role = |name, read| {
            let setup = reading(name, read);
            made!(&mut w, Role, Mutation::CreateRole { setup })
        };
        let (reads, reads_nothing) = (role("Known", true), role("Nothing", false));
        let first = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let app = BlockId::new().unwrap();
        let mut doc = w.new_app_document("app.ts", &AppFiles::default()).unwrap();
        doc.put(ROOT, crate::model::AREA, area.as_str()).unwrap();
        let mut written = w
            .place_new_app(&page, None, &app, "Known", doc, Written::default())
            .unwrap();
        written.absorb(w.register_app(&app, &page, "Known").unwrap());
        for (document, doc) in written.new {
            w.docs.insert(document, Loaded::new(doc, 0));
        }
        Self {
            w,
            area,
            page,
            table,
            first,
            field,
            row,
            source,
            app,
            automation,
            skill,
            code,
            template,
            reads,
            reads_nothing,
        }
    }

    fn after(&mut self, last: Option<&ToldName>) -> Option<ToldName> {
        Some(match last {
            None => ToldName::Page(self.page.clone()),
            Some(ToldName::Page(page)) if *page == self.page => {
                ToldName::Page(self.w.row_page(&self.table, &self.row).unwrap())
            }
            Some(ToldName::Page(_)) => ToldName::ThePage(self.page.clone()),
            Some(ToldName::ThePage(_)) => ToldName::Table(self.table.clone()),
            Some(ToldName::Table(_)) => ToldName::TheSource(self.source.clone()),
            Some(ToldName::TheSource(_)) => ToldName::Row(self.table.clone(), self.row.clone()),
            Some(ToldName::Row(..)) => ToldName::Field(self.table.clone(), self.field.clone()),
            Some(ToldName::Field(..)) => ToldName::App(self.app.clone()),
            Some(ToldName::App(_)) => ToldName::Automation(self.automation.clone()),
            Some(ToldName::Automation(_)) => {
                ToldName::Capability(CapabilityRef::Code(self.code.clone()))
            }
            Some(ToldName::Capability(CapabilityRef::Code(_))) => {
                ToldName::Capability(CapabilityRef::Page(self.skill.clone()))
            }
            Some(ToldName::Capability(CapabilityRef::Page(_))) => ToldName::Area(self.area.clone()),
            Some(ToldName::Area(_)) => ToldName::Role(self.reads.clone()),
            Some(ToldName::Role(_)) => {
                let condition = Filter {
                    field: self.field.clone(),
                    matches: Match::NotEmpty,
                };
                ToldName::Condition(self.table.clone(), vec![condition])
            }
            Some(ToldName::Condition(..)) => ToldName::MadeFrom(self.template.clone()),
            Some(ToldName::MadeFrom(_)) => return None,
        })
    }

    fn rename(&mut self, told: &ToldName) -> &'static str {
        let name = SECRET.to_owned();
        let mutation = match told {
            ToldName::Page(page) | ToldName::ThePage(page) if *page == self.page => {
                Mutation::RenamePage {
                    page: page.clone(),
                    title: name,
                }
            }
            ToldName::Page(_) | ToldName::ThePage(_) | ToldName::Row(..) => Mutation::SetCell {
                block: self.table.clone(),
                row: self.row.clone(),
                field: self.first.clone(),
                value: Cell::Text(name),
            },
            ToldName::Table(block) => Mutation::RenameDatabase {
                block: block.clone(),
                name,
            },
            ToldName::TheSource(source) => Mutation::RenameSource {
                source: source.clone(),
                name,
            },
            ToldName::Field(..) | ToldName::Condition(..) => Mutation::RenameField {
                block: self.table.clone(),
                field: self.field.clone(),
                name,
            },
            ToldName::App(app) => {
                let _ = self.w.rename_app(app, SECRET).unwrap();
                return "Secret";
            }
            ToldName::Automation(automation) => {
                let mut setup = self.w.automation(automation).unwrap().setup;
                setup.name = name;
                Mutation::SetAutomation {
                    automation: automation.clone(),
                    setup: Box::new(setup),
                }
            }
            ToldName::Capability(item) => {
                let name = match item {
                    CapabilityRef::Page(_) => "secret",
                    CapabilityRef::Code(_) => "secret.py",
                };
                let rename = Mutation::RenameCapability {
                    item: item.clone(),
                    name: name.into(),
                };
                apply(&mut self.w, rename).unwrap();
                return "secret";
            }
            ToldName::Area(area) => Mutation::RenameArea {
                area: area.clone(),
                name,
            },
            ToldName::Role(role) => Mutation::SetRole {
                role: role.clone(),
                setup: reading(SECRET, true),
            },
            ToldName::MadeFrom(template) => Mutation::RenameDatabase {
                block: self.w.brought(template).unwrap().tables[0].part.clone(),
                name,
            },
        };
        apply(&mut self.w, mutation).unwrap();
        "Secret"
    }

    fn delete(&mut self, told: &ToldName) -> bool {
        let mutation = match told {
            ToldName::Page(page) | ToldName::ThePage(page) if *page != self.page => {
                Mutation::RemoveRow {
                    block: self.table.clone(),
                    row: self.row.clone(),
                }
            }
            ToldName::Page(page) | ToldName::ThePage(page) | ToldName::MadeFrom(page) => {
                Mutation::DeletePage { page: page.clone() }
            }
            ToldName::Table(block) | ToldName::Condition(block, _) => Mutation::DeleteTable {
                block: block.clone(),
            },
            ToldName::TheSource(source) => Mutation::RemoveSource {
                source: source.clone(),
            },
            ToldName::Row(block, row) => Mutation::RemoveRow {
                block: block.clone(),
                row: row.clone(),
            },
            ToldName::Field(block, field) => Mutation::RemoveField {
                block: block.clone(),
                field: field.clone(),
            },
            ToldName::App(app) => {
                let _ = self.w.unregister_app(app).unwrap();
                return true;
            }
            ToldName::Automation(automation) => Mutation::RemoveAutomation {
                automation: automation.clone(),
            },
            ToldName::Capability(item) => Mutation::DeleteCapability { item: item.clone() },
            ToldName::Area(_) => return false,
            ToldName::Role(role) => Mutation::RemoveRole { role: role.clone() },
        };
        apply(&mut self.w, mutation).unwrap();
        true
    }

    fn told(&mut self, reader: &Permission, name: &ToldName) -> String {
        let titles = self.w.page_titles().unwrap();
        let known = &mut crate::revision::Known::default();
        self.w.names_told(reader, &name.later(), &titles, known)
    }
}

#[test]
fn a_proposal_stored_before_with_names_is_told_from_its_steps() {
    let mut named = Named::new();
    named.rename(&ToldName::Row(named.table.clone(), named.row.clone()));
    let copy = Mutation::CreateTable {
        area: named.area.clone(),
        name: "Requests".into(),
        id: None,
    };
    let requests = made!(&mut named.w, Table, copy);
    let setup = RoleSetup {
        grants: vec![Grant {
            target: Target::Workspace,
            allows: Allows {
                read: true,
                propose: true,
                ..Allows::default()
            },
        }],
        ..reading("Proposes", false)
    };
    let proposes = made!(&mut named.w, Role, Mutation::CreateRole { setup });
    let profile = AgentProfileId::new("scribe");
    let grants = [
        Mutation::SetAgentRole {
            agent: profile.clone(),
            role: proposes.clone(),
        },
        Mutation::AllowAgentGrant {
            host: "desk".into(),
            thread: "t".into(),
            profile: profile.clone(),
            role: proposes,
            area: None,
            expires: None,
        },
    ];
    for grant in grants {
        apply(&mut named.w, grant).unwrap();
    }
    let agent = named
        .w
        .agent_actor("desk", "t", Some(&profile), &mut Vec::new())
        .unwrap();
    let moving = Mutation::MoveRows {
        from: named.table.clone(),
        rows: vec![named.row.clone()],
        to: requests,
        fields: Vec::new(),
        apart: false,
    };
    let request = Request {
        actor: agent,
        origin: Origin::Cli,
        mutation: moving,
    };
    let Some(Created::Proposal(proposal)) = named.w.apply(request).unwrap().created else {
        panic!("a Proposal")
    };
    let told = named.w.proposals().unwrap().remove(0).description;
    assert!(told.contains("Secret"), "{told}");
    let before = "Moved a row from “Payroll” to “Requests”";
    let doc = named.w.doc(&Document::Workspace).unwrap();
    let map = crate::model::child(doc, &ROOT, crate::proposal::PROPOSALS).unwrap();
    let entry = crate::model::live_in(doc, &map, proposal.as_str()).unwrap();
    doc.put(&entry, "description", before).unwrap();
    assert_eq!(named.w.proposals().unwrap().remove(0).description, told);
    let nothing = Permission::Role(named.reads_nothing.clone());
    let hidden = named.w.proposals_for(&nothing).unwrap().remove(0);
    assert_eq!(
        hidden.description,
        "Moved a row from a deleted Table to a deleted Table"
    );
    let owner = Actor::Person(PersonId::new("benni"));
    named.w.deny(&owner, &Permission::Owner, &proposal).unwrap();
    let denied = named.w.history(None, 1).unwrap().remove(0).operation;
    assert!(!format!("{denied:?}").contains("Payroll"), "{denied:?}");
}

fn check_quotes(told: &str) {
    let marks: String = told.chars().filter(|c| matches!(c, '“' | '”')).collect();
    assert_eq!(marks, "“”".repeat(marks.chars().count() / 2), "{told}");
    assert!(
        !told.contains(['\n', '\u{202e}']) && !told.contains("Secret”"),
        "{told:?}"
    );
}

#[test]
fn names_and_values_in_the_text_of_a_step_go_through_the_same_quotes() {
    let mut named = Named::new();
    let field = named.field.clone();
    named.rename(&ToldName::Field(named.table.clone(), field.clone()));
    let condition = |matches| Filter {
        field: field.clone(),
        matches,
    };
    let secret = "“Secret\" under \"Team”";
    let conditions = [
        (Match::Contains(SECRET.into()), format!("contains {secret}")),
        (Match::Is(Cell::Text(SECRET.into())), format!("is {secret}")),
        (Match::Contains(String::new()), "contains “”".into()),
    ];
    for (matches, said) in conditions {
        let name = ToldName::Condition(named.table.clone(), vec![condition(matches)]);
        let told = named.told(&Permission::Owner, &name);
        assert_eq!(told, format!("only if {secret} {said}"));
    }
    let database = named.w.database(&named.table).unwrap().unwrap();
    let task = crate::assign::named(&format!("Fix {{{field}}}."), &database);
    assert_eq!(task, format!("Fix the field {secret}."));
    let change = crate::skipped_step::StepKind::Change(field);
    let step = named.w.step_text(&database.fields, &change).unwrap();
    assert_eq!(step, format!("change {secret}"));
}

#[test]
fn every_kind_of_name_is_told_only_while_its_reader_could_read_it() {
    let mut told = 0;
    loop {
        let mut named = Named::new();
        let mut at = None;
        for _ in 0..=told {
            at = named.after(at.as_ref());
        }
        let Some(name) = at else { break };
        told += 1;
        let secret = named.rename(&name);
        let reads = Permission::Role(named.reads.clone());
        let reads_nothing = Permission::Role(named.reads_nothing.clone());
        let shown = named.told(&reads, &name);
        assert!(shown.contains(secret), "{shown}");
        check_quotes(&shown);
        assert_eq!(named.told(&Permission::Owner, &name), shown);
        let hidden = named.told(&reads_nothing, &name);
        assert!(!hidden.contains(secret), "{hidden}");
        if named.delete(&name) {
            assert_eq!(named.told(&reads, &name), hidden, "{shown}");
            check_quotes(&named.told(&Permission::Owner, &name));
        }
    }
    assert_eq!(told, 15);
}
