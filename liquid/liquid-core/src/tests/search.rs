use liquid_channel::{HITS_PER_ROUND, MAX_SEARCHED_HITS};
use serde_json::{Value, json};

use super::{Flaky, add_text, apply, created, new_page};
use crate::{
    Actor, AgentProfileId, Allows, BlockId, Cell, Created, Document, Grant, Mutation, PageId,
    PageSearch, PersonId, Place, RoleSetup, Target, Workspace,
};

struct Shop {
    w: Workspace<Flaky>,
    shown: BlockId,
    shown_page: PageId,
    hidden: BlockId,
    hidden_page: PageId,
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
            role,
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
    let mut shop = Shop::new().reopened(|store| store.crowd = 2 * HITS_PER_ROUND);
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
    let mut shop = Shop::new().reopened(|store| store.crowd = MAX_SEARCHED_HITS);
    let found = shop.found(json!({"search": "budget"}));
    assert_eq!(found, json!({"pages": [], "complete": false}));

    let at = MAX_SEARCHED_HITS.to_string();
    let args = json!({"search": "budget", "cursor": at});
    let refused = shop.w.page_search(&shop.actor, &args);
    assert_eq!(refused.err().unwrap().code, "usage");
}

#[test]
fn a_search_reads_the_text_of_the_hits_it_shows_only() {
    let mut shop = Shop::new();
    for _ in 0..3 {
        let row = Mutation::AddRow {
            block: shop.shown.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        let Created::Row(row) = created(&mut shop.w, row) else {
            panic!("a Row")
        };
        let page = shop.w.row_page(&shop.shown, &row).unwrap();
        add_text(&mut shop.w, &page, None, "Another budget.");
    }
    let mut shop = shop.reopened(|store| store.texts_read = 0);
    let found = shop.found(json!({"search": "budget", "limit": 1, "cursor": "2"}));
    assert_eq!(found["pages"].as_array().unwrap().len(), 1);
    assert_eq!(found["cursor"], "3");
    assert_eq!(shop.w.into_store().texts_read, 1);
}
