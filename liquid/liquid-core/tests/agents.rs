#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, Applied, AreaId, BlockId, Capability, Cell, ChartKind,
    ChartSetup, ChartSource, ChartValue, Created, Error, FieldId, FieldKind, Grant, LIQUID_AI,
    LineId, LineSetup, LineStyle, Mutation, OTHER_AGENTS, Operation, Origin, PageId, Permission,
    PersonId, Place, Proposal, ProposalId, Purge, Request, RoleId, RoleSetup, Sensitive, Shown,
    SourceId, Target, Template,
};
use serde_json::{Value, json};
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
    workspace: Workspace,
    area: AreaId,
    page: PageId,
    expenses: BlockId,
}

impl Office {
    fn new() -> Self {
        let mut workspace = workspace();
        let area = area(&mut workspace, "Private");
        let page = page(&mut workspace, &area, "Budget");
        let Created::Table(expenses) = created(
            &mut workspace,
            Mutation::CreateTable {
                id: None,
                area: area.clone(),
                name: "Expenses".into(),
            },
        ) else {
            panic!("a Table")
        };
        Self {
            workspace,
            area,
            page,
            expenses,
        }
    }

    fn act(&mut self, actor: &Actor, mutation: Mutation) -> Result<Applied, Error> {
        self.workspace.apply(Request {
            actor: actor.clone(),
            origin: Origin::Ui,
            mutation,
        })
    }

    fn edit(&mut self, mutation: Mutation) -> Result<Applied, Error> {
        apply(&mut self.workspace, mutation)
    }

    fn proposed(&mut self, actor: &Actor, mutation: Mutation) -> ProposalId {
        match self.act(actor, mutation).unwrap().created {
            Some(Created::Proposal(proposal)) => proposal,
            other => panic!("a proposal, got {other:?}"),
        }
    }

    fn role(&mut self, name: &str, grants: Vec<Grant>, sensitive: &[Sensitive]) -> RoleId {
        let setup = RoleSetup {
            name: name.into(),
            grants,
            sensitive: sensitive.to_vec(),
        };
        match self.edit(Mutation::CreateRole { setup }).unwrap().created {
            Some(Created::Role(role)) => role,
            other => panic!("a Role, got {other:?}"),
        }
    }

    fn assign(&mut self, profile: &str, role: &RoleId) -> Result<Applied, Error> {
        self.edit(Mutation::SetAgentRole {
            agent: AgentProfileId::new(profile),
            role: role.clone(),
        })
    }

