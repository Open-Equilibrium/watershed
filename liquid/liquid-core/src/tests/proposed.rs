use serde_json::Value;

use super::damaged::scribe;
use super::{apply, created, new_page};
use crate::proposal::Staged;
use crate::{
    Actor, AgentProfileId, AutomationSetup, BlockId, Cell, Created, Error, FieldChange, FieldId,
    FieldKind, MemoryStore, Mutation, NumberFormat, Origin, Permission, PersonId, Place, Proposal,
    Request, RowChange, RowId, Step, TableChange, Trigger, Workspace,
};

struct Crew {
    workspace: Workspace<MemoryStore>,
    table: BlockId,
    title: FieldId,
    friends: FieldId,
    rows: Vec<RowId>,
}

impl Crew {
    fn new(names: &[&str]) -> Self {
        let mut workspace =
            Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
        let (area, _) = new_page(&mut workspace);
        let table = Mutation::CreateTable {
            id: None,
            area,
            name: "People".into(),
        };
        let Created::Table(table) = created(&mut workspace, table) else {
            panic!("a Table")
        };
        let title = workspace.database(&table).unwrap().unwrap().fields[0]
            .id
            .clone();
        let friends = Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: "Friends".into(),
            kind: FieldKind::Link,
        };
        let Created::Field(friends) = created(&mut workspace, friends) else {
            panic!("a field")
        };
        let link = Mutation::SetFieldLink {
            block: table.clone(),
            field: friends.clone(),
            table: Some(table.clone()),
        };
        apply(&mut workspace, link).unwrap();
        let mut crew = Self {
            workspace,
            table,
            title,
            friends,
            rows: Vec::new(),
        };
        for name in names {
            let added = crew.added(name);
            let Created::Row(row) = created(&mut crew.workspace, added) else {
                panic!("a row")
            };
            crew.rows.push(row);
        }
        crew
    }

    fn added(&self, name: &str) -> Mutation {
        Mutation::AddRow {
            block: self.table.clone(),
            place: Place::Last,
            cells: vec![(self.title.clone(), Cell::Text(name.into()))],
        }
    }

    fn named(&self, at: usize, name: &str) -> Staged {
        Staged::of(Mutation::SetCell {
            block: self.table.clone(),
            row: self.rows[at].clone(),
            field: self.title.clone(),
            value: Cell::Text(name.into()),
        })
    }

    fn befriended(&self, at: usize, friends: &[&RowId]) -> Staged {
        Staged::of(Mutation::SetCell {
            block: self.table.clone(),
            row: self.rows[at].clone(),
            field: self.friends.clone(),
            value: Cell::Links(friends.iter().copied().cloned().collect()),
        })
    }

    fn proposed(&mut self, steps: Vec<Staged>) -> Proposal {
        let agent = Actor::Agent {
            profile: AgentProfileId::new("scribe"),
            for_person: PersonId::new("benni"),
            host: "desk".into(),
            host_name: String::new(),
            thread: "t1".into(),
        };
        let run = Some((BlockId::stored(&"b".repeat(32)), "run".into()));
        self.workspace
            .propose_staged(agent, Origin::Cli, Permission::Owner, steps, run)
            .unwrap();
        self.workspace.proposals().unwrap().remove(0)
    }
}

#[test]
fn a_later_step_tells_what_it_loses_of_the_steps_before_it() {
    let mut crew = Crew::new(&["Mara", "Jonas"]);
    let made = RowId::new().unwrap();
    let added = Staged {
        mutation: crew.added("Ida"),
        made: Some(made.clone()),
    };
    let one = Staged::of(Mutation::SetFieldSeveral {
        block: crew.table.clone(),
        field: crew.friends.clone(),
        several: false,
        rest: None,
    });
    let both = crew.befriended(0, &[&crew.rows[1], &made]);
    let steps = vec![added, both, one];
    let proposal = crew.proposed(steps);
    let loss = crew.workspace.proposed_loss(&proposal).unwrap().unwrap();
    let field = &loss.fields[0];
    assert_eq!((loss.fields.len(), field.rows), (1, 1));
    let lost = &field.shown[0];
    assert_eq!(
        [&lost.title, &lost.from, &lost.to],
        ["Mara", "Jonas, Ida", "Jonas"]
    );
    let (_, index) = crew.workspace.table_index(&crew.table).unwrap();
    assert_eq!(index.row_ids(), crew.rows);
    let mut allow = |told| {
        let by = Permission::Owner;
        let owner = Actor::Person(PersonId::new("benni"));
        let allowed = crew.workspace.approve_told(&owner, &by, &proposal.id, told);
        allowed.map(drop)
    };
    assert_eq!(allow(None), Err(Error::Loses));
    assert_eq!(allow(Some(&loss.mark)), Ok(()));
}

