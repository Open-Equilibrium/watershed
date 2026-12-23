use rusqlite::Connection;

use crate::device_threads::{SCHEMA, device, forget_client, started};

#[test]
fn a_thread_stays_with_the_device_that_started_it() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(SCHEMA).unwrap();
    started(&db, "thread", Some("phone")).unwrap();
    started(&db, "thread", Some("phone")).unwrap();
    assert!(started(&db, "thread", Some("laptop")).is_err());
    assert_eq!(device(&db, "thread"), Ok(Some("phone".to_owned())));
    started(&db, "other", Some("laptop")).unwrap();
    forget_client(&db, "phone").unwrap();
    assert_eq!(device(&db, "thread"), Ok(None));
    assert_eq!(device(&db, "other"), Ok(Some("laptop".to_owned())));
    started(&db, "other", None).unwrap();
    assert_eq!(device(&db, "other"), Ok(None));
}
