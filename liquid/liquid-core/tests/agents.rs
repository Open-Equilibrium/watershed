#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, Applied, AreaId, BlockId, Capability, Cell, ChartKind,
    ChartSetup, ChartSource, ChartValue, Created, Error, FieldId, FieldKind, Grant, LIQUID_AI,
    LineId, LineSetup, LineStyle, Mutation, OTHER_AGENTS, Operation, Origin, PageId, Permission,
    PersonId, Place, Proposal, ProposalId, Purge, Request, RoleSetup, Sensitive, Shown, Target,
    Template,
};
use serde_json::json;
use std::path::PathBuf;

const READ: Allows = Allows {
    read: true,
    propose: false,
    apply: false,
    approve: false,
    manage: false,
};

const EDIT: Allows = Allows {
    apply: true,
    ..READ
};

const SUGGEST: Allows = Allows {
    propose: true,
    ..READ
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("liquid-agents-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn table(workspace: &mut Workspace, area: &AreaId, name: &str) -> BlockId {
    let Created::Table(table) = created(
        workspace,
        Mutation::CreateTable {
            id: None,
            area: area.clone(),
            name: name.into(),
        },
    ) else {
        panic!("a Table")
    };
    table
}

fn agent(profile: &str) -> Actor {
    Actor::Agent {
        profile: AgentProfileId::new(profile),
        for_person: PersonId::new("benni"),
        thread: format!("thread-{profile}"),
    }
}

struct Office {
    w: Workspace,
    area: AreaId,
    page: PageId,
    expenses: BlockId,
}

impl Office {
    fn new() -> Self {
        let (mut workspace, area, page) = private_page("Budget");
        let expenses = table(&mut workspace, &area, "Expenses");
        Self {
            w: workspace,
            area,
            page,
            expenses,
        }
    }

    fn act(&mut self, actor: &Actor, mutation: Mutation) -> Result<Applied, Error> {
        self.w.apply(Request {
            actor: actor.clone(),
            origin: Origin::Ui,
            mutation,
        })
    }

    fn edit(&mut self, mutation: Mutation) -> Result<Applied, Error> {
        apply(&mut self.w, mutation)
    }

    fn proposed(&mut self, actor: &Actor, mutation: Mutation) -> ProposalId {
        match self.act(actor, mutation).unwrap().created {
            Some(Created::Proposal(proposal)) => proposal,
            other => panic!("a proposal, got {other:?}"),
        }
    }

    fn assign(&mut self, grants: Vec<Grant>) {
        let setup = RoleSetup {
            name: "Narrow".into(),
            grants,
            sensitive: Sensitive::ALL.into(),
        };
        let Created::Role(role) = created(&mut self.w, Mutation::CreateRole { setup }) else {
            panic!()
        };
        self.edit(Mutation::SetAgentRole {
            agent: AgentProfileId::new("scribe"),
            role,
        })
        .unwrap();
    }

    fn local(&self, allows: Allows) -> Grant {
        Grant {
            target: Target::Area(self.area.clone()),
            allows,
        }
    }

    fn page_entries(&mut self) -> Vec<liquid_core::PageEntry> {
        self.w.pages(&self.area).unwrap()
    }

    fn has_page(&mut self) -> bool {
        let page = self.page.clone();
        self.page_entries().iter().any(|entry| entry.id == page)
    }

    fn page_protected(&mut self) -> bool {
        let page = self.page.clone();
        self.page_entries()
            .iter()
            .any(|entry| entry.id == page && entry.protected)
    }

    fn proposals(&mut self) -> Vec<Proposal> {
        self.w.proposals().unwrap()
    }

    fn trusted(&mut self, profile: &str) -> Actor {
        self.edit(Mutation::AllowAgentGrant {
            thread: format!("thread-{profile}"),
            profile: AgentProfileId::new(profile),
            role: Template::CanManage.id(),
            area: None,
            expires: None,
        })
        .unwrap();
        agent(profile)
    }
}

#[test]
fn an_agent_deleting_a_page_proposes_and_approval_deletes_it_and_undo_restores_it() {
    let mut office = Office::new();
    let scribe = office.trusted("scribe");
    let page = office.page.clone();
    let proposal = office.proposed(&scribe, Mutation::DeletePage { page });
    assert!(office.has_page(), "a proposal deletes nothing");
    let listed = office.proposals();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, proposal);
    assert_eq!(listed[0].actor, scribe);
    assert_eq!(listed[0].description, "Deleted the Page “Budget”");

    let approve = |w: &mut Workspace, template: Template| {
        w.approve(&owner(), &Permission::Role(template.id()), &proposal)
    };
    assert!(matches!(
        approve(&mut office.w, Template::CanEdit),
        Err(Error::Denied {
            capability: Capability::Approve,
            ..
        })
    ));
    assert!(office.has_page());
    assert_eq!(office.proposals().len(), 1);
    approve(&mut office.w, Template::CanManage).unwrap();
    assert!(!office.has_page());
    assert!(office.proposals().is_empty());

    assert!(office.w.undo(&owner()).unwrap().is_some());
    assert!(office.has_page());
}