    fn page_entries(&mut self) -> Vec<liquid_core::PageEntry> {
        self.workspace.pages(&self.area).unwrap()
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
        self.workspace.proposals().unwrap()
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

    office
        .workspace
        .approve(&owner(), &Permission::Owner, &proposal)
        .unwrap();
    assert!(!office.has_page());
    assert!(office.proposals().is_empty());

    assert!(office.workspace.undo(&owner()).unwrap().is_some());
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
    assert_eq!(office.workspace.roles().unwrap().len(), 3);
    assert_eq!(
        office.workspace.agent_roles().unwrap(),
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
        .workspace
        .approve(&owner(), &Permission::Owner, &proposal)
        .unwrap_err();
    assert_eq!(
        refused,
        Error::Refused("The Page this change deletes no longer exists.".into())
    );
    assert_eq!(office.proposals().len(), 1);
}

#[test]
fn a_role_without_approve_cannot_approve_and_one_with_it_can() {
    let mut office = Office::new();
    let scribe = office.trusted("scribe");
    let page = office.page.clone();
    let proposal = office.proposed(&scribe, Mutation::DeletePage { page });
    let refused = office
        .workspace
        .approve(
            &owner(),
            &Permission::Role(Template::CanEdit.id()),
            &proposal,
        )
        .unwrap_err();
    assert!(matches!(
        refused,
        Error::Denied {
            capability: Capability::Approve,
            ..
        }
    ));
    assert!(office.has_page());
    assert_eq!(office.proposals().len(), 1);

    office
        .workspace
        .approve(
            &owner(),
            &Permission::Role(Template::CanManage.id()),
            &proposal,
        )
        .unwrap();
    assert!(!office.has_page());
}

#[test]
fn a_copy_or_placement_of_a_table_needs_read_on_it() {
    let mut office = Office::new();
    let archive = area(&mut office.workspace, "Archive");
    let secret = table(&mut office.workspace, &archive, "Secret");
    let area = office.area.clone();
    let page = office.page.clone();
    let editor = office.role(
        "Editor",
        vec![Grant {
            target: Target::Area(area.clone()),
            allows: EDIT,
        }],
        &Sensitive::ALL,
    );
    office.assign("scribe", &editor).unwrap();
    let scribe = office.trusted("scribe");
    let refused = office
        .act(
            &scribe,
            Mutation::DuplicateTable {
                id: None,
                page: page.clone(),
                after: None,
                table: secret.clone(),
                name: "Copy".into(),
                tabs: Vec::new(),
            },
        )
        .unwrap_err();
    assert_eq!(
        refused,
        Error::Denied {
            capability: Capability::Read,
            table: String::new(),
        }
    );
    let refused = office
        .act(
            &scribe,
            Mutation::AddTableView {
                page,
                after: None,
                table: secret,
                title: "Peek".into(),
                tabs: Vec::new(),
            },
        )
        .unwrap_err();
    assert!(matches!(
        refused,
        Error::Denied {
            capability: Capability::Read,
            ..
        }
    ));
    assert_eq!(office.proposals().len(), 0);
}

#[test]
fn purging_a_page_or_table_for_good_takes_its_proposals_and_their_history_with_it() {
    let mut office = Office::new();
    let area = office.area.clone();
    let suggester = office.role(
        "Suggester",
        vec![Grant {
            target: Target::Area(area),
            allows: SUGGEST,
        }],
        &Sensitive::ALL,
    );
    office.assign("scribe", &suggester).unwrap();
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
        .workspace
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
    office
        .workspace
        .purge(&owner(), &Purge::Page(page))
        .unwrap();
    let listed: Vec<ProposalId> = office.proposals().into_iter().map(|kept| kept.id).collect();
    assert_eq!(listed, [row]);

    office
        .edit(Mutation::DeleteTable {
            block: expenses.clone(),
        })
        .unwrap();
    office
        .workspace
        .purge(&owner(), &Purge::Table(expenses))
        .unwrap();
    assert!(office.proposals().is_empty());
    let history = office.workspace.history(None, 100).unwrap();
    assert!(
        history.iter().all(|action| !matches!(
            action.operation,
            Operation::Proposed { .. } | Operation::Denied { .. }
        )),
        "no purged proposal keeps its title in History"
    );
}

#[test]
fn a_chart_or_formula_reading_a_source_or_page_outside_the_agents_reads_is_refused() {
    let folder = Folder::new("derived-reads");
    let path = folder.0.join("ledger.csv");
    std::fs::write(&path, "Date,Amount\n2026-10-24,3200\n").unwrap();
    let mut office = Office::new();
    let archive = area(&mut office.workspace, "Archive");
    let Created::Source(source) = office
        .workspace
        .add_source(&owner(), &archive, None, path.to_str().unwrap())
        .unwrap()
        .created
        .unwrap()
    else {
        panic!("a Source")
    };
    let ledger = page(&mut office.workspace, &archive, "Ledger");
    let (calculation, _) = block(
        &mut office.workspace,
        Mutation::AddCalculationBlock {
            id: None,
            page: ledger.clone(),
            after: None,
        },
    );
    let line = office
        .workspace
        .calculation(&ledger, &calculation)
        .unwrap()
        .unwrap()
        .lines[0]
        .id
        .clone();
    let Created::Field(total) = created(
        &mut office.workspace,
        Mutation::AddField {
            block: office.expenses.clone(),
            place: Place::Last,
            name: "Ledger".into(),
            kind: FieldKind::Formula,
        },
    ) else {
        panic!("a Field")
    };
    let Created::Block { block: chart, .. } = office
        .edit(Mutation::AddChartBlock {
            id: None,
            page: office.page.clone(),
            after: None,
        })
        .unwrap()
        .created
        .unwrap()
    else {
        panic!("a Chart Block")
    };
    let (page, expenses) = (office.page.clone(), office.expenses.clone());
    let set_chart = |source: ChartSource| Mutation::SetChart {
        page: page.clone(),
        block: chart.clone(),
        setup: ChartSetup {
            kind: ChartKind::Bar,
            source: Some(source),
            group: None,
            value: ChartValue::Count,
        },
    };
    let from_calculation = ChartSource::Calculation {
        page: ledger.clone(),
        block: calculation.clone(),
    };
    let formula = Mutation::SetFieldFormula {
        block: expenses.clone(),
        field: total.clone(),
        formula: format!("{{{ledger}.{calculation}.{line}}}"),
    };
    let refused = Error::Denied {
        capability: Capability::Read,
        table: String::new(),
    };

    let editor = office.role(
        "Editor",
        vec![Grant {
            target: Target::Area(office.area.clone()),
            allows: EDIT,
        }],
        &Sensitive::ALL,
    );
    office.assign("scribe", &editor).unwrap();
    let scribe = office.trusted("scribe");
    assert_eq!(
        office
            .act(&scribe, set_chart(ChartSource::Source(source.clone())))
            .unwrap_err(),
        refused
    );
    assert_eq!(
        office
            .act(&scribe, set_chart(from_calculation.clone()))
            .unwrap_err(),
        refused
    );
    assert_eq!(office.act(&scribe, formula.clone()).unwrap_err(), refused);

    let reviewer = office.role(
        "Reviewer",
        vec![
            Grant {
                target: Target::Area(office.area.clone()),
                allows: EDIT,
            },
            Grant {
                target: Target::Area(archive),
                allows: READ,
            },
        ],
        &Sensitive::ALL,
    );
    office.assign("scribe", &reviewer).unwrap();
    office
        .act(&scribe, set_chart(ChartSource::Source(source)))
        .unwrap();
    office.act(&scribe, set_chart(from_calculation)).unwrap();
    office.act(&scribe, formula).unwrap();
}

struct Reading {
    office: Office,
    scribe: Actor,
    expenses: BlockId,
    secret: BlockId,
    secret_amount: FieldId,
    ledger: BlockId,
    ledger_inner: FieldId,
    entry: FieldId,
    spend_inner: FieldId,
    source: SourceId,
    source_amount: String,
    chart_secret: BlockId,
    chart_inner: BlockId,
    calc: BlockId,
    calc_line: LineId,
    _folder: Folder,
}

fn chart_on(office: &mut Office, page: &PageId, source: ChartSource, value: ChartValue) -> BlockId {
    let Created::Block { block, .. } = office
        .edit(Mutation::AddChartBlock {
            id: None,
            page: page.clone(),
            after: None,
        })
        .unwrap()
        .created
        .unwrap()
    else {
        panic!("a Chart Block")
    };
    office
        .edit(Mutation::SetChart {
            page: page.clone(),
            block: block.clone(),
            setup: ChartSetup {
                kind: ChartKind::Bar,
                source: Some(source),
                group: None,
                value,
            },
        })
        .unwrap();
    block
}

impl Reading {
    fn new() -> Self {
        let mut office = Office::new();
        let folder = Folder::new("reads");
        let work = area(&mut office.workspace, "Work");
        let secret = table(&mut office.workspace, &work, "Secret");
        let secret_amount = field(&mut office.workspace, &secret, "Amount", FieldKind::Number);
        let payroll = row(&mut office.workspace, &secret);
        set_cell(
            &mut office.workspace,
            &secret,
            &payroll,
            &secret_amount,
            Cell::Number(42.0),
        );
        let path = folder.0.join("ledger.csv");
        std::fs::write(&path, "Date,Amount\n2026-10-24,3200\n").unwrap();
        let Created::Source(source) = office
            .workspace
            .add_source(&owner(), &work, None, path.to_str().unwrap())
            .unwrap()
            .created
            .unwrap()
        else {
            panic!("a Source")
        };
        let Shown::Table(csv) = office.workspace.source_file(&source, "").unwrap().shown else {
            panic!("a table")
        };
        let source_amount = csv.columns[1].id.to_string();

        let area = office.area.clone();
        let ledger = table(&mut office.workspace, &area, "Ledger");
        let ledger_inner = field(&mut office.workspace, &ledger, "Inner", FieldKind::Formula);
        office
            .edit(Mutation::SetFieldFormula {
                block: ledger.clone(),
                field: ledger_inner.clone(),
                formula: format!("SUM({{{secret}.{secret_amount}}})"),
            })
            .unwrap();

        let expenses = office.expenses.clone();
        row(&mut office.workspace, &expenses);
        let entry = field(&mut office.workspace, &expenses, "Entry", FieldKind::Link);
        office
            .edit(Mutation::SetFieldLink {
                block: expenses.clone(),
                field: entry.clone(),
                table: Some(ledger.clone()),
            })
            .unwrap();
        let spend_inner = field(
            &mut office.workspace,
            &expenses,
            "Inner",
            FieldKind::Formula,
        );
        office
            .edit(Mutation::SetFieldFormula {
                block: expenses.clone(),
                field: spend_inner.clone(),
                formula: format!("SUM({{{secret}.{secret_amount}}})"),
            })
            .unwrap();

        let page = office.page.clone();
        let chart_secret = chart_on(
            &mut office,
            &page,
            ChartSource::Table(secret.clone()),
            ChartValue::Count,
        );
        let chart_inner = chart_on(
            &mut office,
            &page,
            ChartSource::Table(ledger.clone()),
            ChartValue::Sum(ledger_inner.clone()),
        );
        let (calc, _) = block(
            &mut office.workspace,
            Mutation::AddCalculationBlock {
                id: None,
                page: page.clone(),
                after: None,
            },
        );
        let calc_line = office
            .workspace
            .calculation(&page, &calc)
            .unwrap()
            .unwrap()
            .lines[0]
            .id
            .clone();
        office
            .edit(Mutation::SetLine {
                page: page.clone(),
                block: calc.clone(),
                line: calc_line.clone(),
                setup: LineSetup {
                    label: "Secret".into(),
                    formula: format!("SUM({{{secret}.{secret_amount}}})"),
                    style: LineStyle::Plain,
                },
            })
            .unwrap();

        let editor = office.role(
            "Editor",
            vec![Grant {
                target: Target::Area(area),
                allows: EDIT,
            }],
            &Sensitive::ALL,
        );
        office.assign("scribe", &editor).unwrap();
        let scribe = office.trusted("scribe");
        Self {
            office,
            scribe,
            expenses,
            secret,
            secret_amount,
            ledger,
            ledger_inner,
            entry,
            spend_inner,
            source,
            source_amount,
            chart_secret,
            chart_inner,
            calc,
            calc_line,
            _folder: folder,
        }
    }

    fn call(&mut self, command: &str, args: Value) -> Result<Value, liquid_channel::Failure> {
        let scribe = self.scribe.clone();
        self.office
            .workspace
            .cli(scribe, command, args)
            .map(|(value, _)| value)
    }

    fn probe(&mut self, name: &str, formula: &str) -> FieldId {
        let expenses = self.expenses.clone();
        let probe = field(
            &mut self.office.workspace,
            &expenses,
            name,
            FieldKind::Formula,
        );
        self.office
            .edit(Mutation::SetFieldFormula {
                block: expenses,
                field: probe.clone(),
                formula: formula.into(),
            })
            .unwrap();
        probe
    }
}

#[test]
fn a_non_owner_gets_no_value_built_from_a_table_it_cannot_read_by_any_reference_kind() {
    let mut reading = Reading::new();
    let page = reading.office.page.clone();
    let refused = Error::Denied {
        capability: Capability::Read,
        table: String::new(),
    };
    let kinds = [
        ("a same-row field", format!("{{{}}}", reading.spend_inner)),
        (
            "a column of another table's formula field",
            format!("SUM({{{}.{}}})", reading.ledger, reading.ledger_inner),
        ),
        (
            "a lookup through a link to a formula field",
            format!(
                "SUM({{{}.{}}}.{{{}}})",
                reading.expenses, reading.entry, reading.ledger_inner
            ),
        ),
        (
            "a same-row link lookup",
            format!("SUM({{{}}}.{{{}}})", reading.entry, reading.ledger_inner),
        ),
        (
            "a column of a Source",
            format!("SUM({{{}.{}}})", reading.source, reading.source_amount),
        ),
        (
            "a chart series of a table it cannot read",
            format!("SUM({{{page}.{}}})", reading.chart_secret),
        ),
        (
            "a chart series valued by a formula field",
            format!("SUM({{{page}.{}}})", reading.chart_inner),
        ),
        (
            "a calculation line",
            format!("SUM({{{page}.{}.{}}})", reading.calc, reading.calc_line),
        ),
    ];
    for (index, (kind, text)) in kinds.into_iter().enumerate() {
        let name = format!("Probe {index}");
        let expenses = reading.expenses.clone();
        let probe = field(
            &mut reading.office.workspace,
            &expenses,
            &name,
            FieldKind::Formula,
        );
        assert_eq!(
            reading
                .office
                .act(
                    &reading.scribe,
                    Mutation::SetFieldFormula {
                        block: expenses.clone(),
                        field: probe.clone(),
                        formula: text.clone(),
                    },
                )
                .unwrap_err(),
            refused,
            "{kind} is written"
        );
        reading
            .office
            .edit(Mutation::SetFieldFormula {
                block: expenses.clone(),
                field: probe.clone(),
                formula: text.clone(),
            })
            .unwrap();
        let listed = reading
            .call("table rows", json!({"table": "Expenses"}))
            .unwrap();
        assert!(
            listed["rows"][0]["cells"][name.as_str()].is_null(),
            "{kind}"
        );
        assert!(
            listed["rows"][0]["hidden"]
                .as_array()
                .unwrap()
                .contains(&json!(name)),
            "{kind}"
        );
        for args in [
            json!({"table": "Expenses", "sort": [name]}),
            json!({"table": "Expenses", "where": [format!("{name}=1")]}),
        ] {
            assert_eq!(
                reading.call("table rows", args).unwrap_err().code,
                "denied",
                "{kind} sorts or filters"
            );
        }
    }
    let above = Mutation::AddLine {
        page,
        block: reading.calc.clone(),
        after: Some(reading.calc_line.clone()),
        line: LineSetup {
            label: "Above".into(),
            formula: "SUM(ABOVE)".into(),
            style: LineStyle::Plain,
        },
    };
    assert_eq!(
        reading.office.act(&reading.scribe, above).unwrap_err(),
        refused,
        "a line summing the lines above"
    );
}

#[test]
fn a_cycle_of_reads_terminates_and_the_loop_still_hides_its_hidden_source() {
    let mut reading = Reading::new();
    let expenses = reading.expenses.clone();
    let first = field(
        &mut reading.office.workspace,
        &expenses,
        "Loop A",
        FieldKind::Formula,
    );
    let second = field(
        &mut reading.office.workspace,
        &expenses,
        "Loop B",
        FieldKind::Formula,
    );
    reading
        .office
        .edit(Mutation::SetFieldFormula {
            block: expenses.clone(),
            field: first.clone(),
            formula: format!("{{{second}}}"),
        })
        .unwrap();
    reading
        .office
        .edit(Mutation::SetFieldFormula {
            block: expenses.clone(),
            field: second.clone(),
            formula: format!(
                "{{{first}}}+SUM({{{}.{}}})",
                reading.secret, reading.secret_amount
            ),
        })
        .unwrap();
    let listed = reading
        .call("table rows", json!({"table": "Expenses"}))
        .unwrap();
    let hidden = listed["rows"][0]["hidden"].as_array().unwrap();
    assert!(hidden.contains(&json!("Loop A")), "{hidden:?}");
    assert!(hidden.contains(&json!("Loop B")), "{hidden:?}");

    let page = reading.office.page.clone();
    let (loop_calc, _) = block(
        &mut reading.office.workspace,
        Mutation::AddCalculationBlock {
            id: None,
            page: page.clone(),
            after: None,
        },
    );
    let loop_chart = chart_on(
        &mut reading.office,
        &page,
        ChartSource::Calculation {
            page: page.clone(),
            block: loop_calc.clone(),
        },
        ChartValue::Count,
    );
    let loop_line = reading
        .office
        .workspace
        .calculation(&page, &loop_calc)
        .unwrap()
        .unwrap()
        .lines[0]
        .id
        .clone();
    reading
        .office
        .edit(Mutation::SetLine {
            page: page.clone(),
            block: loop_calc,
            line: loop_line,
            setup: LineSetup {
                label: "Loop".into(),
                formula: format!("SUM({{{page}.{loop_chart}}})"),
                style: LineStyle::Plain,
            },
        })
        .unwrap();
    reading.probe("Loop probe", &format!("SUM({{{page}.{loop_chart}}})"));
    let listed = reading
        .call("table rows", json!({"table": "Expenses"}))
        .unwrap();
    assert!(
        !listed["rows"][0]["hidden"]
            .as_array()
            .unwrap()
            .contains(&json!("Loop probe"))
    );
}
