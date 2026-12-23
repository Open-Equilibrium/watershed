use liquid_channel::{HITS_PER_ROUND, MAX_SEARCHED_HITS};
use serde_json::{Value, json};

use super::{Flaky, add_text, apply, created, new_page};
use crate::{
    Actor, AgentProfileId, Allows, BlockId, Cell, Created, Document, Grant, Mutation, PageId,
    PageSearch, PersonId, Place, RoleId, RoleSetup, Target, Workspace,
};

struct Shop {
    w: Workspace<Flaky>,
    shown: BlockId,
    shown_page: PageId,
    hidden: BlockId,
    hidden_page: PageId,
    role: RoleId,
    actor: Actor,
}

impl Shop {
    fn new() -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (area, _) = new_page(&mut w);
        let [(shown, shown_page), (hidden, hidden_page)] = ["Open", "Secret"].map(|name| {
            let table = Mutation::CreateTable {
                area: area.clone(),
                name: name.into(),
                id: None,
            };
            let Created::Table(table) = created(&mut w, table) else {
                panic!("a Table")
            };
            let title = w.database(&table).unwrap().unwrap().fields[0].id.clone();
            let row = Mutation::AddRow {
                block: table.clone(),
                place: Place::Last,
                cells: vec![(title, Cell::Text(format!("{name} row")))],
            };
            let Created::Row(row) = created(&mut w, row) else {
                panic!("a Row")
            };
            let page = w.row_page(&table, &row).unwrap();
            add_text(&mut w, &page, None, "The budget of the year.");
            (table, page)
        });
        let read = Grant {
            target: Target::Table(shown.clone()),
            allows: Allows {
                read: true,
                ..Allows::default()
            },
        };
        let setup = RoleSetup {
            name: "Narrow".into(),
            grants: vec![read],
            sensitive: Vec::new(),
        };
        let Created::Role(role) = created(&mut w, Mutation::CreateRole { setup }) else {
            panic!("a Role")
        };
        let profile = AgentProfileId::new("scribe");
        let set = Mutation::SetAgentRole {
            agent: profile.clone(),
            role: role.clone(),
        };
        apply(&mut w, set).unwrap();
        let allow = Mutation::AllowAgentGrant {
            host: "desk".into(),
            thread: "t".into(),
            profile: profile.clone(),
            role: role.clone(),
            area: None,
            expires: None,
        };
        apply(&mut w, allow).unwrap();
        let actor = w
            .agent_actor("desk", "t", Some(&profile), &mut Vec::new())
            .unwrap();
        Self {
            w,
            shown,
            shown_page,
            hidden,
            hidden_page,
            role,
            actor,
        }
    }

    fn reopened(self, change: impl FnOnce(&mut Flaky)) -> Self {
        let mut store = self.w.into_store();
        change(&mut store);
        Self {
            w: Workspace::open(store).unwrap(),
            ..self
        }
    }

    fn crowded(self, many: usize, table: fn(&Self) -> &BlockId) -> Self {
        let crowd = Some((many, table(&self).clone()));
        self.reopened(|store| store.crowd = crowd)
    }

    fn more_rows(&mut self) {
        for _ in 0..3 {
            let row = Mutation::AddRow {
                block: self.shown.clone(),
                place: Place::Last,
                cells: Vec::new(),
            };
            let Created::Row(row) = created(&mut self.w, row) else {
                panic!("a Row")
            };
            let page = self.w.row_page(&self.shown, &row).unwrap();
            add_text(&mut self.w, &page, None, "Another budget.");
        }
    }

    fn begun(&mut self, args: Value) -> PageSearch {
        self.w.page_search(&self.actor, &args).unwrap().unwrap()
    }

    fn found(&mut self, args: Value) -> Value {
        self.w.cli(self.actor.clone(), "pages", args).unwrap().0
    }
}

