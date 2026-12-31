use liquid_core::{
    Cell, FieldId, FieldKind, Mutation, OutsideState, Place, Regroup, RowId, TabChange, TabSetup,
    ValueChange, ViewRow,
};

use super::Mirror;
use crate::api::database::{BridgeCell, BridgeRegroup, BridgeTab};
use crate::api::moving::BridgeFieldMove;
use crate::api::section::BridgeSectionEdit;
use crate::api::workspace::{BridgeMutation, BridgeMutationKind};
use crate::given::{after_or, each, each_given, given, needed, place, units};

macro_rules! mutations {
    (@ $asked:ident $field:ident) => { given(&$asked.$field, stringify!($field))? };
    (@ $asked:ident $field:ident = $text:ident) => { given(&$asked.$text, stringify!($text))? };
    (@ $asked:ident $field:ident: $value:expr) => { $value };
    (@@ $asked:ident $kind:ident { $($field:ident $(= $text:ident)? $(: $value:expr)?),* }) => {
        Mutation::$kind { $($field: mutations!(@ $asked $field $(= $text)? $(: $value)?)),* }
    };
    ($asked:ident { $($kind:ident $fields:tt)* }) => {
        match $asked.kind {
            $(BridgeMutationKind::$kind => mutations!(@@ $asked $kind $fields),)*
            BridgeMutationKind::LinkRow => return Err("a link is written with its stored cell".into()),
        }
    };
}

impl BridgeRegroup {
    pub(crate) fn to_core(&self) -> Result<Regroup, String> {
        Ok(Regroup {
            field: given(&self.field, "sub-group")?,
            value: self.value.to_core()?,
            from: self.from.as_ref().map(BridgeCell::to_core).transpose()?,
        })
    }
}

fn changed(change: Regroup) -> ValueChange {
    ValueChange {
        field: change.field,
        add: change.value,
        remove: change.from.unwrap_or(Cell::Empty),
    }
}

