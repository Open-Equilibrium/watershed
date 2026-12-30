use crate::{
    Actor, AreaId, BlockId, Cell, FieldId, FieldKind, Filter, Layout, Match, Mutation, Origin,
    PageId, Place, Request, RowId, SectionEdit, ViewId,
};

pub(super) fn cell_change(table: &BlockId, row: &RowId, field: &FieldId, value: Cell) -> Mutation {
    Mutation::SetCell {
        block: table.clone(),
        row: row.clone(),
        field: field.clone(),
        value,
    }
}

pub(super) fn create_page(area: &AreaId, parent: Option<&PageId>, title: &str) -> Mutation {
    Mutation::CreatePage {
        table: None,
        id: None,
        area: area.clone(),
        parent: parent.cloned(),
        title: title.into(),
    }
}

pub(super) fn create_table(area: &AreaId, name: &str) -> Mutation {
    Mutation::CreateTable {
        id: None,
        area: area.clone(),
        name: name.into(),
    }
}

pub(super) fn show_table(page: &PageId, table: &BlockId) -> Mutation {
    Mutation::AddTableView {
        page: page.clone(),
        after: None,
        table: table.clone(),
        title: String::new(),
        tabs: Vec::new(),
    }
}

pub(super) fn new_section(page: &PageId, text: &str) -> Mutation {
    Mutation::AddSection {
        id: None,
        page: page.clone(),
        after: None,
        text: text.into(),
    }
}

pub(super) fn new_field(block: &BlockId, name: &str, kind: FieldKind) -> Mutation {
    Mutation::AddField {
        block: block.clone(),
        place: Place::Last,
        name: name.into(),
        kind,
    }
}

pub(super) fn new_row(block: &BlockId, cells: Vec<(FieldId, Cell)>) -> Mutation {
    Mutation::AddRow {
        block: block.clone(),
        place: Place::Last,
        cells,
    }
}

pub(super) fn kind_change(block: &BlockId, field: &FieldId, kind: FieldKind) -> Mutation {
    Mutation::SetFieldKind {
        block: block.clone(),
        field: field.clone(),
        kind,
        several: false,
    }
}

pub(super) fn several_change(block: &BlockId, field: &FieldId, several: bool) -> Mutation {
    Mutation::SetFieldSeveral {
        block: block.clone(),
        field: field.clone(),
        several,
        rest: None,
    }
}

pub(super) fn formula_change(block: &BlockId, field: &FieldId, formula: &str) -> Mutation {
    Mutation::SetFieldFormula {
        block: block.clone(),
        field: field.clone(),
        formula: formula.into(),
    }
}

pub(super) fn link_change(block: &BlockId, field: &FieldId, table: &BlockId) -> Mutation {
    Mutation::SetFieldLink {
        block: block.clone(),
        field: field.clone(),
        table: Some(table.clone()),
    }
}

pub(super) fn remove_row(block: &BlockId, row: &RowId) -> Mutation {
    Mutation::RemoveRow {
        block: block.clone(),
        row: row.clone(),
    }
}

pub(super) fn remove_view(page: &PageId, view: &ViewId) -> Mutation {
    Mutation::RemoveView {
        page: page.clone(),
        view: view.clone(),
    }
}

pub(super) fn filter(field: &FieldId, matches: Match) -> Filter {
    Filter {
        field: field.clone(),
        matches,
    }
}

pub(super) fn section_edit(page: &PageId, block: &BlockId, edit: SectionEdit) -> Mutation {
    Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![edit],
    }
}

pub(super) fn rename_page(page: &PageId, title: &str) -> Mutation {
    Mutation::RenamePage {
        page: page.clone(),
        title: title.into(),
    }
}

pub(super) fn duplicate_page(page: &PageId, template: bool) -> Mutation {
    Mutation::DuplicatePage {
        id: None,
        page: page.clone(),
        template,
    }
}

pub(super) fn moved_rows(from: &BlockId, rows: Vec<RowId>, to: &BlockId) -> Mutation {
    Mutation::MoveRows {
        from: from.clone(),
        rows,
        to: to.clone(),
        fields: Vec::new(),
        apart: false,
    }
}

pub(super) fn letters(at: usize, delete: usize, insert: &str) -> SectionEdit {
    SectionEdit::Splice {
        at,
        delete,
        insert: insert.into(),
    }
}

pub(super) fn table_block(page: &PageId, name: &str) -> Mutation {
    Mutation::AddDatabaseBlock {
        id: None,
        page: page.clone(),
        after: None,
        name: name.into(),
        layout: Layout::Table,
    }
}

pub(super) fn request_by(actor: &Actor, origin: Origin, mutation: Mutation) -> Request {
    Request {
        actor: actor.clone(),
        origin,
        mutation,
    }
}