#[test]
fn changes_to_roles_assignments_and_protection_wait_for_an_agent() {
    let mut office = Office::new();
    let scribe = office.trusted("scribe");
    let page = office.page.clone();
    office.proposed(
        &scribe,
        Mutation::CreateRole {
            setup: RoleSetup {
                name: "Helper".into(),
                grants: Vec::new(),
                sensitive: Sensitive::ALL.into(),
            },
        },
    );
    office.proposed(
        &scribe,
        Mutation::SetAgentRole {
            agent: AgentProfileId::new("scribe"),
            role: Template::CanManage.id(),
        },
    );
    office.proposed(
        &scribe,
        Mutation::ProtectPage {
            page,
            roles: Vec::new(),
        },
    );
    assert_eq!(office.proposals().len(), 3);
    assert_eq!(office.w.roles().unwrap().len(), 3);
    assert_eq!(
        office.w.agent_roles().unwrap(),
        [
            (AgentProfileId::new(LIQUID_AI), Template::CanEdit.id()),
            (AgentProfileId::new(OTHER_AGENTS), Template::CanEdit.id()),
        ]
    );
    assert!(!office.page_protected());
}

#[test]
fn approving_refuses_with_a_reason_when_its_target_is_gone_and_keeps_the_proposal() {
    let mut office = Office::new();
    let scribe = office.trusted("scribe");
    let page = office.page.clone();
    let proposal = office.proposed(&scribe, Mutation::DeletePage { page: page.clone() });
    office.edit(Mutation::DeletePage { page }).unwrap();
    let refused = office
        .w
        .approve(&owner(), &Permission::Owner, &proposal)
        .unwrap_err();
    assert_eq!(
        refused,
        Error::Refused("The Page this change deletes no longer exists.".into())
    );
    assert_eq!(office.proposals().len(), 1);
}

#[test]
fn a_copy_or_placement_of_a_table_needs_read_on_it() {
    let mut office = Office::new();
    let archive = area(&mut office.w, "Archive");
    let secret = table(&mut office.w, &archive, "Secret");
    let page = office.page.clone();
    office.assign(vec![office.local(EDIT)]);
    let scribe = office.trusted("scribe");
    for mutation in [
        Mutation::DuplicateTable {
            id: None,
            page: page.clone(),
            after: None,
            table: secret.clone(),
            name: "Copy".into(),
            tabs: vec![],
        },
        Mutation::AddTableView {
            page,
            after: None,
            table: secret,
            title: "Peek".into(),
            tabs: vec![],
        },
    ] {
        assert_eq!(office.act(&scribe, mutation).unwrap_err(), unreadable());
    }
    assert_eq!(office.proposals().len(), 0);
}