impl BridgeMutation {
    pub(crate) fn to_core(&self) -> Result<Mutation, String> {
        let at = || units(self.at, "at");
        let color = || u8::try_from(self.color).map_err(|_| "color is out of range".to_string());
        let number = || u32::try_from(self.version).map_err(|error| error.to_string());
        let height = || -> Result<u16, String> {
            u16::try_from(*needed(&self.height, "height")?)
                .map_err(|_| "height is out of range".into())
        };
        let last = || given(&self.last_view, "last view");
        let roles = || each_given(&self.roles, "role");
        let tabs = || each(&self.tabs, BridgeTab::to_core);
        let tab =
            || -> Result<TabSetup, String> { self.tabs.first().ok_or("tabs is empty")?.to_core() };
        let target = || -> Result<liquid_core::TabTarget, String> {
            Ok(if self.page.is_none() && self.block.is_some() {
                liquid_core::TabTarget::Table {
                    block: given(&self.block, "block")?,
                }
            } else {
                liquid_core::TabTarget::View {
                    page: given(&self.page, "page")?,
                    view: given(&self.view, "view")?,
                }
            })
        };
        let tab_change = || -> Result<TabChange, String> {
            let [was, now] = self.tabs.as_slice() else {
                return Err("tabs are not the tab before and after".into());
            };
            Ok(TabChange::between(&was.to_core()?, &now.to_core()?))
        };
        let kind =
            || -> Result<FieldKind, String> { needed(&self.field_kind, "field kind").copied() };
        let cell = || -> Result<Cell, String> { needed(&self.cell, "cell")?.to_core() };
        let from = || -> Result<Option<Cell>, String> {
            self.from.as_ref().map(BridgeCell::to_core).transpose()
        };
        let line = || needed(&self.line_setup, "line_setup").cloned();
        let automation = || needed(&self.automation_setup, "automation_setup")?.to_core();
        let role = || needed(&self.role_setup, "role_setup")?.to_core();
        let group = || -> Result<Option<(FieldId, Cell)>, String> {
            let cell = self.cell.as_ref();
            cell.map(|cell| Ok((given(&self.field, "field")?, cell.to_core()?)))
                .transpose()
        };
        let sub = || self.sub.as_ref().map(BridgeRegroup::to_core).transpose();
        let cells = || {
            each(&self.cells, |cell| {
                Ok((given(&cell.field, "field")?, cell.value.to_core()?))
            })
        };
        let library_place = || {
            if let Some(table) = &self.after_table {
                return Ok::<_, String>(Place::After(liquid_core::LibraryItem::Table(given(
                    table,
                    "after table",
                )?)));
            }
            after_or(
                if self.last { Place::Last } else { Place::First },
                &self.after,
                "after",
            )
        };
        let view_place = || -> Result<Place<ViewRow>, String> {
            Ok(match place::<RowId>(self.last, &self.after)? {
                Place::First => Place::First,
                Place::Last => Place::Last,
                Place::After(row) => Place::After(ViewRow {
                    table: given(&self.after_table, "table")?,
                    row,
                }),
            })
        };
        Ok(mutations!(self {
            RenameWorkspace { name = text }
            SetWorkspaceIcon { icon = text }
            CreateArea { name = text, id }
            RenameArea { area, name = text }
            CreatePage { area, parent, title = text, id, table = view }
            DuplicatePage { page, template: self.on, id }
            DeletePage { page }
            EditTemplate { template, area, id }
            SetTemplateRemoved { template, removed: self.on }
            LeaveAutomationsOff { page }
            MovePage { page, parent, place: library_place()? }
            MoveTable { block, parent, place: library_place()? }
            CreatePageFrom { area, parent, template, title: None, id }
            InsertTemplate { page, after, template }
            RenamePage { page, title = text }
            SetPageIcon { page, icon = text }
            SetPageSpelling { page, language: self.text.clone() }
            CopyBlock { page, after, source, view }
            AddSection { page, after, text, id }
            EditSection { page, block, edits: each(&self.edits, BridgeSectionEdit::to_core)? }
            BreakSection { page, view, at: at()?, id }
            JoinSection { page, view }
            EditText {
                page, block, at: at()?, delete: units(self.delete, "delete")?, insert = text
            }
            PasteMarkdown { page, view, ours:self.on, at: at()?, delete: units(self.delete, "delete")?, text }
            RemoveView { page, view }
            RemoveViews { page, first = view, last: last()? }
            MoveViews { page, first = view, last: last()?, after }
            RenameView { page, view, title = text }
            SetTile { page, view, tile: self.tile }
            AddTab { target: target()?, after, setup: Box::new(tab()?) }
            SetTab { target: target()?, tab, change: Box::new(tab_change()?) }
            MoveTab { target: target()?, tab, after }
            RemoveTab { target: target()?, tab }
            TurnBlocks { page, views: each_given(&self.views, "view")?, turn: *needed(&self.turn, "turn")? }
            TurnIntoCode { page, view, at: at()?, id }
            TurnIntoMath { page, view, at: at()?, id }
            TurnIntoText { page, block }
            SetCodeLanguage { page, block, language = text }
            AddMediaBlock {
                page, after, name = text,
                media_type: self.media_type.clone().unwrap_or_default(), attachment, id
            }
            AddWhiteboardBlock { page, after, id }
            SetDrawingStyle {
                page, block, style: *needed(&self.drawing_style, "drawing_style")?
            }
            EditDrawing {
                page, block,
                add: needed(&self.drawing, "drawing")?.added()?,
                change: needed(&self.drawing, "drawing")?.changed()?,
                remove: needed(&self.drawing, "drawing")?.removed()?
            }
            AddCalculationBlock { page, after, id }
            AddLine { page, block, after, line: line()? }
            SetLine { page, block, line, setup: line()? }
            RemoveLine { page, block, line }
            AddChartBlock { page, after, id }
            SetChart { page, block, setup: needed(&self.chart, "chart")?.to_core()? }
            AddConversationBlock { page, after, id, conversation: self.conversation.clone() }
            SetConversation {
                page, block, conversation: needed(&self.conversation, "conversation")?.clone()
            }
            FollowConversationTitle { page, block, title = text }
            SetConversationHeight { page, block, height: height()? }
            AddEmbed { page, after, id, embed: needed(&self.embed, "embed")?.clone().mirror() }
            SetEmbed { page, block, embed: needed(&self.embed, "embed")?.clone().mirror() }
            AddDatabaseBlock { page, after, name = text, layout: self.layout.mirror(), id }
            CreateTable { area, name = text, id }
            DuplicateTable { page, after, table = block, name = text, tabs: tabs()?, id }
            AddTableView { page, after, table = block, title = text, tabs: tabs()? }
            SetViewTable { page, view, table = block }
            SetViewTables { page, view, tables: each_given(&self.tables, "table")? }
            JoinField { page, view, table = block, field, column }
            JoinValue { page, view, table = block, option, value }
            NameColumn { page, view, column, name = text }
            ShowColumn { page, view, column, shown: self.on }
            OrderValues { page, view, column, values: each_given(&self.values, "value")? }
            AddColumn {
                page, view, tables: each_given(&self.tables, "table")?, name = text,
                kind: kind()?, column
            }
            AddViewRow {
                page, view, block, place: view_place()?,
                cells: cells()?
            }
            MoveViewRow {
                page, view, block, row, place: view_place()?, group: group()?, from: from()?,
                sub: sub()?.map(Box::new)
            }
            DeleteTable { block }
            RenameDatabase { block, name = text }
            SetTableIcon { block, icon = text }
            SetPageTemplate { block, template }
            AddField {
                block, place: place(self.last, &self.after)?, name = text, kind: kind()?
            }
            AddIdField {
                block, place: place(self.last, &self.after)?, name = text, prefix, numbers = field
            }
            SetPrefix { block, field, prefix }
            RenameField { block, field, name = text }
            SetFieldKind { block, field, kind: kind()?, several: self.on }
            SetFieldAddress {
                block, field, address: *needed(&self.address, "address")?
            }
            SetFieldSeveral { block, field, several: self.on, rest: self.text.clone() }
            SetFieldFormat {
                block, field, format: needed(&self.format, "the number format")?.clone().mirror()
            }
            SetFieldFormula { block, field, formula = text }
            SetFieldLink { block, field, table: given(&self.link, "table")? }
            RemoveField { block, field }
            AddOption { block, field, name = text, color: color()? }
            SetOption { block, field, option, name = text, color: color()? }
            RemoveOption { block, field, option }
            AddRow { block, place: place(self.last, &self.after)?, cells: Vec::new() }
            RemoveRow { block, row }
            MoveRow {
                block, row, place: place(self.last, &self.after)?,
                group: group()?, from: from()?, sub: sub()?.map(Box::new)
            }
            MoveRows {
                from = block, rows: each_given(&self.rows, "row")?, to = table,
                fields: each(&self.moves, BridgeFieldMove::to_core)?, apart: self.on
            }
            SetCell { block, row, field, value: cell()? }
            ChangeValues {
                block, row, cells: cells()?, values: group()?
                    .map(|(field, value)| Ok(Regroup { field, value, from: from()? }))
                    .into_iter()
                    .chain(sub()?.map(Ok))
                    .map(|change: Result<Regroup, String>| change.map(changed))
                    .collect::<Result<_, _>>()?
            }
            CreateAutomation { setup: Box::new(automation()?) }
            SetAutomation { automation, setup: Box::new(automation()?) }
            SetAutomationOn { automation, on: self.on }
            RemoveAutomation { automation }
            SetAutomationRole { automation, role }
            AddAppView { page, after, app = block, title = text }
            BindAppConnection { page, block, alias = text, table }
            UnbindAppConnection { page, block, alias = text }
            SetAppDraftConnection { page, block, alias = text, table }
            RemoveAppDraftConnection { page, block, alias = text }
            SetAppDraftFile { page, block, path, text }
            RemoveAppDraftFile { page, block, path }
            SetAppDraftCheck { page, block, summary = text }
            SetAppDraftSummary { page, block, summary = text }
            DiscardAppDraft { page, block, draft = id }
            ApplyAppDraft { page, block, draft = id, number: number()?, confirm: self.confirm }
            RestoreAppVersion {
                page, block, action: Some(given(&self.id, "version")?), number: number()?,
                confirm: self.confirm
            }
            SetOutsideRow {
                block, row,
                state: match self.on {
                    true => OutsideState::LetThrough,
                    false => OutsideState::Held,
                },
                left_out: each_given(&self.values, "value")?
            }
            CreateRole { setup: role()? }
            SetRole { role, setup: role()? }
            RemoveRole { role }
            SetAgentRole { agent, role }
            ProtectTable { table = block, roles: roles()? }
            UnprotectTable { table = block }
            ProtectPage { page, roles: roles()? }
            UnprotectPage { page }
            ProtectSource { source, roles: roles()? }
            UnprotectSource { source }
            AddComment { page, text, answers = comment, id }
            EditComment { page, comment, text }
            ResolveComment { page, comment, resolved: self.on }
            DeleteComment { page, comment }
        }))
    }
}