#[test]
fn a_search_never_loads_a_row_page_or_table_the_agent_may_not_read() {
    let mut shop = Shop::new();
    for hidden in [
        Document::Page(shop.hidden_page.clone()),
        Document::Table(shop.hidden.clone()),
    ] {
        shop = shop.reopened(|store| store.unreadable = Some(hidden));
        let found = shop.found(json!({"search": "budget"}));
        assert_eq!(found["pages"].as_array().unwrap().len(), 1);
        assert_eq!(found["pages"][0]["id"], shop.shown_page.as_str());
        assert_eq!(found["pages"][0]["table"], shop.shown.as_str());
        assert_eq!(found["pages"][0]["title"], "Open row");
        assert_eq!(found.get("cursor"), None);
        assert_eq!(found.get("complete"), None);
    }
}

#[test]
fn a_search_works_in_rounds_and_ends_when_the_grant_does() {
    let mut shop = Shop::new().crowded(2 * HITS_PER_ROUND, |shop| &shop.shown);
    let mut search = shop.begun(json!({"search": "budget"}));
    let mut rounds = 1;
    let found = loop {
        if let Some(found) = shop.w.search_on(&mut search).unwrap() {
            break found;
        }
        rounds += 1;
    };
    assert_eq!(found["pages"][0]["id"], shop.shown_page.as_str());
    assert!(rounds > 2, "{rounds}");

    let mut search = shop.begun(json!({"search": "budget"}));
    assert_eq!(shop.w.search_on(&mut search).unwrap(), None);
    let end = Mutation::RevokeAgentGrant {
        host: "desk".into(),
        thread: "t".into(),
    };
    apply(&mut shop.w, end).unwrap();
    assert_eq!(shop.w.search_on(&mut search).unwrap_err().code, "no_grant");
}

#[test]
fn a_search_stops_at_its_bound_and_says_that_it_is_not_complete() {
    let mut shop = Shop::new().crowded(MAX_SEARCHED_HITS, |shop| &shop.shown);
    let found = shop.found(json!({"search": "budget"}));
    assert_eq!(found, json!({"pages": [], "complete": false}));

    let at = MAX_SEARCHED_HITS.to_string();
    let args = json!({"search": "budget", "cursor": at});
    let refused = shop.w.page_search(&shop.actor, &args);
    assert_eq!(refused.err().unwrap().code, "usage");
}

#[test]
fn matches_the_agent_may_not_read_leave_every_answer_as_it_is() {
    let mut shop = Shop::new();
    shop.more_rows();
    let asked = [
        json!({"search": "budget"}),
        json!({"search": "budget", "limit": 2}),
        json!({"search": "budget", "limit": 2, "cursor": "2"}),
        json!({"search": "budget year"}),
        json!({"search": "nothing"}),
    ];
    let alone = asked
        .each_ref()
        .map(|args| shop.found(args.clone()).to_string());
    let mut shop = shop.crowded(MAX_SEARCHED_HITS + 1, |shop| &shop.hidden);
    let beside = asked
        .each_ref()
        .map(|args| shop.found(args.clone()).to_string());
    assert_eq!(beside, alone);
    assert!(alone[1].contains("cursor"), "{alone:?}");
}

#[test]
fn a_right_that_ends_during_a_search_ends_its_hits() {
    let mut shop = Shop::new().crowded(2 * HITS_PER_ROUND, |shop| &shop.shown);
    let mut search = shop.begun(json!({"search": "budget"}));
    assert_eq!(shop.w.search_on(&mut search).unwrap(), None);
    let setup = RoleSetup {
        name: "Narrow".into(),
        grants: Vec::new(),
        sensitive: Vec::new(),
    };
    let role = shop.role.clone();
    apply(&mut shop.w, Mutation::SetRole { role, setup }).unwrap();
    let found = loop {
        if let Some(found) = shop.w.search_on(&mut search).unwrap() {
            break found;
        }
    };
    assert_eq!(found, json!({"pages": []}));
}

#[test]
fn a_search_reads_the_text_of_the_hits_it_shows_only() {
    let mut shop = Shop::new();
    shop.more_rows();
    let mut shop = shop.reopened(|store| store.texts_read = 0);
    let found = shop.found(json!({"search": "budget", "limit": 1, "cursor": "2"}));
    assert_eq!(found["pages"].as_array().unwrap().len(), 1);
    assert_eq!(found["cursor"], "3");
    assert_eq!(shop.w.into_store().texts_read, 1);
}
