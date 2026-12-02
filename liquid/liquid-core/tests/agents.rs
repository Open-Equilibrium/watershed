#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, Applied, AreaId, BlockId, Capability, ChartKind, ChartSetup,
    ChartSource, ChartValue, Created, Error, FieldKind, Grant, LIQUID_AI, Mutation, OTHER_AGENTS,
    Operation, Origin, PageId, Permission, PersonId, Place, Proposal, ProposalId, Purge, Request,
    RoleId, RoleSetup, Sensitive, Target, Template,
};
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

    fn rows(&mut self) -> usize {
        self.workspace
            .rows(&self.expenses, &all())
            .unwrap()
            .rows
            .len()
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

    fn titles(&mut self) -> Vec<String> {
        self.page_entries()
            .into_iter()
            .map(|entry| entry.title)
            .collect()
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
fn denying_a_proposal_removes_it_and_history_records_who_denied_it() {
    let mut office = Office::new();
    let scribe = office.trusted("scribe");
    let page = office.page.clone();
    let proposal = office.proposed(&scribe, Mutation::DeletePage { page });
    office
        .workspace
        .deny(&owner(), &Permission::Owner, &proposal)
        .unwrap();
    assert!(office.has_page());
    assert!(office.proposals().is_empty());
    let denial = office.workspace.history(None, 1).unwrap().remove(0);
    assert!(matches!(denial.operation, Operation::Denied { .. }));
    assert_eq!(denial.actor, scribe);
    assert_eq!(denial.approver, Some(owner()));
}

#[test]
fn a_role_that_may_only_propose_turns_a_row_edit_into_a_proposal_and_a_reader_is_refused() {
    let mut office = Office::new();
    let expenses = office.expenses.clone();
    let suggester = office.role(
        "Suggester",
        vec![Grant {
            target: Target::Table(expenses.clone()),
            allows: SUGGEST,
        }],
        &Sensitive::ALL,
    );
    office.assign("scribe", &suggester).unwrap();
    let scribe = office.trusted("scribe");
    let add_row = || Mutation::AddRow {
        block: expenses.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    office.proposed(&scribe, add_row());
    assert_eq!(office.rows(), 0);

    let reader = office.role(
        "Reader",
        vec![Grant {
            target: Target::Table(expenses.clone()),
            allows: READ,
        }],
        &Sensitive::ALL,
    );
    office.assign("scribe", &reader).unwrap();
    let refused = office.act(&scribe, add_row()).unwrap_err();
    assert_eq!(
        refused,
        Error::Denied {
            capability: Capability::Apply,
            table: "Expenses".into(),
        }
    );
    assert_eq!(office.proposals().len(), 1);
}

#[test]
fn an_agent_never_exceeds_the_person_it_acts_for() {
    let mut office = Office::new();
    let stranger = Actor::Agent {
        profile: AgentProfileId::new("rogue"),
        for_person: PersonId::new("someone-else"),
        thread: "thread-rogue".into(),
    };
    office.assign("rogue", &Template::CanManage.id()).unwrap();
    let page = office.page.clone();
    let refused = office
        .act(
            &stranger,
            Mutation::RenamePage {
                page,
                title: "Hacked".into(),
            },
        )
        .unwrap_err();
    assert_eq!(refused, Error::NotAllowed);
    assert!(office.proposals().is_empty());
    assert_eq!(office.titles(), ["Budget"]);
}

#[test]
fn a_roles_sensitive_set_decides_which_deletions_wait_for_approval() {
    let mut office = Office::new();
    let area = office.area.clone();
    let editor = office.role(
        "Editor",
        vec![Grant {
            target: Target::Area(area.clone()),
            allows: EDIT,
        }],
        &[],
    );
    office.assign("scribe", &editor).unwrap();
    let neutral = office.role(
        "Neutral",
        vec![Grant {
            target: Target::Area(area.clone()),
            allows: EDIT,
        }],
        &[],
    );
    office
        .edit(Mutation::AllowAgentGrant {
            thread: "thread-scribe".into(),
            profile: AgentProfileId::new("scribe"),
            role: neutral,
            area: None,
            expires: None,
        })
        .unwrap();
    let scribe = agent("scribe");
    let spare = page(&mut office.workspace, &area, "Spare");
    let applied = office
        .act(&scribe, Mutation::DeletePage { page: spare })
        .unwrap();
    assert!(applied.created.is_none());
    assert_eq!(office.titles(), ["Budget"]);

    let kept = page(&mut office.workspace, &area, "Kept");
    office
        .edit(Mutation::SetRole {
            role: editor,
            setup: RoleSetup {
                name: "Editor".into(),
                grants: vec![Grant {
                    target: Target::Area(area.clone()),
                    allows: EDIT,
                }],
                sensitive: vec![Sensitive::Deletion],
            },
        })
        .unwrap();
    office.proposed(&scribe, Mutation::DeletePage { page: kept });
    assert_eq!(office.titles(), ["Budget", "Kept"]);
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
fn an_area_grant_does_not_reach_a_protected_page_but_a_grant_naming_it_does() {
    let mut office = Office::new();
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
    office
        .edit(Mutation::ProtectPage {
            page: page.clone(),
            roles: Vec::new(),
        })
        .unwrap();
    assert!(office.page_protected());
    let refused = office
        .act(
            &scribe,
            Mutation::RenamePage {
                page: page.clone(),
                title: "Plans".into(),
            },
        )
        .unwrap_err();
    assert_eq!(
        refused,
        Error::Denied {
            capability: Capability::Apply,
            table: "Budget".into(),
        }
    );

    office
        .edit(Mutation::SetRole {
            role: editor.clone(),
            setup: RoleSetup {
                name: "Editor".into(),
                grants: vec![
                    Grant {
                        target: Target::Area(area),
                        allows: EDIT,
                    },
                    Grant {
                        target: Target::Page(page.clone()),
                        allows: EDIT,
                    },
                ],
                sensitive: Sensitive::ALL.into(),
            },
        })
        .unwrap();
    office
        .act(
            &scribe,
            Mutation::RenamePage {
                page: page.clone(),
                title: "Plans".into(),
            },
        )
        .unwrap();
    assert_eq!(office.titles(), ["Plans"]);
    assert_eq!(office.workspace.allows_page(&editor, &page).unwrap(), EDIT);
}

#[test]
fn a_source_grant_is_read_only_and_a_protected_source_takes_its_rights_from_grants_naming_it() {
    let folder = Folder::new("source");
    let path = folder.0.join("bank-export.csv");
    std::fs::write(&path, "Date,Amount\n2026-10-24,3200\n").unwrap();
    let mut office = Office::new();
    let scribe = office.trusted("scribe");
    let area = office.area.clone();
    let Created::Source(source) = office
        .workspace
        .add_source(&owner(), &area, None, path.to_str().unwrap())
        .unwrap()
        .created
        .unwrap()
    else {
        panic!("a Source")
    };
    let writer = Mutation::CreateRole {
        setup: RoleSetup {
            name: "Writer".into(),
            grants: vec![Grant {
                target: Target::Source(source.clone()),
                allows: EDIT,
            }],
            sensitive: Sensitive::ALL.into(),
        },
    };
    assert_eq!(office.edit(writer).unwrap_err(), Error::WrongKind);

    let reader = office.role(
        "Source reader",
        vec![Grant {
            target: Target::Source(source.clone()),
            allows: READ,
        }],
        &Sensitive::ALL,
    );
    let editor = office.role(
        "Editor",
        vec![Grant {
            target: Target::Area(area),
            allows: EDIT,
        }],
        &Sensitive::ALL,
    );
    office.assign("scribe", &editor).unwrap();
    office
        .edit(Mutation::ProtectSource {
            source: source.clone(),
            roles: vec![reader.clone()],
        })
        .unwrap();
    let protected = office.workspace.sources(&office.area.clone()).unwrap();
    assert!(protected[0].protected);
    assert_eq!(
        office.workspace.allows_source(&reader, &source).unwrap(),
        READ
    );
    assert_eq!(
        office.workspace.allows_source(&editor, &source).unwrap(),
        READ,
        "reading follows the area, writing does not"
    );
    let refused = office
        .act(
            &scribe,
            Mutation::RenameSource {
                source,
                name: "Renamed".into(),
            },
        )
        .unwrap_err();
    assert!(matches!(
        refused,
        Error::Denied {
            capability: Capability::Apply,
            ..
        }
    ));
}

#[test]
fn a_kept_role_stays_editable_by_name_after_its_source_is_protected() {
    let folder = Folder::new("source-protect");
    let path = folder.0.join("bank-export.csv");
    std::fs::write(&path, "Date,Amount\n2026-10-24,3200\n").unwrap();
    let mut office = Office::new();
    let area = office.area.clone();
    let Created::Source(source) = office
        .workspace
        .add_source(&owner(), &area, None, path.to_str().unwrap())
        .unwrap()
        .created
        .unwrap()
    else {
        panic!("a Source")
    };
    let editor = office.role(
        "Editor",
        vec![Grant {
            target: Target::Area(area),
            allows: EDIT,
        }],
        &Sensitive::ALL,
    );
    office
        .edit(Mutation::ProtectSource {
            source,
            roles: vec![editor.clone()],
        })
        .unwrap();
    let mut setup = office
        .workspace
        .roles()
        .unwrap()
        .into_iter()
        .find(|role| role.id == editor)
        .unwrap()
        .setup;
    setup.name = "Renamed editor".into();
    office
        .edit(Mutation::SetRole {
            role: editor,
            setup,
        })
        .unwrap();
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
fn deciding_a_proposal_twice_says_it_was_already_decided() {
    let mut office = Office::new();
    let scribe = office.trusted("scribe");
    let page = office.page.clone();
    let proposal = office.proposed(&scribe, Mutation::DeletePage { page });
    office
        .workspace
        .deny(&owner(), &Permission::Owner, &proposal)
        .unwrap();
    let refused = office
        .workspace
        .approve(&owner(), &Permission::Owner, &proposal)
        .unwrap_err();
    assert_eq!(
        refused,
        Error::Refused("That proposal was already approved or denied.".into())
    );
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
fn a_role_assigned_to_an_agent_cannot_be_deleted_until_it_is_reassigned() {
    let mut office = Office::new();
    let helper = office.role("Helper", Vec::new(), &Sensitive::ALL);
    office.assign("scribe", &helper).unwrap();
    let refused = office
        .edit(Mutation::RemoveRole {
            role: helper.clone(),
        })
        .unwrap_err();
    assert_eq!(refused, Error::NotAllowed);
    office.assign("scribe", &Template::CanEdit.id()).unwrap();
    office.edit(Mutation::RemoveRole { role: helper }).unwrap();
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
fn an_agent_cannot_write_a_formula_or_chart_that_reads_a_table_it_cannot_read() {
    let mut office = Office::new();
    let archive = area(&mut office.workspace, "Archive");
    let secret = table(&mut office.workspace, &archive, "Secret");
    let Created::Field(amount) = created(
        &mut office.workspace,
        Mutation::AddField {
            block: secret.clone(),
            place: Place::Last,
            name: "Amount".into(),
            kind: FieldKind::Number,
        },
    ) else {
        panic!("a Field")
    };
    let (area, page, expenses) = (
        office.area.clone(),
        office.page.clone(),
        office.expenses.clone(),
    );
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
    let Created::Field(total) = office
        .edit(Mutation::AddField {
            block: expenses.clone(),
            place: Place::Last,
            name: "Total".into(),
            kind: FieldKind::Formula,
        })
        .unwrap()
        .created
        .unwrap()
    else {
        panic!("a Field")
    };
    let refused = Error::Denied {
        capability: Capability::Read,
        table: String::new(),
    };
    let formula = |text: String| Mutation::SetFieldFormula {
        block: expenses.clone(),
        field: total.clone(),
        formula: text,
    };
    assert_eq!(
        office
            .act(&scribe, formula(format!("SUM({{{}.{}}})", secret, amount)))
            .unwrap_err(),
        refused
    );

    let Created::Block { block: chart, .. } = office
        .edit(Mutation::AddChartBlock {
            page: page.clone(),
            after: None,
        })
        .unwrap()
        .created
        .unwrap()
    else {
        panic!("a Chart Block")
    };
    let setup = ChartSetup {
        kind: ChartKind::Bar,
        source: Some(ChartSource::Table(secret)),
        group: None,
        value: ChartValue::Count,
    };
    assert_eq!(
        office
            .act(
                &scribe,
                Mutation::SetChart {
                    page: page.clone(),
                    block: chart.clone(),
                    setup: setup.clone(),
                },
            )
            .unwrap_err(),
        refused
    );

    office
        .edit(Mutation::SetChart {
            page: page.clone(),
            block: chart.clone(),
            setup,
        })
        .unwrap();
    assert_eq!(
        office
            .act(&scribe, formula(format!("SUM({{{}.{}}})", page, chart)))
            .unwrap_err(),
        refused,
        "a formula that reads a Chart over the Table reads the Table"
    );
}

#[test]
fn deleting_a_page_or_source_drops_the_grants_naming_it_and_undo_restores_them() {
    let folder = Folder::new("grants");
    let path = folder.0.join("bank-export.csv");
    std::fs::write(&path, "Date,Amount\n2026-10-24,3200\n").unwrap();
    let mut office = Office::new();
    let (area, page) = (office.area.clone(), office.page.clone());
    let Created::Source(source) = office
        .workspace
        .add_source(&owner(), &area, None, path.to_str().unwrap())
        .unwrap()
        .created
        .unwrap()
    else {
        panic!("a Source")
    };
    let reader = office.role(
        "Reader",
        vec![
            Grant {
                target: Target::Page(page.clone()),
                allows: READ,
            },
            Grant {
                target: Target::Source(source.clone()),
                allows: READ,
            },
        ],
        &Sensitive::ALL,
    );
    let source_grant = source.clone();
    let grants = |office: &mut Office| -> Vec<Grant> {
        office
            .workspace
            .roles()
            .unwrap()
            .into_iter()
            .find(|kept| kept.id == reader)
            .unwrap()
            .setup
            .grants
    };
    office.edit(Mutation::RemoveSource { source }).unwrap();
    assert_eq!(
        grants(&mut office),
        [Grant {
            target: Target::Page(page.clone()),
            allows: READ,
        }]
    );
    office.workspace.undo(&owner()).unwrap();
    assert_eq!(grants(&mut office).len(), 2);

    office
        .edit(Mutation::DeletePage { page: page.clone() })
        .unwrap();
    assert_eq!(
        grants(&mut office),
        [Grant {
            target: Target::Source(source_grant),
            allows: READ,
        }]
    );
    office.workspace.undo(&owner()).unwrap();
    assert_eq!(grants(&mut office).len(), 2);
}

#[test]
fn the_built_in_agent_is_listed_with_the_role_it_acts_as() {
    let mut office = Office::new();
    let built_in = AgentProfileId::new(LIQUID_AI);
    assert_eq!(
        office.workspace.agent_roles().unwrap(),
        [
            (built_in.clone(), Template::CanEdit.id()),
            (AgentProfileId::new(OTHER_AGENTS), Template::CanEdit.id()),
        ]
    );
    office.assign(LIQUID_AI, &Template::CanView.id()).unwrap();
    assert_eq!(
        office.workspace.agent_roles().unwrap(),
        [
            (built_in, Template::CanView.id()),
            (AgentProfileId::new(OTHER_AGENTS), Template::CanEdit.id()),
        ]
    );
}

fn attached(workspace: &mut Workspace, file: &[u8]) -> liquid_core::Attachment {
    let mut upload = workspace.begin_upload(&owner(), file.len() as u64).unwrap();
    workspace.upload(&mut upload, file).unwrap();
    workspace.finish_upload(upload).unwrap()
}

#[test]
fn a_file_a_pending_proposal_needs_survives_cleanup_until_the_proposal_is_decided() {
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
    let file = attached(&mut office.workspace, b"receipt");
    let page = office.page.clone();
    let proposal = office.proposed(
        &scribe,
        Mutation::AddMediaBlock {
            page,
            after: None,
            name: "receipt.png".into(),
            media_type: "image/png".into(),
            attachment: file.id.clone(),
        },
    );
    office
        .workspace
        .forget_unused(vec![file.id.clone()])
        .unwrap();
    assert!(
        office
            .workspace
            .attachment_size(&file.id)
            .unwrap()
            .is_some()
    );
    office
        .workspace
        .deny(&owner(), &Permission::Owner, &proposal)
        .unwrap();
    office
        .workspace
        .forget_unused(vec![file.id.clone()])
        .unwrap();
    assert_eq!(office.workspace.attachment_size(&file.id).unwrap(), None);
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

#[test]
fn removing_a_field_or_an_option_is_a_sensitive_deletion_that_waits_for_approval() {
    let mut office = Office::new();
    let (area, expenses) = (office.area.clone(), office.expenses.clone());
    let status = field(
        &mut office.workspace,
        &expenses,
        "Status",
        FieldKind::Select,
    );
    let food = option(&mut office.workspace, &expenses, &status, "Food");
    let editor = office.role(
        "Editor",
        vec![Grant {
            target: Target::Area(area),
            allows: EDIT,
        }],
        &[Sensitive::Deletion],
    );
    office.assign("scribe", &editor).unwrap();
    let scribe = office.trusted("scribe");

    office.proposed(
        &scribe,
        Mutation::RemoveOption {
            block: expenses.clone(),
            field: status.clone(),
            option: food,
        },
    );
    office.proposed(
        &scribe,
        Mutation::RemoveField {
            block: expenses.clone(),
            field: status.clone(),
        },
    );
    let database = office.workspace.database(&expenses).unwrap().unwrap();
    let kept = database
        .fields
        .iter()
        .find(|known| known.id == status)
        .unwrap();
    assert_eq!(kept.options.len(), 1);
}
