use std::path::{Path, PathBuf};

use super::*;
use crate::source_file::READS;
use crate::{SectionEdit, Shown, SourceId};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("liquid-core-reads-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, at: usize) -> PathBuf {
        self.0.join(format!("{at}.csv"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn spend(path: &Path, sum: usize) {
    std::fs::write(path, format!("Date,Amount\n2026-10-24,{sum}\n")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(120));
}

struct Desk {
    w: Workspace<Flaky>,
    page: PageId,
    sources: Vec<SourceId>,
    sections: Vec<BlockId>,
    sum: String,
}

impl Desk {
    fn new(folder: &Folder, files: usize, sections: usize) -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (area, page) = new_page(&mut w);
        let owner = Actor::Person(w.owner().clone());
        let mut desk = Self {
            w,
            page,
            sources: Vec::new(),
            sections: Vec::new(),
            sum: String::new(),
        };
        let mut sums = Vec::new();
        for at in 0..files {
            let path = folder.file(at);
            spend(&path, 900);
            let added = desk
                .w
                .add_source(&owner, &area, None, path.to_str().unwrap());
            let Some(Created::Source(source)) = added.unwrap().created else {
                panic!("a Source")
            };
            let Shown::Table(csv) = desk.w.source_file(&source, "").unwrap().shown else {
                panic!("a table")
            };
            sums.push(format!("SUM({{{source}.{}}})", csv.columns[1].id));
            desk.sources.push(source);
        }
        desk.sum = sums[0].clone();
        for at in 0..sections {
            let (block, _) = add_text(&mut desk.w, &desk.page.clone(), None, "");
            let formula = sums[at % files].clone();
            desk.edit(&block, SectionEdit::Value { at: 1, formula });
            desk.sections.push(block);
        }
        desk
    }

    fn edit(&mut self, block: &BlockId, edit: SectionEdit) {
        let edit = Mutation::EditSection {
            page: self.page.clone(),
            block: block.clone(),
            edits: vec![edit],
        };
        apply(&mut self.w, edit).unwrap();
    }

    fn open(&mut self) {
        for section in self.sections.clone() {
            self.w.values_shown(&self.page, &section).unwrap();
        }
    }

    fn all_show(&mut self, wanted: &str) {
        for section in self.sections.clone() {
            let shown = text_of(&mut self.w, &self.page, &section).unwrap();
            assert_eq!(shown, wanted);
        }
    }
}

fn reads(work: impl FnOnce()) -> [usize; 3] {
    let before = READS.get();
    work();
    let after = READS.get();
    std::array::from_fn(|at| after[at] - before[at])
}

#[test]
fn a_page_of_values_reads_each_file_once_per_change() {
    for (name, files) in [("one", 1), ("several", 4)] {
        let folder = Folder::new(name);
        let mut desk = Desk::new(&folder, files, 12);
        desk.w = Workspace::open(desk.w.into_store()).unwrap();
        assert_eq!(reads(|| desk.open()), [files; 3], "{name}: unchanged");
        assert_eq!(reads(|| desk.open()), [0; 3], "{name}: again");
        for at in 0..files {
            spend(&folder.file(at), 950);
        }
        assert_eq!(reads(|| desk.open()), [files; 3], "{name}: changed");
        desk.all_show("950");
        spend(&folder.file(0), 970);
        let source = desk.sources[0].clone();
        let changed = reads(|| {
            desk.w.source_changed(&source).unwrap();
            desk.open();
        });
        assert_eq!(changed, [1; 3], "{name}: noticed");
    }
}

#[test]
fn a_missing_file_is_not_tried_again_by_every_section() {
    let folder = Folder::new("missing");
    let mut desk = Desk::new(&folder, 2, 0);
    std::fs::remove_file(folder.file(1)).unwrap();
    let [there, missing] = [0, 1].map(|at| desk.sources[at].clone());
    let column = |desk: &mut Desk| {
        let Shown::Table(csv) = desk.w.source_file(&there, "").unwrap().shown else {
            panic!("a table")
        };
        csv.columns[1].id.clone()
    };
    let column = column(&mut desk);
    let sum = |source: &SourceId| format!("SUM({{{source}.{column}}})");
    let both = format!("{}+{}", sum(&there), sum(&missing));
    for _ in 0..12 {
        let (block, _) = add_text(&mut desk.w, &desk.page.clone(), None, "");
        let formula = both.clone();
        desk.edit(&block, SectionEdit::Value { at: 1, formula });
        desk.sections.push(block);
    }
    desk.w = Workspace::open(desk.w.into_store()).unwrap();
    assert!(reads(|| desk.open())[0] <= 1);
    desk.all_show("–");
    spend(&folder.file(1), 50);
    assert!(reads(|| desk.open())[0] <= 2);
    desk.all_show("950");
}

#[test]
fn a_file_is_read_once_while_what_shows_it_is_open() {
    let folder = Folder::new("typing");
    let mut desk = Desk::new(&folder, 1, 3);
    let source = desk.sources[0].clone();
    desk.w.release_files(|_| false);
    let block = desk.sections[0].clone();
    let typed = |desk: &mut Desk| {
        for _ in 0..5 {
            let text = "x".into();
            let marks = Vec::new();
            desk.edit(&block, SectionEdit::Insert { at: 2, text, marks });
        }
    };
    assert_eq!(reads(|| typed(&mut desk)), [0; 3]);
    let sum = desk.sum.clone();
    let summed = |desk: &mut Desk| {
        for _ in 0..5 {
            let formula = sum.clone();
            desk.edit(&block, SectionEdit::Value { at: 1, formula });
            desk.w.release_files(|held| *held == source);
        }
    };
    assert_eq!(reads(|| summed(&mut desk)), [1, 1, 0]);
    desk.w.release_files(|_| false);
    assert_eq!(reads(|| desk.open()), [0; 3]);
}

#[test]
fn a_value_whose_text_cannot_be_indexed_leaves_everything_as_it_was() {
    let folder = Folder::new("index");
    let mut desk = Desk::new(&folder, 1, 2);
    let source = desk.sources[0].clone();
    let documents = [Document::Workspace, Document::Page(desk.page.clone())];
    let stored = |desk: &mut Desk| {
        let chunks = documents
            .clone()
            .map(|document| desk.w.store.chunks(&document).unwrap());
        let steps = desk.w.store.inner.history(None, 100).unwrap().len();
        (
            chunks,
            steps,
            desk.w.store.kept_under(crate::KeptKind::Value, "").unwrap(),
        )
    };
    let before = stored(&mut desk);
    assert_eq!(before.2.len(), 2);
    spend(&folder.file(0), 950);
    desk.w.store.index_failing = true;
    assert!(desk.w.source_changed(&source).is_err());
    let section = desk.sections[0].clone();
    assert!(desk.w.values_shown(&desk.page, &section).is_err());
    assert_eq!(stored(&mut desk), before);
    desk.all_show("900");
    desk.w.store.index_failing = false;
    desk.w.values_shown(&desk.page, &section).unwrap();
    desk.all_show("950");
    let found = desk.w.search("950", Found::Text, 10).unwrap();
    assert_eq!(found.len(), 2);
}