#[test]
fn a_proposal_shows_links_with_the_names_of_before_and_after() {
    let mut crew = Crew::new(&["Mara", "Jonas"]);
    let friends = crew.befriended(0, &[&crew.rows[1]]).mutation;
    apply(&mut crew.workspace, friends).unwrap();
    let made = RowId::new().unwrap();
    let added = Staged {
        mutation: crew.added("Ida"),
        made: Some(made.clone()),
    };
    let steps = vec![
        added,
        crew.named(1, "Joe"),
        crew.befriended(0, &[&made]),
        crew.befriended(1, &[&crew.rows[1]]),
    ];
    let proposal = crew.proposed(steps);
    let changes = crew
        .workspace
        .proposed_changes(&proposal.id)
        .unwrap()
        .changes;
    let mut told: Vec<_> = changes
        .iter()
        .map(|change| (change.before.as_deref(), change.after.as_deref()))
        .collect();
    told.sort_unstable();
    assert_eq!(
        told,
        [
            (None, Some("Ida")),
            (Some("Jonas"), Some("Joe, Joe")),
            (Some("Mara, Jonas"), Some("Mara, Ida")),
        ]
    );

    let mut crew = Crew::new(&["Mara"]);
    let copy = Staged::of(Mutation::DuplicateTable {
        page: new_page(&mut crew.workspace).1,
        after: None,
        table: crew.table.clone(),
        name: "Partners".into(),
        tabs: Vec::new(),
        id: None,
    });
    let proposal = crew.proposed(vec![copy]);
    let proposed = crew.workspace.proposed_changes(&proposal.id).unwrap();
    let mut added = proposed
        .changes
        .iter()
        .map(|change| change.after.as_deref());
    assert!(added.any(|after| after == Some("Friends (Link: Partners)")));
}

#[test]
fn no_request_can_say_that_a_value_it_changes_was_only_read_again() {
    let person = Actor::Person(PersonId::new("benni"));
    for says_so in [false, true] {
        let mut crew = Crew::new(&["Mara"]);
        let (table, row) = (crew.table.clone(), crew.rows[0].clone());
        let code = FieldId::new().unwrap();
        let change = |added: bool, kind: FieldKind, value: Cell| Mutation::ChangeTables {
            tables: vec![TableChange {
                fields: vec![FieldChange {
                    field: code.clone(),
                    added,
                    name: "Code".into(),
                    kind,
                    several: false,
                    format: NumberFormat::default(),
                    link: None,
                    formula: String::new(),
                    found: true,
                }],
                rows: vec![RowChange::of(row.clone(), vec![(code.clone(), value)])],
                ..TableChange::of(table.clone())
            }],
        };
        let w = &mut crew.workspace;
        apply(w, change(true, FieldKind::Number, Cell::Number(12.))).unwrap();
        let setup = Box::new(AutomationSetup {
            name: "Tell".into(),
            trigger: Some(Trigger::FieldChanged(table.clone(), code.clone())),
            conditions: Vec::new(),
            steps: vec![
                Step::Notify {
                    message: "Changed".into(),
                }
                .into(),
            ],
            outside: false,
        });
        apply(w, Mutation::CreateAutomation { setup }).unwrap();
        let asked = |kind: FieldKind, value: Cell| -> Mutation {
            let mut asked = serde_json::to_value(change(false, kind, value)).unwrap();
            if says_so {
                asked["ChangeTables"]["tables"][0]["rows"][0]["kept"] = Value::Bool(true);
            }
            serde_json::from_value(asked).unwrap()
        };

        let actor = scribe(w);
        let proposed = w.apply(Request {
            actor,
            origin: Origin::Cli,
            mutation: asked(FieldKind::Text, Cell::Text("7".into())),
        });
        let Some(Created::Proposal(id)) = proposed.unwrap().created else {
            panic!("a Proposal")
        };
        let waiting = w.proposals().unwrap().remove(0);
        let loss = w.proposed_loss(&waiting).unwrap().unwrap();
        w.approve_told(&person, &Permission::Owner, &id, Some(&loss.mark))
            .unwrap();
        assert!(w.history(None, 1).unwrap()[0].quiet, "{says_so}");
        let (_, index) = w.table_index(&table).unwrap();
        assert_eq!(index.cell(&row, &code), Cell::Text("7".into()));
        assert!(!index.chosen_by_person(&row, &code), "{says_so}");

        let own = apply(w, asked(FieldKind::Number, Cell::Number(8.))).unwrap();
        assert_eq!(own.ran.len(), 1, "{says_so}");
    }
}