#[test]
fn purging_a_page_or_table_for_good_takes_its_proposals_and_their_history_with_it() {
    let mut office = Office::new();
    office.assign(vec![office.local(SUGGEST)]);
    let scribe = office.trusted("scribe");
    let (page, expenses) = (office.page.clone(), office.expenses.clone());
    office.proposed(
        &scribe,
        Mutation::RenamePage {
            page: page.clone(),
            title: "Plans".into(),
        },
    );
    let denied = office.proposed(&scribe, Mutation::DeletePage { page: page.clone() });
    office
        .w
        .deny(&owner(), &Permission::Owner, &denied)
        .unwrap();
    let row = office.proposed(
        &scribe,
        Mutation::AddRow {
            block: expenses.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
    );
    office
        .edit(Mutation::DeletePage { page: page.clone() })
        .unwrap();
    office.w.purge(&owner(), &Purge::Page(page)).unwrap();
    let listed: Vec<ProposalId> = office.proposals().into_iter().map(|kept| kept.id).collect();
    assert_eq!(listed, [row]);

    office
        .edit(Mutation::DeleteTable {
            block: expenses.clone(),
        })
        .unwrap();
    office.w.purge(&owner(), &Purge::Table(expenses)).unwrap();
    assert!(office.proposals().is_empty());
    let history = office.w.history(None, 100).unwrap();
    assert!(
        history.iter().all(|action| !matches!(
            action.operation,
            Operation::Proposed { .. } | Operation::Denied { .. }
        )),
        "no purged proposal keeps its title in History"
    );
}

fn unreadable() -> Error {
    Error::Denied {
        capability: Capability::Read,
        table: String::new(),
    }
}

fn chart(w: &mut Workspace, page: &PageId, source: ChartSource, value: ChartValue) -> BlockId {
    let id = block(
        w,
        Mutation::AddChartBlock {
            id: None,
            page: page.clone(),
            after: None,
        },
    )
    .0;
    apply(w, set_chart(page, &id, source, value)).unwrap();
    id
}

fn set_chart(page: &PageId, block: &BlockId, source: ChartSource, value: ChartValue) -> Mutation {
    Mutation::SetChart {
        page: page.clone(),
        block: block.clone(),
        setup: ChartSetup {
            kind: ChartKind::Bar,
            source: Some(source),
            group: None,
            value,
        },
    }
}

fn formula(table: &BlockId, field: &FieldId, formula: String) -> Mutation {
    Mutation::SetFieldFormula {
        block: table.clone(),
        field: field.clone(),
        formula,
    }
}

fn line(formula: String) -> LineSetup {
    LineSetup {
        label: "Total".into(),
        formula,
        style: LineStyle::Plain,
    }
}

fn calculation(w: &mut Workspace, page: &PageId) -> (BlockId, LineId) {
    let block = block(
        w,
        Mutation::AddCalculationBlock {
            id: None,
            page: page.clone(),
            after: None,
        },
    )
    .0;
    let id = w.calculation(page, &block).unwrap().unwrap().lines[0]
        .id
        .clone();
    (block, id)
}

#[test]
fn derived_fields_hide_every_unreadable_reference_from_writes_reads_sorts_and_filters() {
    let mut office = Office::new();
    let page = office.page.clone();
    let t = office.expenses.clone();
    let archive = area(&mut office.w, "Archive");
    let other = common::page(&mut office.w, &archive, "Ledger");
    let w = &mut office.w;
    let folder = Folder::new("reads");
    let path = folder.0.join("ledger.csv");
    std::fs::write(&path, "Date,Amount\n2026-10-24,3200\n").unwrap();
    let Some(Created::Source(source)) = w
        .add_source(&owner(), &archive, None, path.to_str().unwrap())
        .unwrap()
        .created
    else {
        panic!()
    };
    let Shown::Table(csv) = w.source_file(&source, "").unwrap().shown else {
        panic!()
    };
    let column = &csv.columns[1].id;
    let secret = table(w, &archive, "Secret");
    let amount = field(w, &secret, "Amount", FieldKind::Number);
    let payroll = row(w, &secret);
    set_cell(w, &secret, &payroll, &amount, Cell::Number(42.));
    let sum = format!("SUM({{{secret}.{amount}}})");
    let ledger = table(w, &office.area, "Ledger");
    let [inner, local] = [&ledger, &t].map(|table| {
        let id = field(w, table, "Inner", FieldKind::Formula);
        apply(w, formula(table, &id, sum.clone())).unwrap();
        id
    });
    row(w, &t);
    let link = field(w, &t, "Entry", FieldKind::Link);
    apply(
        w,
        Mutation::SetFieldLink {
            block: t.clone(),
            field: link.clone(),
            table: Some(ledger.clone()),
        },
    )
    .unwrap();
    let direct = chart(w, &page, ChartSource::Table(secret), ChartValue::Count);
    let nested = chart(
        w,
        &page,
        ChartSource::Table(ledger.clone()),
        ChartValue::Sum(inner.clone()),
    );
    let (calc, id) = calculation(w, &page);
    apply(
        w,
        Mutation::SetLine {
            page: page.clone(),
            block: calc.clone(),
            line: id.clone(),
            setup: line(sum.clone()),
        },
    )
    .unwrap();
    let (remote, remote_line) = calculation(w, &other);
    let probe = field(w, &t, "Remote", FieldKind::Formula);
    let cross_area = [
        set_chart(
            &page,
            &direct,
            ChartSource::Source(source.clone()),
            ChartValue::Count,
        ),
        set_chart(
            &page,
            &direct,
            ChartSource::Calculation {
                page: other.clone(),
                block: remote.clone(),
            },
            ChartValue::Count,
        ),
        formula(&t, &probe, format!("{{{other}.{remote}.{remote_line}}}")),
    ];
    office.assign(vec![office.local(EDIT)]);
    let actor = office.trusted("scribe");
    for mutation in &cross_area {
        assert_eq!(
            office.act(&actor, mutation.clone()).unwrap_err(),
            unreadable()
        );
    }
    let above = Mutation::AddLine {
        page: page.clone(),
        block: calc.clone(),
        after: Some(id.clone()),
        line: line("SUM(ABOVE)".into()),
    };
    assert_eq!(office.act(&actor, above).unwrap_err(), unreadable());
    let probes = [
        format!("{{{local}}}"),
        format!("SUM({{{ledger}.{inner}}})"),
        format!("SUM({{{t}.{link}}}.{{{inner}}})"),
        format!("SUM({{{link}}}.{{{inner}}})"),
        format!("SUM({{{source}.{column}}})"),
        format!("SUM({{{page}.{direct}}})"),
        format!("SUM({{{page}.{nested}}})"),
        format!("SUM({{{page}.{calc}.{id}}})"),
    ];
    for (index, text) in probes.iter().enumerate() {
        let name = format!("Probe {index}");
        let id = field(&mut office.w, &t, &name, FieldKind::Formula);
        let mutation = formula(&t, &id, text.clone());
        assert_eq!(
            office.act(&actor, mutation.clone()).unwrap_err(),
            unreadable(),
            "{text}"
        );
        office.edit(mutation).unwrap();
    }
    let w = &mut office.w;
    let [a, b] = ["Loop A", "Loop B"].map(|name| field(w, &t, name, FieldKind::Formula));
    apply(w, formula(&t, &a, format!("{{{b}}}"))).unwrap();
    apply(w, formula(&t, &b, format!("{{{a}}}+{sum}"))).unwrap();
    let (cycle, cycle_line) = calculation(w, &page);
    let graph = chart(
        w,
        &page,
        ChartSource::Calculation {
            page: page.clone(),
            block: cycle.clone(),
        },
        ChartValue::Count,
    );
    let series = format!("SUM({{{page}.{graph}}})");
    apply(
        w,
        Mutation::SetLine {
            page,
            block: cycle,
            line: cycle_line,
            setup: line(series.clone()),
        },
    )
    .unwrap();
    let public = field(w, &t, "Public", FieldKind::Formula);
    apply(w, formula(&t, &public, series)).unwrap();
    let mut rows = |args| w.cli(actor.clone(), "table rows", args).map(|(v, _)| v);
    let listed = rows(json!({"table":"Expenses"})).unwrap();
    let row = &listed["rows"][0];
    let hidden = row["hidden"].as_array().unwrap();
    for name in ["Loop A", "Loop B"] {
        assert!(hidden.contains(&json!(name)));
    }
    assert!(!hidden.contains(&json!("Public")));
    for (index, text) in probes.iter().enumerate() {
        let name = format!("Probe {index}");
        assert!(
            row["cells"][&name].is_null() && hidden.contains(&json!(name)),
            "{text}"
        );
        for args in [
            json!({"table":"Expenses","sort":[name]}),
            json!({"table":"Expenses","where":[format!("{name}=1")]}),
        ] {
            assert_eq!(rows(args).unwrap_err().code, "denied", "{text}");
        }
    }
    office.assign(vec![
        office.local(EDIT),
        Grant {
            target: Target::Area(archive),
            allows: READ,
        },
    ]);
    for mutation in cross_area {
        office.act(&actor, mutation).unwrap();
    }
}

#[test]
fn protection_keeps_only_selected_writers_and_roles_in_use_cannot_be_removed() {
    use Mutation::*;
    let mut office = Office::new();
    let setup = RoleSetup {
        name: "Expenses".into(),
        grants: vec![office.local(EDIT)],
        sensitive: vec![],
    };
    let Created::Role(role) = created(
        &mut office.w,
        CreateRole {
            setup: setup.clone(),
        },
    ) else {
        panic!()
    };
    let table = office.expenses.clone();
    let editor = Template::CanEdit.id();
    let remove = || RemoveRole { role: role.clone() };
    let assign = |role| SetAgentRole {
        agent: AgentProfileId::new("scribe"),
        role,
    };
    office.edit(assign(role.clone())).unwrap();
    assert_eq!(office.edit(remove()), Err(Error::NotAllowed));
    assert_eq!(
        office.edit(RemoveRole {
            role: editor.clone()
        }),
        Err(Error::NotAllowed)
    );
    assert_eq!(
        office.edit(SetRole {
            role: Template::CanManage.id(),
            setup: setup.clone()
        }),
        Err(Error::NotAllowed)
    );
    for allowed in [true, false] {
        let keep = if allowed { vec![role.clone()] } else { vec![] };
        office
            .edit(ProtectTable {
                table: table.clone(),
                roles: keep,
            })
            .unwrap();
        assert_eq!(office.w.allows(&editor, &table).unwrap(), READ);
        assert_eq!(
            office.w.allows(&role, &table).unwrap(),
            if allowed { EDIT } else { READ }
        );
    }
    office
        .edit(UnprotectTable {
            table: table.clone(),
        })
        .unwrap();
    assert_eq!(office.w.allows(&editor, &table).unwrap(), EDIT);
    office
        .edit(SetRole {
            role: role.clone(),
            setup: RoleSetup {
                grants: vec![],
                ..setup
            },
        })
        .unwrap();
    assert_eq!(office.w.allows(&role, &table).unwrap(), Allows::default());
    office.edit(assign(editor)).unwrap();
    office.edit(remove()).unwrap();
    assert_eq!(office.w.allows(&role, &table), Err(Error::NotFound));
}

#[test]
fn a_chart_groups_csv_dates_in_order_and_releases_the_source_when_repointed() {
    let (mut w, area, page) = private_page("Ledger");
    let folder = Folder::new("dated");
    let path = folder.0.join("ledger.csv");
    std::fs::write(
        &path,
        "Date,Amount\n2026-03-01,10\n2026-01-02,4\n2026-03-01,16\n",
    )
    .unwrap();
    let Some(Created::Source(source)) = w
        .add_source(&owner(), &area, None, path.to_str().unwrap())
        .unwrap()
        .created
    else {
        panic!()
    };
    let Shown::Table(csv) = w.source_file(&source, "").unwrap().shown else {
        panic!()
    };
    let input = ChartSource::Source(source.clone());
    let plot = chart(&mut w, &page, input.clone(), ChartValue::Count);
    let set = |value| Mutation::SetChart {
        page: page.clone(),
        block: plot.clone(),
        setup: ChartSetup {
            source: Some(input.clone()),
            group: Some(csv.columns[0].id.clone()),
            value,
            ..Default::default()
        },
    };
    assert_eq!(
        apply(&mut w, set(ChartValue::Sum(csv.columns[0].id.clone()))),
        Err(Error::WrongKind)
    );
    apply(&mut w, set(ChartValue::Average(csv.columns[1].id.clone()))).unwrap();
    assert_eq!(w.source_users(&source).unwrap()[0].block, plot);
    let read = w.chart(&page, &plot).unwrap().unwrap();
    assert_eq!(
        read.points
            .iter()
            .map(|p| (p.label.as_str(), p.value))
            .collect::<Vec<_>>(),
        [("2026-01-02", 4.), ("2026-03-01", 13.)]
    );
    apply(
        &mut w,
        Mutation::SetChart {
            page: page.clone(),
            block: plot.clone(),
            setup: ChartSetup::default(),
        },
    )
    .unwrap();
    assert!(w.chart(&page, &plot).unwrap().unwrap().points.is_empty());
    assert!(w.source_users(&source).unwrap().is_empty());
}
