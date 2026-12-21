#[path = "../tests/common/mod.rs"]
mod common;

use common::{KEY, Replica, apply, create, edit, owner, page, section};
use liquid_core::{
    Binding, BlockId, Content, Created, Element, Frame, InkColor, MAX_BOARD_POINTS, MAX_POINTS,
    Mutation, PART, Pen,
};
use liquid_storage::Sqlite;
use std::{fs, path::Path, time::Instant};

fn summary(label: &str, mut times: Vec<std::time::Duration>) {
    let count = times.len();
    times.sort();
    let at = |p: f64| times[((count - 1) as f64 * p).round() as usize].as_secs_f64() * 1e6;
    println!(
        "{label}: median {:.1} µs, p99 {:.1} µs, max {:.1} µs",
        at(0.5),
        at(0.99),
        at(1.0)
    );
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arg = std::env::args().nth(1);
    if let Some(path) = arg
        .as_deref()
        .filter(|s| !matches!(*s, "--attachment" | "--whiteboard"))
    {
        let start = Instant::now();
        let path = Path::new(path);
        let mut db =
            Replica::open(Sqlite::open(path, &KEY).expect("open replica")).expect("workspace");
        let area = db.areas().expect("areas").remove(0).id;
        let page = db.pages(&area).expect("pages").remove(0).id;
        let views = db.views(&page, 0, usize::MAX).expect("views");
        println!(
            "a new process opening the replica and reading that Page's {} Views: {:.1} ms",
            views.len(),
            start.elapsed().as_secs_f64() * 1e3
        );
        drop(db);
        for suffix in ["", "-wal", "-shm"] {
            let mut file = path.as_os_str().to_owned();
            file.push(suffix);
            if let Err(e) = fs::remove_file(file)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                return Err(e.into());
            }
        }
        let _ = fs::remove_dir(path.parent().expect("replica folder"));
        return Ok(());
    }
    let dir = std::env::temp_dir().join(format!("liquid-replica-observe-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let path = dir.join("replica.db");
    let mut db = create(&path);
    match arg.as_deref() {
        Some("--attachment") => attachment(&mut db),
        Some("--whiteboard") => whiteboard(&mut db),
        _ => {
            let page = page(&mut db);
            let block = section(&mut db, &page);
            let mut times = Vec::with_capacity(2000);
            for i in 0..2000 {
                let text = if i % 7 == 6 { " " } else { "x" };
                let mutation = edit(&page, &block, i + 1, 0, text);
                let start = Instant::now();
                apply(&mut db, mutation);
                times.push(start.elapsed());
            }
            summary(
                "typing, 2000 keystrokes, one durable commit each, per keystroke",
                times,
            );
            let mut after = None;
            for _ in 0..1000 {
                let add = Mutation::AddSection {
                    id: None,
                    page: page.clone(),
                    after,
                    text: "Five days in Lisbon, one in Porto.".into(),
                };
                let Some(Created::Block { view, .. }) = apply(&mut db, add).created else {
                    panic!("section")
                };
                after = Some(view);
            }
            drop(db);
            let mut size = 0;
            for entry in fs::read_dir(dir)? {
                size += entry?.metadata()?.len();
            }
            println!(
                "database with its log after both: {:.1} MiB",
                size as f64 / 1_048_576.0
            );
            println!("replica: {}", path.display());
            return Ok(());
        }
    }
    drop(db);
    Ok(fs::remove_dir_all(dir)?)
}

fn attachment(db: &mut Replica) {
    const SIZE: usize = 256 << 20;
    let part: Vec<u8> = (0..PART).map(|at| (at % 251) as u8).collect();
    let start = Instant::now();
    let mut upload = db.begin_upload(&owner(), SIZE as u64).expect("begin");
    let mut times = Vec::new();
    for _ in 0..SIZE / PART {
        let started = Instant::now();
        db.upload(&mut upload, &part).expect("store part");
        times.push(started.elapsed());
    }
    let attachment = db.finish_upload(upload).expect("finish");
    let added = start.elapsed().as_secs_f64();
    summary("adding a 256 MiB file, per 1 MiB part", times);
    println!(
        "adding it whole, with its SHA-256: {added:.2} s, {:.0} MiB/s",
        256.0 / added
    );
    let start = Instant::now();
    let mut index = 0;
    while db
        .attachment_part(&attachment.id, index)
        .expect("part")
        .is_some()
    {
        index += 1;
    }
    let read = start.elapsed().as_secs_f64();
    println!(
        "reading it back part by part: {read:.2} s, {:.0} MiB/s",
        256.0 / read
    );
}
fn stroke(row: usize, points: usize) -> Element {
    let y = (row % 400) as f32 * 3.0;
    let bytes: Vec<u8> = (0..points)
        .flat_map(|at| [at as f32 * 0.5, y + (at % 7) as f32, 0.5])
        .flat_map(f32::to_le_bytes)
        .collect();
    Element {
        frame: Frame {
            x: 0.0,
            y: f64::from(y),
            width: points as f64 * 0.5,
            height: 6.0,
            rotation: 0.0,
        },
        color: InkColor::Text,
        width: 1,
        doc_page: 0,
        content: Content::Stroke {
            pen: Pen::Fountain,
            points: bytes,
        },
        binding: Binding::default(),
        replaces: None,
    }
}
fn whiteboard(db: &mut Replica) {
    let page = page(db);
    let add = |db: &mut Replica| {
        let board = Mutation::AddWhiteboardBlock {
            id: None,
            page: page.clone(),
            after: None,
        };
        let Some(Created::Block { block, .. }) = apply(db, board).created else {
            panic!("board")
        };
        block
    };
    let draw = |db: &mut Replica, block: &BlockId, row, points| {
        let mutation = Mutation::EditDrawing {
            page: page.clone(),
            block: block.clone(),
            add: vec![stroke(row, points)],
            change: Vec::new(),
            remove: Vec::new(),
        };
        apply(db, mutation);
    };
    let read = |db: &mut Replica, block: &BlockId| {
        db.close_page(&page);
        let start = Instant::now();
        let board = db
            .drawing(&page, block, 0..1)
            .expect("read")
            .expect("board");
        (start.elapsed().as_secs_f64() * 1e3, board.elements.len())
    };
    let board = add(db);
    let mut times = Vec::new();
    for row in 0..2000 {
        let start = Instant::now();
        draw(db, &board, row, 150);
        times.push(start.elapsed());
    }
    summary("drawing 2000 strokes of 150 points, per stroke", times);
    let (ms, elements) = read(db, &board);
    println!("loading the Page and reading its {elements} strokes: {ms:.1} ms");
    let full = add(db);
    for row in 0..MAX_BOARD_POINTS / MAX_POINTS {
        draw(db, &full, row, MAX_POINTS);
    }
    let (ms, elements) = read(db, &full);
    println!(
        "loading the Page and reading a board at its cap, {elements} strokes of {MAX_POINTS} points: {ms:.1} ms"
    );
}
