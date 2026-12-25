#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, Applied, AreaId, AutomationSetup, AutomationStep, BlockId,
    Capability, Cell, ChartSetup, ChartSource, ChartValue, Created, Document, Error, FieldId,
    FieldKind, Filter, Grant, LIQUID_AI, LineSetup, LineStyle, Match, Mutation, OTHER_AGENTS,
    Operation, Origin, PAGE_LINK, PageId, Permission, Place, Proposal, ProposalId, Purge, Request,
    RoleSetup, SectionEdit, Sensitive, Shown, Step, Target, Template, TextMark, Trigger,
};
use serde_json::json;

struct Office {
    w: Workspace,
    area: AreaId,
    page: PageId,
    expenses: BlockId,
}

impl Office {
    fn new() -> Self {
        let (mut workspace, area, page) = private_page("Budget");
        let expenses = table_in_area(&mut workspace, &area, "Expenses");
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
        let role = role(&mut self.w, grants, Sensitive::ALL.into());
        set_agent_role(&mut self.w, role);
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
}

#[test]
fn an_agent_deleting_a_page_proposes_and_approval_deletes_it_and_undo_restores_it() {
    let mut office = Office::new();
    let scribe = scribe(&mut office.w, Template::CanManage);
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
    let scribe = scribe(&mut office.w, Template::CanManage);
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
    assert_eq!(office.w.roles().unwrap().len(), 5);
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
    let scribe = scribe(&mut office.w, Template::CanManage);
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
fn denied_edits_name_only_targets_inside_the_current_grant() {
    use Mutation::*;
    let mut office = Office::new();
    office
        .edit(RenameWorkspace {
            name: "Books".into(),
        })
        .unwrap();
    let actor = scribe(&mut office.w, Template::CanView);
    let other = area(&mut office.w, "Other");
    for (mutation, name) in [
        (RenameWorkspace { name: "New".into() }, "Books"),
        (
            RenameArea {
                area: office.area.clone(),
                name: "New".into(),
            },
            "Private",
        ),
        (
            RenamePage {
                page: office.page.clone(),
                title: "New".into(),
            },
            "Budget",
        ),
        (
            RenameDatabase {
                block: office.expenses.clone(),
                name: "New".into(),
            },
            "Expenses",
        ),
    ] {
        for (area, disclosed) in [(Some(other.clone()), ""), (None, name)] {
            allow_grant(&mut office.w, "t", Template::CanView, area, None);
            assert_eq!(
                office.act(&actor, mutation.clone()).unwrap_err(),
                Error::Denied {
                    capability: Capability::Apply,
                    table: disclosed.into()
                }
            );
        }
    }
    assert!(office.proposals().is_empty());
}

#[test]
fn copying_or_binding_requires_read_on_the_source() {
    use Mutation::*;
    let mut office = Office::new();
    let w = &mut office.w;
    let archive = area(w, "Archive");
    let source = page(w, &archive, "Records");
    let secret = table(w, &source, "Secret").0;
    let (_, from) = section(w, &source, None, "Confidential");
    let page = office.page.clone();
    let (_, view) = table(w, &page, "Public");
    w.set_app_runtime(liquid_core::AppRuntime {
        program: worker_program(),
        confinement: confinement(),
    });
    let (app, _) = create_app(
        w,
        &page,
        r#"import {app,connection} from "liquid:app";
        export default app({tables:{},connections:{records:connection()},queries:{},actions:{}});"#,
    );
    let copies = [
        DuplicateTable {
            id: None,
            page: page.clone(),
            after: None,
            table: secret.clone(),
            name: "Copy".into(),
            tabs: vec![],
        },
        AddTableView {
            page: page.clone(),
            after: None,
            table: secret.clone(),
            title: "Peek".into(),
            tabs: vec![],
        },
        SetViewTable {
            page: page.clone(),
            view,
            table: secret.clone(),
        },
        CopyBlock {
            page: page.clone(),
            after: None,
            source: source.clone(),
            view: from,
        },
        InsertTemplate {
            page: page.clone(),
            after: None,
            template: source.clone(),
        },
        CreatePageFrom {
            title: None,
            area: office.area.clone(),
            parent: None,
            template: source,
            id: None,
        },
        SetAppDraftConnection {
            page: page.clone(),
            block: app.clone(),
            alias: "records".into(),
            table: secret.clone(),
        },
    ];
    office.assign(vec![office.local(EDIT)]);
    let scribe = scribe(&mut office.w, Template::CanManage);
    let area = office.area.clone();
    let destination = |w: &mut Workspace| (w.views(&page, 0, usize::MAX), w.pages(&area));
    let before = destination(&mut office.w);
    for mutation in &copies {
        assert_eq!(
            office.act(&scribe, mutation.clone()).unwrap_err(),
            unreadable(),
            "{mutation:?}"
        );
    }
    assert_eq!(destination(&mut office.w), before);
    assert!(office.proposals().is_empty());
    office.assign(vec![
        office.local(EDIT),
        Grant {
            target: Target::Area(archive),
            allows: READ,
        },
    ]);
    for mutation in copies {
        office.act(&scribe, mutation).unwrap();
    }
    let bind = BindAppConnection {
        page: page.clone(),
        block: app.clone(),
        alias: "records".into(),
        table: secret,
    };
    assert_eq!(office.act(&scribe, bind).unwrap_err(), Error::NotAllowed);
    assert!(office.w.app(&page, &app).unwrap().connections.is_empty());
}

#[test]
fn purging_a_page_or_table_for_good_takes_its_proposals_and_their_history_with_it() {
    let mut office = Office::new();
    office.assign(vec![office.local(SUGGEST)]);
    let scribe = scribe(&mut office.w, Template::CanManage);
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

#[test]
fn purging_a_table_takes_proposals_that_refer_to_it_and_none_whose_words_only_look_so() {
    let mut office = Office::new();
    office.assign(vec![Grant {
        target: Target::Workspace,
        allows: SUGGEST,
    }]);
    let scribe = scribe(&mut office.w, Template::CanManage);
    let (page, kept) = (office.page.clone(), office.expenses.clone());
    let name = office.w.database(&kept).unwrap().unwrap().fields[0]
        .id
        .clone();
    let area = office.area.clone();
    let gone = common::table_in_area(&mut office.w, &area, "Old");
    let amount = field(&mut office.w, &gone, "Amount", FieldKind::Number);
    let (words, _) = section(&mut office.w, &page, None, "See there");
    let id = gone.to_string();
    let edited = |edit| Mutation::EditSection {
        page: page.clone(),
        block: words.clone(),
        edits: vec![edit],
    };
    let new_row = |block: &BlockId, text: &str| Mutation::AddRow {
        block: block.clone(),
        place: Place::Last,
        cells: vec![(name.clone(), Cell::Text(text.into()))],
    };
    let named = |name: &str, block: &BlockId| Mutation::CreateAutomation {
        setup: Box::new(AutomationSetup {
            name: name.into(),
            trigger: Some(Trigger::RowAdded(block.clone())),
            conditions: Vec::new(),
            steps: vec![
                Step::Notify {
                    message: id.clone(),
                }
                .into(),
            ],
            outside: false,
        }),
    };
    let words_only = [
        Mutation::RenamePage {
            page: page.clone(),
            title: id.clone(),
        },
        new_row(&kept, &id),
        named(&id, &kept),
        edited(SectionEdit::Insert {
            at: 1,
            text: format!("{{{id}.{amount}}} {PAGE_LINK}{id}"),
            marks: Vec::new(),
        }),
    ];
    let references = [
        named("Old", &gone),
        Mutation::AddTableView {
            page: page.clone(),
            after: None,
            table: gone.clone(),
            title: String::new(),
            tabs: Vec::new(),
        },
        edited(SectionEdit::Insert {
            at: 1,
            text: "1".into(),
            marks: vec![TextMark::Value {
                formula: format!("SUM({{{id}.{amount}}})"),
                shown: "1".into(),
                id: None,
            }],
        }),
    ];
    let adds = Mutation::CreateAutomation {
        setup: Box::new(AutomationSetup {
            name: "Copy".into(),
            trigger: Some(Trigger::RowAdded(kept.clone())),
            conditions: Vec::new(),
            steps: vec![AutomationStep {
                act: Step::AddRow {
                    table: gone.clone(),
                    cells: Vec::new(),
                },
                only_if: vec![Filter {
                    field: name.clone(),
                    matches: Match::NotEmpty,
                }],
            }],
            outside: false,
        }),
    };
    let unrelated = words_only.map(|step| office.proposed(&scribe, step));
    for step in references.into_iter().chain([adds]) {
        office.proposed(&scribe, step);
    }
    office
        .edit(Mutation::DeleteTable {
            block: gone.clone(),
        })
        .unwrap();
    office.w.purge(&owner(), &Purge::Table(gone)).unwrap();
    let listed: Vec<ProposalId> = office.proposals().into_iter().map(|kept| kept.id).collect();
    assert_eq!(listed, unrelated);
}

fn unreadable() -> Error {
    Error::Denied {
        capability: Capability::Read,
        table: String::new(),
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

#[test]
fn a_formula_is_refused_while_the_area_of_what_it_reads_cannot_be_read() {
    let (mut w, own, _) = private_page("Budget");
    let costs = table_in_area(&mut w, &own, "Costs");
    let total = field(&mut w, &costs, "Total", FieldKind::Formula);
    let archive = area(&mut w, "Archive");
    let folder = Folder::new("unread-formula");
    let path = folder.0.join("ledger.csv");
    std::fs::write(&path, "Date,Amount\n2026-10-24,3200\n").unwrap();
    let added = w.add_source(&owner(), &archive, None, path.to_str().unwrap());
    let Some(Created::Source(source)) = added.unwrap().created else {
        panic!("a Source")
    };
    let Shown::Table(csv) = w.source_file(&source, "").unwrap().shown else {
        panic!("a table")
    };
    allow_grant(&mut w, "t", Template::CanManage, Some(own), None);
    let profile = AgentProfileId::new("scribe");
    let agent = w.agent_actor("desk", "t", Some(&profile), &mut vec![]);
    let set = Request {
        actor: agent.unwrap(),
        origin: Origin::Cli,
        mutation: formula(
            &costs,
            &total,
            format!("SUM({{{source}.{}}})", csv.columns[1].id),
        ),
    };
    assert_eq!(w.apply(set.clone()), Err(unreadable()));
    let (mut w, _) = unread(w, &archive);
    assert!(matches!(w.apply(set), Err(Error::Document(_))));
}

#[test]
fn a_chart_on_a_page_that_is_gone_or_unreadable_tells_an_agent_nothing_of_its_table() {
    let fates = ["page deleted", "area deleted", "page unreadable"];
    for (fate, charted) in fates
        .iter()
        .flat_map(|fate| [(*fate, true), (*fate, false)])
    {
        let (mut w, own, budget) = private_page("Budget");
        let costs = table_in_area(&mut w, &own, "Costs");
        row(&mut w, &costs);
        let payroll = area(&mut w, "Payroll");
        let secret = table_in_area(&mut w, &payroll, "Salaries");
        let amount = field(&mut w, &secret, "Amount", FieldKind::Number);
        let paid = row(&mut w, &secret);
        set_cell(&mut w, &secret, &paid, &amount, Cell::Number(4711.5));
        let archive = area(&mut w, "Archive");
        let made = w.history(None, 1).unwrap()[0].id.clone();
        let plan = common::page(&mut w, &archive, "Plan");
        let salaries = ChartSource::Table(secret.clone());
        let drawn = chart(&mut w, &plan, salaries, ChartValue::Sum(amount.clone()));
        let (calc, first) = calculation(&mut w, &plan);
        let sum = Mutation::SetLine {
            page: plan.clone(),
            block: calc.clone(),
            line: first.clone(),
            setup: line(format!("SUM({{{secret}.{amount}}})")),
        };
        apply(&mut w, sum).unwrap();
        let text = match charted {
            true => format!("SUM({{{plan}.{drawn}}})"),
            false => format!("{{{plan}.{calc}.{first}}}"),
        };
        let paid = field(&mut w, &costs, "Paid", FieldKind::Formula);
        apply(&mut w, formula(&costs, &paid, text.clone())).unwrap();
        let new = field(&mut w, &costs, "New", FieldKind::Formula);
        let (sheet, total) = calculation(&mut w, &budget);
        allow_grant(&mut w, "t", Template::CanManage, Some(own), None);
        let profile = AgentProfileId::new("scribe");
        let agent = w.agent_actor("desk", "t", Some(&profile), &mut vec![]);
        let agent = agent.unwrap();
        match fate {
            "page deleted" => {
                let delete = Mutation::DeletePage { page: plan.clone() };
                apply(&mut w, delete).unwrap();
            }
            "area deleted" => {
                w.revert(&owner(), &[made]).unwrap();
            }
            _ => w = unread_document(w, &Document::Page(plan.clone())).0,
        }
        let unknown = fate == "page unreadable";
        let listed = w.cli(agent.clone(), "table rows", json!({"table": "Costs"}));
        match listed {
            Ok((listed, _)) => {
                assert!(!unknown && !listed.to_string().contains("4711.5"), "{fate}");
                assert_eq!(listed["hidden"], json!(["Paid"]), "{fate}");
            }
            Err(error) => assert!(unknown, "{fate}: {error:?}"),
        }
        let stored = [
            formula(&costs, &new, text.clone()),
            Mutation::SetLine {
                page: budget,
                block: sheet,
                line: total,
                setup: line(text),
            },
        ];
        for mutation in stored {
            let refused = w.apply(Request {
                actor: agent.clone(),
                origin: Origin::Cli,
                mutation,
            });
            match unknown {
                true => assert!(matches!(refused, Err(Error::Document(_))), "{refused:?}"),
                false => assert_eq!(refused, Err(unreadable()), "{fate}"),
            }
        }
    }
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
    let secret = table_in_area(w, &archive, "Secret");
    let amount = field(w, &secret, "Amount", FieldKind::Number);
    let payroll = row(w, &secret);
    set_cell(w, &secret, &payroll, &amount, Cell::Number(42.));
    let sum = format!("SUM({{{secret}.{amount}}})");
    let ledger = table_in_area(w, &office.area, "Ledger");
    let [inner, local] = [&ledger, &t].map(|table| {
        let id = field(w, table, "Inner", FieldKind::Formula);
        apply(w, formula(table, &id, sum.clone())).unwrap();
        id
    });
    let expense = row(w, &t);
    let receipts = field(w, &t, "Receipts", FieldKind::File);
    let mut upload = w.begin_upload(&owner(), 3).unwrap();
    w.upload(&mut upload, b"123").unwrap();
    let receipt = liquid_core::Media {
        name: "tax.txt".into(),
        media_type: "text/plain".into(),
        attachment: w.finish_upload(upload).unwrap().id,
        size: 3,
    };
    set_cell(w, &t, &expense, &receipts, Cell::Files(vec![receipt]));
    let related = field(w, &t, "Payroll", FieldKind::Link);
    apply(
        w,
        Mutation::SetFieldLink {
            block: t.clone(),
            field: related.clone(),
            table: Some(secret.clone()),
        },
    )
    .unwrap();
    set_cell(
        w,
        &t,
        &expense,
        &related,
        Cell::Links(vec![payroll.clone()]),
    );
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
        Mutation::SetChart {
            page: page.clone(),
            block: direct.clone(),
            setup: ChartSetup {
                source: Some(ChartSource::Table(t.clone())),
                filters: vec![Filter {
                    field: related.clone(),
                    matches: Match::NotEmpty,
                }],
                ..Default::default()
            },
        },
    ];
    office.assign(vec![office.local(EDIT)]);
    let actor = scribe(&mut office.w, Template::CanManage);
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
    let (full, _) = w
        .cli(owner(), "table rows", json!({"table":"Expenses"}))
        .unwrap();
    assert_eq!(
        full["rows"][0]["cells"]["Payroll"],
        json!([{"id": payroll.to_string(), "name": ""}])
    );
    assert_eq!(full["rows"][0]["cells"]["Inner"], json!(42.0));
    let mut rows = |args| w.cli(actor.clone(), "table rows", args).map(|(v, _)| v);
    let listed = rows(json!({"table":"Expenses"})).unwrap();
    let row = &listed["rows"][0];
    assert_eq!(row["cells"]["Receipts"], json!(["tax.txt"]));
    let hidden = listed["hidden"].as_array().unwrap();
    for name in ["Loop A", "Loop B", "Payroll", "Inner"] {
        assert_eq!(row["cells"].get(name), None);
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
            json!({"table":"Expenses","field":[name]}),
            json!({"table":"Expenses","total":[format!("{name}:sum")]}),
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
    let role = role(&mut office.w, setup.grants.clone(), vec![]);
    let table = office.expenses.clone();
    let editor = Template::CanEdit.id();
    let remove = || RemoveRole { role: role.clone() };
    set_agent_role(&mut office.w, role.clone());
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
    assert_eq!(
        office.w.allows(&editor, &table).unwrap(),
        Allows {
            comment: true,
            ..EDIT
        }
    );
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
    set_agent_role(&mut office.w, editor);
    office.edit(remove()).unwrap();
    assert_eq!(office.w.allows(&role, &table), Err(Error::NotFound));
}

#[test]
fn a_row_page_follows_the_access_to_its_table() {
    let (mut w, area, page) = private_page("Ticket board");
    let tickets = table(&mut w, &page, "Tickets").0;
    let bug = row(&mut w, &tickets);
    let own = w.row_page(&tickets, &bug).unwrap();
    section(&mut w, &own, None, "Steps");
    let on_table = |allows| Grant {
        target: Target::Table(tickets.clone()),
        allows,
    };
    let write = Mutation::AddSection {
        id: None,
        page: own.clone(),
        after: None,
        text: "From the agent".into(),
    };
    let role = role(&mut w, vec![on_table(READ)], Sensitive::ALL.into());
    let refused = apply(
        &mut w,
        Mutation::CreateRole {
            setup: RoleSetup {
                name: "Row".into(),
                grants: vec![Grant {
                    target: Target::Page(own.clone()),
                    allows: EDIT,
                }],
                sensitive: Vec::new(),
            },
        },
    );
    assert!(matches!(refused, Err(Error::Refused(_))), "{refused:?}");
    allow_role(&mut w, role.clone());
    let scribe = w
        .agent_actor(
            "desk",
            "t",
            Some(&AgentProfileId::new("scribe")),
            &mut vec![],
        )
        .unwrap();
    let read =
        |w: &mut Workspace, page: &str| w.cli(scribe.clone(), "page read", json!({ "page": page }));
    let rows = w
        .cli(scribe.clone(), "table rows", json!({"table": "Tickets"}))
        .unwrap()
        .0;
    assert_eq!(rows["rows"][0]["page"], own.to_string());
    for name in [own.to_string(), bug.to_string()] {
        let answer = read(&mut w, &name).unwrap().0;
        assert_eq!(answer["page"], own.to_string());
        assert!(answer["markdown"].as_str().unwrap().contains("Steps"));
    }
    let shown = Mutation::AddTableView {
        page: own.clone(),
        after: None,
        table: tickets.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    apply(&mut w, shown).unwrap();
    let described = w.cli(scribe.clone(), "table read", json!({"table": "Tickets"}));
    let views = described.unwrap().0["views"].clone();
    assert_eq!(views.as_array().unwrap().len(), 1, "{views}");
    assert_eq!(views[0]["page"], own.to_string());
    let as_scribe = |w: &mut Workspace| {
        w.apply(Request {
            actor: scribe.clone(),
            origin: Origin::Cli,
            mutation: write.clone(),
        })
    };
    assert!(matches!(
        as_scribe(&mut w),
        Err(Error::Denied { capability: Capability::Apply, table }) if table == "Tickets"
    ));
    let set = |w: &mut Workspace, grants| {
        let setup = RoleSetup {
            name: "Narrow".into(),
            grants,
            sensitive: Vec::new(),
        };
        let role = role.clone();
        apply(w, Mutation::SetRole { role, setup }).unwrap();
    };
    set(&mut w, vec![on_table(EDIT)]);
    as_scribe(&mut w).unwrap();
    let pending = w.to_review().unwrap();
    assert_eq!(pending[0].pages, std::slice::from_ref(&own));
    assert_eq!(pending[0].tables, std::slice::from_ref(&tickets));
    assert_eq!(w.review_marks(&own).unwrap().blocks.len(), 1);
    let on_area = Grant {
        target: Target::Area(area),
        allows: EDIT,
    };
    set(&mut w, vec![on_area]);
    as_scribe(&mut w).unwrap();
    let protect = Mutation::ProtectTable {
        table: tickets,
        roles: Vec::new(),
    };
    apply(&mut w, protect).unwrap();
    assert!(matches!(as_scribe(&mut w), Err(Error::Denied { .. })));
    set(&mut w, Vec::new());
    for name in [own.to_string(), bug.to_string()] {
        assert_eq!(read(&mut w, &name).unwrap_err().code, "not_found");
    }
}

fn mutations_that_take_a_page() -> Vec<String> {
    let unknown = serde_json::from_value::<Mutation>(json!({ "": {} })).unwrap_err();
    unknown
        .to_string()
        .split('`')
        .skip(3)
        .step_by(2)
        .filter(|name| {
            let given = json!({ *name: { "page": 0 } });
            serde_json::from_value::<Mutation>(given)
                .is_err_and(|error| error.to_string().contains("invalid type: integer"))
        })
        .map(Into::into)
        .collect()
}

#[test]
fn every_change_of_a_row_page_needs_the_rights_of_its_table() {
    let (mut w, area, page) = app_workspace();
    let tickets = table(&mut w, &page, "Tickets").0;
    let bug = row(&mut w, &tickets);
    let own = w.row_page(&tickets, &bug).unwrap();
    let (block, view) = section(&mut w, &own, None, "Steps");
    let source = "import {app} from \"liquid:app\"; export default app({queries:{},actions:{}});";
    let (app, _) = create_app(&mut w, &own, source);
    let other = table_in_area(&mut w, &area, "Other");
    let on_area = Grant {
        target: Target::Area(area),
        allows: EDIT,
    };
    let role = role(&mut w, vec![on_area], Vec::new());
    allow_role(&mut w, role);
    let profile = AgentProfileId::new("scribe");
    let scribe = w
        .agent_actor("desk", "t", Some(&profile), &mut vec![])
        .unwrap();
    let any = other.to_string();
    let mut given = json!({
        "page": own, "parent": null, "place": "Last", "after": null, "view": view, "first": view,
        "last": view, "tab": any, "group": null, "unit": "Day", "week": true, "cards": null,
        "date": null, "field": any, "total": null, "folded": [], "layout": "Table", "tile": null,
        "tabs": [], "table": other, "source": page, "template": page, "title": "T", "name": "N",
        "icon": "bug", "text": "text", "at": 0, "delete": 0, "insert": "x", "edits": [],
        "read": any, "passages": [], "fields": [],
        "comment": other, "resolved": true,
    });
    let more = json!({
        "language": "rust", "media_type": "image/png", "attachment": "0".repeat(64), "height": 200,
        "conversation": {"environment": "e", "thread": "t", "title": "T"}, "roles": [],
        "line": {"label": "L", "formula": "1", "style": "Plain"}, "style": "Clean", "add": [],
        "change": [], "remove": [], "entry": "app.ts", "files": {"app.ts": source},
        "path": "notes.ts", "summary": "S", "number": 1, "alias": "a", "app": app, "skill": page,
        "asset": {
            "attachment": "0".repeat(64), "size": 1, "facts": {"picture": {"width": 1, "height": 1}},
        },
        "with": {"tables": [{"part": other, "rows": true}]},
    });
    let setup = json!({
        "kind": "Bar", "source": null, "group": null, "value": "Count", "label": "L",
        "formula": "1", "style": "Plain", "name": "T", "layout": "Table", "group_unit": "Day",
        "date": null, "cards": null, "sorts": [], "filters": [], "folded": [],
    });
    let fields = given.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    fields.insert("setup".into(), setup);
    let joined = json!({
        "tables": [other], "column": any, "option": any, "value": null, "values": [any],
        "shown": true, "hidden": true, "kind": "Text", "row": bug,
    });
    fields.extend(joined.as_object().unwrap().clone());
    let mut changes = Vec::new();
    for name in mutations_that_take_a_page() {
        let mut given = given.clone();
        given["block"] = json!(if name.contains("App") { &app } else { &block });
        if name.ends_with("Line") && name != "AddLine" {
            given["line"] = json!(any);
        }
        if ["SetTabLimit", "SetTabHidden"].contains(&name.as_str()) {
            given["value"] = json!("Empty");
        }
        if name == "EditPage" {
            given["hidden"] = json!([]);
        }
        if name == "PasteTable" {
            given["change"] = json!({"table": BlockId::new().unwrap()});
        }
        if name == "DuplicatePage" {
            given["template"] = json!(false);
        }
        let mutation = serde_json::from_value(json!({ &name: given }));
        changes.push(mutation.unwrap_or_else(|error| panic!("{name}: {error}")));
    }
    assert!(changes.len() > 60, "{}", changes.len());
    let attempt = |w: &mut Workspace, mutation: &Mutation| {
        w.apply(Request {
            actor: scribe.clone(),
            origin: Origin::Cli,
            mutation: mutation.clone(),
        })
    };
    let protect = Mutation::ProtectTable {
        table: tickets.clone(),
        roles: Vec::new(),
    };
    apply(&mut w, protect).unwrap();
    let before = w.views(&own, 0, usize::MAX).unwrap();
    let recorded = w.history(None, 1000).unwrap();
    for change in &changes {
        let refused = attempt(&mut w, change);
        assert!(
            matches!(
                refused,
                Err(Error::Denied { .. } | Error::App(_) | Error::NotAllowed)
            ),
            "{change:?}: {refused:?}"
        );
    }
    assert_eq!(w.views(&own, 0, usize::MAX).unwrap(), before);
    assert_eq!(w.history(None, 1000).unwrap(), recorded);
    let new = json!({"page": own, "name": "Habits"});
    let refused = w.cli(scribe.clone(), "app new", new.clone()).unwrap_err();
    assert_eq!(refused.code, "app");
    apply(&mut w, Mutation::UnprotectTable { table: tickets }).unwrap();
    w.cli(scribe.clone(), "app new", new).unwrap();
    let protect = Mutation::ProtectPage {
        page: page.clone(),
        roles: Vec::new(),
    };
    apply(&mut w, protect).unwrap();
    let on_page = json!({"page": page, "name": "Habits"});
    let refused = w.cli(scribe, "app new", on_page).unwrap_err();
    assert_eq!(refused.code, "app");
}

#[test]
fn a_chart_is_read_whole_or_not_at_all() {
    let mut office = Office::new();
    let (page, expenses) = (office.page.clone(), office.expenses.clone());
    let archive = area(&mut office.w, "Archive");
    let w = &mut office.w;
    let secret = table_in_area(w, &archive, "Secret");
    let cost = field(w, &expenses, "Cost", FieldKind::Number);
    let payroll = field(w, &expenses, "Payroll", FieldKind::Link);
    let link = Mutation::SetFieldLink {
        block: expenses.clone(),
        field: payroll.clone(),
        table: Some(secret.clone()),
    };
    apply(w, link).unwrap();
    let expense = row(w, &expenses);
    set_cell(w, &expenses, &expense, &cost, Cell::Number(42.0));
    let hidden = row(w, &secret);
    set_cell(w, &expenses, &expense, &payroll, Cell::Links(vec![hidden]));
    let total = ChartSetup {
        source: Some(ChartSource::Table(expenses)),
        value: ChartValue::Sum(cost),
        ..Default::default()
    };
    let paid = vec![Filter {
        field: payroll,
        matches: Match::NotEmpty,
    }];
    let over_time = ChartSetup {
        over_time: true,
        ..total.clone()
    };
    let setups = [
        (total.clone(), true),
        (over_time.clone(), true),
        (
            ChartSetup {
                filters: paid.clone(),
                ..total
            },
            false,
        ),
        (
            ChartSetup {
                filters: paid,
                ..over_time
            },
            false,
        ),
        (
            ChartSetup {
                source: Some(ChartSource::Table(secret)),
                over_time: true,
                ..Default::default()
            },
            true,
        ),
    ];
    let setups = setups.map(|(setup, open)| {
        let block = chart_block(w, &page);
        let set = Mutation::SetChart {
            page: page.clone(),
            block: block.clone(),
            setup,
        };
        apply(w, set).unwrap();
        (
            json!({"page": page.to_string(), "chart": block.to_string()}),
            open,
        )
    });
    office.assign(vec![office.local(READ)]);
    let actor = scribe(&mut office.w, Template::CanView);
    let read = |w: &mut Workspace, actor: &Actor, asked: &serde_json::Value| {
        w.cli(actor.clone(), "chart read", asked.clone())
            .map(|(answer, _)| answer)
    };
    for (at, (asked, open)) in setups.iter().enumerate() {
        let mut full = read(&mut office.w, &owner(), asked).unwrap();
        assert_eq!(full["points"].as_array().unwrap().len(), 1, "{full}");
        if at == setups.len() - 1 {
            full = json!({
                "id": asked["chart"], "title": "", "page": asked["page"], "kind": "bar",
                "source": null, "points": [], "over_time": true,
                "problem": "The Table this Chart shows was deleted.",
            });
        }
        match read(&mut office.w, &actor, asked) {
            Ok(answer) => assert!(*open && answer == full, "{answer}"),
            Err(failure) => {
                assert!(!open, "{asked}");
                assert_eq!(failure.code, "denied");
                assert_eq!(
                    failure.error,
                    "The agent's Role does not allow Read on that item."
                );
            }
        }
    }
}
