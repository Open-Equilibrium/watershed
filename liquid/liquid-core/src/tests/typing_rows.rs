use super::typing::{letters, recovered, typed_on};
use super::{Flaky, add_text, apply, commands, created, new_page, row_query, text_of};
use crate::{
    BlockId, Created, Document, Error, FieldMove, Mutation, PageId, PersonId, Place, RowId,
    Workspace,
};

struct Closed {
    page: PageId,
    block: BlockId,
    text: String,
    said: usize,
}

pub(super) struct Mover {
    tables: [BlockId; 3],
    at: usize,
    row: RowId,
    pub(super) page: PageId,
    pub(super) block: BlockId,
    pub(super) text: Vec<char>,
    said: usize,
    closed: Vec<Closed>,
}

impl Mover {
    pub(super) fn new(w: &mut Workspace<Flaky>) -> Self {
        let (_, near) = new_page(w);
        let (_, far) = new_page(w);
        let tables = [(&near, "Tickets"), (&near, "Requests"), (&far, "Ideas")]
            .map(|(page, name)| commands::table_on(w, page, name));
        let add = Mutation::AddRow {
            block: tables[0].clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        let Created::Row(row) = created(w, add) else {
            panic!("a row")
        };
        let page = w.row_page(&tables[0], &row).unwrap();
        let (block, _) = add_text(w, &page, None, "");
        Self {
            tables,
            at: 0,
            row,
            page,
            block,
            text: Vec::new(),
            said: 0,
            closed: Vec::new(),
        }
    }

    pub(super) fn go(
        &mut self,
        w: &mut Workspace<Flaky>,
        to: usize,
        apart: bool,
    ) -> Result<(), Error> {
        let to = (self.at + 1 + to) % self.tables.len();
        let moving = Mutation::MoveRows {
            from: self.tables[self.at].clone(),
            rows: vec![self.row.clone()],
            to: self.tables[to].clone(),
            fields: Vec::<(_, FieldMove)>::new(),
            apart,
        };
        let Some(Created::Rows(rows)) = apply(w, moving)?.created else {
            panic!("a moved row")
        };
        (w.store.read_fails_in, w.store.writes_left) = (None, None);
        (self.at, self.row) = (to, rows[0].clone());
        let page = w.row_page(&self.tables[to], &self.row).unwrap();
        if page == self.page {
            return Ok(());
        }
        let block = match &w.views(&page, 0, 2).unwrap()[..] {
            [] => add_text(w, &page, None, "").0,
            [view] => view.block.clone(),
            more => panic!("one text, not {more:?}"),
        };
        self.closed.push(Closed {
            page: std::mem::replace(&mut self.page, page),
            block: std::mem::replace(&mut self.block, block),
            text: String::from_iter(&self.text),
            said: std::mem::take(&mut self.said),
        });
        Ok(())
    }

    pub(super) fn say(&mut self, w: &mut Workspace<Flaky>) -> Result<(), Error> {
        let say = Mutation::AddComment {
            page: self.page.clone(),
            text: "Seen".into(),
            answers: None,
            id: None,
        };
        apply(w, say)?;
        self.said += 1;
        Ok(())
    }

    pub(super) fn closed(&self, at: usize) -> Option<(PageId, BlockId)> {
        let closed = self.closed.get(at % self.closed.len().max(1))?;
        Some((closed.page.clone(), closed.block.clone()))
    }

    pub(super) fn check(&self, w: &mut Workspace<Flaky>, held: bool, step: &str) {
        let shown = text_of(w, &self.page, &self.block).unwrap();
        assert_eq!(shown, String::from_iter(&self.text), "{step}");
        assert_eq!(w.comments(&self.page).unwrap().len(), self.said, "{step}");
        for (at, table) in self.tables.iter().enumerate() {
            let rows = w.rows(table, &row_query()).unwrap().rows;
            if at != self.at {
                assert!(rows.is_empty(), "{step}: the row is in one Table");
                continue;
            }
            let [row] = &rows[..] else {
                panic!("{step}: one row, not {rows:?}")
            };
            assert_eq!((&row.id, row.comments), (&self.row, self.said), "{step}");
            assert!(held || row.page != self.text.is_empty(), "{step}");
        }
        for closed in &self.closed {
            let shown = text_of(w, &closed.page, &closed.block);
            assert_eq!(shown.as_ref(), Some(&closed.text), "{step}: closed");
            let said = w.comments(&closed.page).unwrap().len();
            assert_eq!(said, closed.said, "{step}: closed");
        }
    }

    pub(super) fn shown(&self, w: &mut Workspace<Flaky>) -> Vec<(usize, String, usize)> {
        let mut shown = Vec::new();
        for (at, table) in self.tables.iter().enumerate() {
            for row in w.rows(table, &row_query()).unwrap().rows {
                let page = w.row_page(table, &row.id).unwrap();
                let views = w.views(&page, 0, 10).unwrap();
                let texts = views
                    .iter()
                    .filter_map(|view| text_of(w, &page, &view.block));
                shown.push((at, texts.collect(), row.comments));
            }
        }
        shown
    }
}

#[test]
fn a_row_leaves_its_area_only_together_with_its_waiting_text() {
    for written in ["", "one"] {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let mut mover = Mover::new(&mut w);
        for (at, text) in [(1, written), (1 + written.len(), " two")] {
            for (n, key) in text.chars().enumerate() {
                let place = (mover.page.clone(), mover.block.clone());
                let edit = letters(at + n, 0, &key.to_string());
                w.type_at(typed_on(place, edit), 1_000_000).unwrap();
                mover.text.push(key);
            }
            w.store.writes_left = (text == " two").then_some(0);
            assert_eq!(w.finish_typing().is_err(), text == " two");
        }
        w.store.writes_left = None;
        for apart in [true, false] {
            let refused = mover.go(&mut w, 1, apart);
            assert!(matches!(refused, Err(Error::Storage(_))), "{refused:?}");
            mover.check(&mut w, true, "refused");
        }
        mover.say(&mut w).unwrap();
        mover.go(&mut w, 0, true).unwrap();
        mover.check(&mut w, true, "moved within its Area");
        w.finish_typing().unwrap();
        mover.check(&mut w, false, "stored");
        mover.go(&mut w, 0, true).unwrap();
        mover.check(&mut w, false, "moved to another Area");
        assert!(recovered(&mut w).is_empty());
    }
}

#[test]
fn a_row_whose_page_the_disk_cannot_read_is_not_removed_with_its_waiting_text() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let mut mover = Mover::new(&mut w);
    let place = (mover.page.clone(), mover.block.clone());
    w.type_at(typed_on(place, letters(1, 0, "a")), 1_000_000)
        .unwrap();
    mover.text.push('a');
    let mut store = w.into_store();
    store.unreadable = Some(Document::Page(mover.page.clone()));
    let mut w = Workspace::open(store).unwrap();
    let remove = Mutation::RemoveRow {
        block: mover.tables[0].clone(),
        row: mover.row.clone(),
    };
    let refused = apply(&mut w, remove);
    assert!(matches!(refused, Err(Error::Storage(_))), "{refused:?}");
    w.store.unreadable = None;
    w.finish_typing().unwrap();
    mover.check(&mut w, false, "read again");
}
