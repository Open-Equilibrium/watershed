use std::path::{Path, PathBuf};

use super::*;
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
        let (w, area, page) = started::<Flaky>();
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
            let source = id_of!(Source, added.unwrap().created.unwrap());
            let Shown::Table(csv) = crate::read_source(&desk.w.source_root(&source).unwrap(), "")
                .unwrap()
                .shown
            else {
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
        apply(&mut self.w, section_edit(&self.page, block, edit)).unwrap();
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

#[test]
fn a_page_of_values_reflects_changes_to_source_files() {
    for (name, files) in [("one", 1), ("several", 4)] {
        let folder = Folder::new(name);
        let mut desk = Desk::new(&folder, files, 12);
        desk.w = Workspace::open(desk.w.into_store()).unwrap();
        desk.open();
        desk.all_show("900");
        for at in 0..files {
            spend(&folder.file(at), 950);
        }
        desk.open();
        desk.all_show("950");
        spend(&folder.file(0), 970);
        let source = desk.sources[0].clone();
        desk.w.source_changed(&source).unwrap();
        desk.open();
        let shown = text_of(&mut desk.w, &desk.page, &desk.sections[0]).unwrap();
        assert_eq!(shown, "970");
    }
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

#[test]
fn a_temporary_read_failure_does_not_refuse_an_unchanged_source() {
    let folder = Folder::new("temporary");
    let mut desk = Desk::new(&folder, 1, 0);
    let source = &desk.sources[0];
    let failed = desk
        .w
        .read_file(source, |_| Err(Error::Storage("offline".into())));
    assert!(matches!(failed, Err(Error::Storage(_))));
    assert!(desk.w.source_table(source).is_ok());
}
