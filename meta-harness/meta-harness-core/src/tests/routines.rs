use super::Dir;
use crate::routines::{self, Manager};
use crate::store::Store;
use serde_json::{Value, json};

const FIRST: &str = "2026-01-01T00:00:00.000Z";
const LATER: &str = "2026-01-02T00:00:00.000Z";

fn task(id: &str, created: &str) -> Value {
    json!({"id": id, "createdAt": created, "enabled": false})
}

fn with_store(check: impl FnOnce(&rusqlite::Connection)) {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    check(&store.db());
}

#[test]
fn liquid_manages_only_the_exact_routine_it_was_given() {
    with_store(|db| {
        routines::made(db, &task("host", FIRST)).unwrap();
        routines::arrived(db, "agent-1", &task("came", FIRST), false).unwrap();
        routines::arrived(db, "agent-1", &task("waits", FIRST), true).unwrap();
        routines::give_to_liquid(db, ("own", FIRST)).unwrap();
        let managers = |ids: &[&str]| -> Vec<_> {
            let manager = |id: &&str| routines::manager(db, &task(id, FIRST)).unwrap();
            ids.iter().map(manager).collect()
        };
        let ids = ["host", "came", "waits", "own", "stranger"];
        let host = Some(Manager::Host);
        let liquid = Some(Manager::Liquid);
        assert_eq!(managers(&ids), [host, host, host, liquid, None]);
        let came = task("came", FIRST);
        assert!(routines::has_arrived(db, "agent-1", &came).unwrap());
        assert!(!routines::has_arrived(db, "agent-2", &came).unwrap());
        assert!(!routines::has_arrived(db, "agent-1", &task("own", FIRST)).unwrap());
        for stranger in [
            task("own", LATER),
            task(" own", FIRST),
            task("", FIRST),
            task("own", ""),
            task("own", "2026-01-01"),
            json!({"id": "own"}),
            json!({"createdAt": FIRST}),
        ] {
            assert_eq!(
                routines::manager(db, &stranger).unwrap(),
                None,
                "{stranger}"
            );
            assert!(
                !routines::is_or_was_liquids(db, &stranger).unwrap(),
                "{stranger}"
            );
        }
        routines::give_to_liquid(db, ("waits", FIRST)).unwrap();
        assert_eq!(managers(&["waits", "came"]), [liquid, host]);
        assert!(routines::waits(db, &task("waits", FIRST)).unwrap());
        routines::decided(db, ("waits", FIRST)).unwrap();
        assert!(!routines::waits(db, &task("waits", FIRST)).unwrap());
        routines::arrived(db, "agent-1", &task("waits", FIRST), true).unwrap();
        assert_eq!(
            managers(&["waits"]),
            [host],
            "a repeated arrival starts over"
        );
        assert!(routines::waits(db, &task("waits", FIRST)).unwrap());
    });
}

#[test]
fn an_unfinished_or_ended_record_gives_nobody_a_routine() {
    with_store(|db| {
        for state in [
            "prepared", "sent", "declined", "kept", "untraced", "moved", "former", "new",
        ] {
            for created in ["", FIRST] {
                db.execute("DELETE FROM routine", []).unwrap();
                db.execute(
                    "INSERT INTO routine (id, created, origin, manager, state)
                     VALUES ('asked', ?1, 'request', 'liquid', ?2)",
                    [created, state],
                )
                .unwrap();
                for seen in [created, FIRST] {
                    let manager = routines::manager(db, &task("asked", seen)).unwrap();
                    assert_eq!(manager, None, "{state} {seen}");
                }
            }
        }
    });
}

#[test]
fn a_replacement_under_the_same_number_is_liquids_only_if_the_replaced_routine_was() {
    with_store(|db| {
        let (first, later) = (task("one", FIRST), task("one", LATER));
        routines::made(db, &first).unwrap();
        routines::replaced(db, &first, &later).unwrap();
        assert_eq!(routines::manager(db, &first).unwrap(), None);
        assert_eq!(routines::manager(db, &later).unwrap(), Some(Manager::Host));

        let (own, again) = (task("own", FIRST), task("own", LATER));
        routines::give_to_liquid(db, ("own", FIRST)).unwrap();
        routines::pause(db, &own).unwrap();
        routines::replaced(db, &own, &again).unwrap();
        assert!(routines::is_liquids(db, &again).unwrap());
        assert!(routines::waits(db, &again).unwrap(), "it stays paused");
        assert!(!routines::is_liquids(db, &own).unwrap());
        assert!(routines::is_or_was_liquids(db, &own).unwrap());
        let back = task("own", "2026-01-03T00:00:00.000Z");
        routines::replaced(db, &own, &back).unwrap();
        assert_eq!(routines::manager(db, &back).unwrap(), Some(Manager::Host));

        let stranger = task("stranger", LATER);
        routines::replaced(db, &task("stranger", FIRST), &stranger).unwrap();
        assert_eq!(routines::manager(db, &stranger).unwrap(), None);
    });
}

#[test]
fn a_routine_that_moved_away_is_nobodys_here() {
    with_store(|db| {
        for id in ["gone", "stays"] {
            routines::give_to_liquid(db, (id, FIRST)).unwrap();
            routines::pause(db, &task(id, FIRST)).unwrap();
        }
        routines::moved(db, &[task("gone", FIRST), task("stays", LATER)]).unwrap();
        assert_eq!(routines::manager(db, &task("gone", FIRST)).unwrap(), None);
        assert!(!routines::is_or_was_liquids(db, &task("gone", FIRST)).unwrap());
        assert!(routines::pause(db, &task("gone", FIRST)).is_err());
        routines::decided(db, ("gone", FIRST)).unwrap();
        assert_eq!(routines::manager(db, &task("gone", FIRST)).unwrap(), None);
        assert!(routines::is_liquids(db, &task("stays", FIRST)).unwrap());
    });
}
