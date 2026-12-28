#![allow(clippy::unwrap_used)]
use std::collections::BTreeSet;
use std::ffi::{c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use liquid_core::{Document, PageId, Store as _, Write};
use rusqlite::ffi;

use crate::{Sqlite, scalar};

const KEY: [u8; 32] = [7; 32];
const PAGE: usize = 4096;

struct Log {
    path: PathBuf,
    durable: Vec<u8>,
    unsaved: BTreeSet<usize>,
    fails: bool,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);
static METHODS: OnceLock<ffi::sqlite3_io_methods> = OnceLock::new();

unsafe extern "C" fn writes(
    file: *mut ffi::sqlite3_file,
    from: *const c_void,
    many: c_int,
    at: i64,
) -> c_int {
    let (start, end) = (at as usize, at as usize + many as usize);
    let mut log = LOG.lock().unwrap();
    let pages = start / PAGE..end.div_ceil(PAGE);
    log.as_mut().unwrap().unsaved.extend(pages);
    unsafe { METHODS.get().unwrap().xWrite.unwrap()(file, from, many, at) }
}

unsafe extern "C" fn flushes(_: *mut ffi::sqlite3_file, _: c_int) -> c_int {
    let mut log = LOG.lock().unwrap();
    let log = log.as_mut().unwrap();
    let unsaved = std::mem::take(&mut log.unsaved);
    if std::mem::take(&mut log.fails) {
        return ffi::SQLITE_IOERR_FSYNC;
    }
    let now = std::fs::read(&log.path).unwrap();
    for page in unsaved {
        let (from, to) = (page * PAGE, ((page + 1) * PAGE).min(now.len()));
        log.durable.resize(log.durable.len().max(to), 0);
        log.durable[from..to].copy_from_slice(&now[from..to]);
    }
    ffi::SQLITE_OK
}

fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

fn watch_log(store: &Sqlite, path: &Path) {
    let _: i64 = scalar(&store.connection, "SELECT count(*) FROM device", []).unwrap();
    let path = beside(path, "-wal");
    *LOG.lock().unwrap() = Some(Log {
        durable: std::fs::read(&path).unwrap(),
        path,
        unsaved: BTreeSet::new(),
        fails: false,
    });
    let mut file: *mut ffi::sqlite3_file = std::ptr::null_mut();
    unsafe {
        let asked = (&raw mut file).cast();
        let log = ffi::SQLITE_FCNTL_JOURNAL_POINTER;
        ffi::sqlite3_file_control(store.connection.handle(), c"main".as_ptr(), log, asked);
        let methods = METHODS.get_or_init(|| *(*file).pMethods);
        (*file).pMethods = Box::leak(Box::new(ffi::sqlite3_io_methods {
            xSync: Some(flushes),
            xWrite: Some(writes),
            ..*methods
        }));
    }
}

#[test]
fn a_flush_that_fails_after_tidying_loses_no_later_commit_in_a_power_cut() {
    let home = PathBuf::from(std::env::var_os("WATERSHED_TEST_USER_HOME").unwrap());
    let (path, cut) = (home.join("power.db"), home.join("cut.db"));
    let page = Document::Page(PageId::parse(&"7".repeat(32)).unwrap());
    let mut store = Sqlite::open(&path, &KEY).unwrap();
    let root = Write::Append {
        document: Document::Workspace,
        chunk: vec![1],
    };
    store.write_indexed(&[root], &[]).unwrap();
    for _ in 0..60 {
        let (document, chunk) = (page.clone(), vec![1; 1000]);
        let write = Write::Append { document, chunk };
        store.write_indexed(&[write], &[]).unwrap();
    }
    watch_log(&store, &path);
    let chunks = store.chunks(&page).unwrap();
    store.replace(&page, &chunks, vec![2; 30_000]).unwrap();
    LOG.lock().unwrap().as_mut().unwrap().fails = true;
    let _ = store.remember("typed", Some("first"), 9);
    store.remember("typed", Some("confirmed"), 9).unwrap();
    std::fs::copy(&path, &cut).unwrap();
    let durable = LOG.lock().unwrap().as_ref().unwrap().durable.clone();
    std::fs::write(beside(&cut, "-wal"), durable).unwrap();
    let typed = Sqlite::open(&cut, &KEY).unwrap().remembered("typed");
    assert_eq!(typed.unwrap().as_deref(), Some("confirmed"));
}
