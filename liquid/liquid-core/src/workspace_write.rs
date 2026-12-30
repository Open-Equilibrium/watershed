use automerge::ROOT;
use automerge::transaction::Transactable;

use crate::agent_grant::{self, GrantState, Through};
use crate::model::{ICON, NAME};
use crate::role::Scope;
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::workspace_page::block_changed;
use crate::workspace_table::table_changed;
use crate::{
    BlockKind, Changed, ChartSource, Content, Created, Document, Error, Mutation, Used,
    calculation, chart, conversation, database, drawing, embed, tab,
};

const MAX_ICON: usize = 64;

fn checked_icon(icon: &str) -> Result<&str, Error> {
    if icon.len() > MAX_ICON {
        Err(Error::TooLong)
    } else {
        Ok(icon)
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn write(&mut self, mutation: &Mutation, by_person: bool) -> Result<Written, Error> {
        self.refuse_outside_view(mutation)?;
        match mutation {
            Mutation::CreateArea { name, id } => self.write_create_area(name, id.as_ref()),
            Mutation::RenameArea { area, name } => self.write_rename_area(area, name),
            Mutation::CreateApp {
                page,
                after,
                name,
                entry,
                files,
            } => self.write_create_app(page, after.as_ref(), name, entry, files),
            Mutation::AddAppView {
                page,
                after,
                app,
                title,
            } => self.write_add_app_view(page, after.as_ref(), app, title),
            Mutation::SetAppDraftFile {
                page,
                block,
                path,
                text,
            } => self.write_set_app_draft_file(page, block, path, text),
            Mutation::SetAppDraftAsset {
                page,
                block,
                path,
                asset,
            } => self.write_set_app_draft_asset(page, block, path, asset),
            Mutation::RemoveAppDraftFile { page, block, path } => {
                self.write_remove_app_draft_file(page, block, path)
            }
            Mutation::SetAppDraftCheck {
                page,
                block,
                summary,
            } => self.write_app_draft_check(page, block, summary),
            Mutation::SetAppDraftSummary {
                page,
                block,
                summary,
            } => self.write_app_draft_summary(page, block, summary),
            Mutation::DiscardAppDraft { page, block } => self.write_discard_app_draft(page, block),
            Mutation::ApplyAppDraft {
                page,
                block,
                number,
                confirm,
            } => self.write_apply_app_draft(page, block, *number, *confirm),
            Mutation::RestoreAppVersion {
                page,
                block,
                number,
                confirm,
            } => self.write_restore_app_version(page, block, *number, *confirm),
            Mutation::BindAppConnection {
                page,
                block,
                alias,
                table,
            } => self.write_bind_app_connection(page, block, alias, table),
            Mutation::UnbindAppConnection { page, block, alias } => {
                self.write_unbind_app_connection(page, block, alias)
            }
            Mutation::SetAppDraftConnection {
                page,
                block,
                alias,
                table,
            } => self.write_set_app_draft_connection(page, block, alias, table),
            Mutation::RemoveAppDraftConnection { page, block, alias } => {
                self.write_remove_app_draft_connection(page, block, alias)
            }
            Mutation::RenameWorkspace { name } => self.write_workspace(NAME, name),
            Mutation::SetWorkspaceIcon { icon } => self.write_workspace(ICON, checked_icon(icon)?),
            Mutation::CreatePage {
                area,
                parent,
                title,
                id,
                table,
            } => {
                let page = self.write_create_page(area, parent.as_ref(), title, id.as_ref())?;
                match table {
                    Some(view) => self.write_first_table(page, view),
                    None => Ok(page),
                }
            }
            Mutation::RenamePage { page, title } => self.write_rename_page(page, title),
            Mutation::DuplicatePage { page, template, id } => {
                self.write_duplicate_page(page, *template, id.as_ref())
            }
            Mutation::DeletePage { page } => self.write_delete_page(page),
            Mutation::MovePage {
                page,
                parent,
                place,
            } => self.write_move_page(page, parent.as_ref(), place.as_ref()),
            Mutation::CreatePageFrom {
                area,
                parent,
                template,
                title,
                id,
            } => self.create_page_from(
                area,
                parent.as_ref(),
                template,
                title.as_deref(),
                id.as_ref(),
            ),
            Mutation::InsertTemplate {
                page,
                after,
                template,
            } => self.write_insert_template(page, after.as_ref(), template),
            Mutation::CopyBlock {
                page,
                after,
                source,
                view,
            } => self.write_copy_block(page, after.as_ref(), source, view),
            Mutation::SetPageIcon { page, icon } => {
                self.write_page_field(page, ICON, checked_icon(icon)?)
            }
            Mutation::AddSource {
                area,
                parent,
                name,
                kind,
            } => self.write_add_source(area, parent.as_ref(), name, kind),
            Mutation::RenameSource { source, name } => self.write_rename_source(source, name),
            Mutation::RemoveSource { source } => self.write_remove_source(source),
            Mutation::AddRepositories {
                area,
                parent,
                repositories,
            } => self.write_add_repositories(area, parent.as_ref(), repositories),
            Mutation::ChangeRepository { source, repository }
            | Mutation::FollowRepositoryRename { source, repository } => {
                self.write_change_repository(source, repository)
            }
            Mutation::AddSourceTab {
                source,
                after,
                list,
                name,
                setup,
            } => self.write_add_source_tab(source, after.as_ref(), *list, name, setup),
            Mutation::UpdateSourceTab {
                source,
                tab,
                name,
                setup,
            } => self.write_update_source_tab(source, tab, name, setup),
            Mutation::MoveSourceTab { source, tab, place } => {
                self.write_move_source_tab(source, tab, place.as_ref())
            }
            Mutation::RemoveSourceTab { source, tab } => self.write_remove_source_tab(source, tab),
            Mutation::MoveSource {
                source,
                parent,
                place,
            } => self.write_move_source(source, parent.as_ref(), place.as_ref()),
            Mutation::ImportMarkdown {
                area,
                parent,
                files,
                images,
            } => self.write_import_markdown(area, parent.as_ref(), files, images),
            Mutation::AddSection {
                page,
                after,
                text,
                id,
            } => self.write_add_section(page, after.as_ref(), text, id.as_ref()),
            Mutation::EditSection { page, block, edits } => {
                self.write_edit_section(page, block, edits)
            }
            Mutation::BreakSection { page, view, at, id } => {
                self.write_break_section(page, view, *at, id.as_ref())
            }
            Mutation::JoinSection { page, view } => self.write_join_section(page, view),
            Mutation::EditText {
                page,
                block,
                at,
                delete,
                insert,
            } => self.write_edit_text(page, block, *at, *delete, insert),
            Mutation::TurnIntoCode { page, view, at, id } => self.write_turn_paragraph_into(
                page,
                view,
                *at,
                (BlockKind::Code, "code"),
                id.as_ref(),
            ),
            Mutation::TurnIntoText { page, block } => self.write_turn_into_section(page, block),
            Mutation::TurnIntoMath { page, view, at, id } => self.write_turn_paragraph_into(
                page,
                view,
                *at,
                (BlockKind::Math, "math"),
                id.as_ref(),
            ),
            Mutation::PasteMarkdown {
                page,
                view,
                at,
                delete,
                text,
            } => self.write_paste_markdown(page, view, (*at, *delete), text),
            Mutation::EditPage {
                page,
                read,
                passages,
                hidden,
            } => self.write_edit_page(page, read, passages, hidden),
            Mutation::SetCodeLanguage {
                page,
                block,
                language,
            } => self.write_set_code_language(page, block, language),
            Mutation::AddMediaBlock {
                page,
                after,
                name,
                media_type,
                attachment,
                id,
            } => self.write_add_media_block(
                page,
                after.as_ref(),
                name,
                media_type,
                attachment,
                id.as_ref(),
            ),
            Mutation::AddWhiteboardBlock { page, after, id } => self.add_block(
                page,
                after.as_ref(),
                BlockKind::Whiteboard,
                id.as_ref(),
                drawing::create,
            ),
            Mutation::AddCalculationBlock { page, after, id } => self.add_block(
                page,
                after.as_ref(),
                BlockKind::Calculation,
                id.as_ref(),
                calculation::create,
            ),
            Mutation::AddChartBlock { page, after, id } => self.add_block(
                page,
                after.as_ref(),
                BlockKind::Chart,
                id.as_ref(),
                chart::create,
            ),
            Mutation::SetChart { page, block, setup } => {
                if let Some(ChartSource::Table(table)) = &setup.source {
                    let template = self.template_of(page)?;
                    self.stays_in_template(table, template.as_ref())?;
                }
                let linked = chart::set(self, page, block, setup)?;
                let mut written = block_changed(page, block, None);
                for source in linked {
                    written.touched.extend(source.touched);
                    written.changed.extend(source.changed);
                }
                Ok(written)
            }
            Mutation::AddConversationBlock {
                page,
                after,
                id,
                conversation: shown,
            } => self.add_block(
                page,
                after.as_ref(),
                BlockKind::Conversation,
                id.as_ref(),
                |doc, block| conversation::create(doc, block, shown.as_ref()),
            ),
            Mutation::SetConversation {
                page,
                block,
                conversation: shown,
            } => {
                conversation::set(self.page_doc(page)?, block, shown)?;
                Ok(block_changed(page, block, None))
            }
            Mutation::FollowConversationTitle { page, block, title } => {
                conversation::follow_title(self.page_doc(page)?, block, title)?;
                Ok(block_changed(page, block, None))
            }
            Mutation::SetConversationHeight {
                page,
                block,
                height,
            } => {
                conversation::set_height(self.page_doc(page)?, block, *height)?;
                Ok(block_changed(page, block, None))
            }
            Mutation::AddEmbed {
                page,
                after,
                id,
                embed: shown,
            } => {
                let person = by_person.then(|| self.owner().clone());
                self.add_block(
                    page,
                    after.as_ref(),
                    BlockKind::Embed,
                    id.as_ref(),
                    |doc, block| embed::create(doc, block, shown, person.as_ref()),
                )
            }
            Mutation::SetEmbed {
                page,
                block,
                embed: shown,
            } => {
                let person = by_person.then(|| self.owner().clone());
                embed::set(self.page_doc(page)?, block, shown, person.as_ref())?;
                Ok(block_changed(page, block, None))
            }
            Mutation::AddLine {
                page,
                block,
                after,
                line,
            } => {
                let doc = self.page_doc(page)?;
                let id = calculation::add_line(doc, block, after.as_ref(), line)?;
                let reader = Used::Block(page.clone(), block.clone());
                let written = block_changed(page, block, Some(Created::Line(id)));
                chart::read_by(self, &reader, &line.formula, written)
            }
            Mutation::SetLine {
                page,
                block,
                line,
                setup,
            } => {
                let template = self.template_of(page)?;
                self.formula_stays_in_template(&setup.formula, template.as_ref())?;
                let doc = self.page_doc(page)?;
                calculation::set_line(doc, block, line, setup)?;
                let reader = Used::Block(page.clone(), block.clone());
                let written = block_changed(page, block, None);
                chart::read_by(self, &reader, &setup.formula, written)
            }
            Mutation::RemoveLine { page, block, line } => {
                let doc = self.page_doc(page)?;
                calculation::remove_line(doc, block, line)?;
                Ok(block_changed(page, block, None))
            }
            Mutation::SetDrawingStyle { page, block, style } => {
                let doc = self.page_doc(page)?;
                drawing::set_style(doc, block, *style)?;
                Ok(block_changed(page, block, None))
            }
            Mutation::EditDrawing {
                page,
                block,
                add,
                change,
                remove,
            } => {
                let mut sized = add.clone();
                for element in &mut sized {
                    if let Content::Image { media } = &mut element.content {
                        media.size = self
                            .store
                            .attachment_size(&media.attachment)?
                            .ok_or(Error::NotFound)?;
                    }
                }
                let doc = self.page_doc(page)?;
                let ids = drawing::edit(doc, block, &sized, change, remove)?;
                let created = (!ids.is_empty()).then_some(Created::Elements(ids));
                Ok(block_changed(page, block, created))
            }
            Mutation::AddDatabaseBlock {
                page,
                after,
                name,
                layout,
                id,
            } => self.write_add_database_block(page, after.as_ref(), name, *layout, id.as_ref()),
            Mutation::PasteTable {
                page,
                after,
                name,
                change,
                id,
            } => {
                let place = (page, after.as_ref());
                self.write_paste_table(place, name, (change, by_person), id.as_ref())
            }
            Mutation::DuplicateTable {
                page,
                after,
                table,
                name,
                tabs,
                id,
            } => self.write_duplicate_table(page, after.as_ref(), table, name, tabs, id.as_ref()),
            Mutation::CreateTable { area, name, id } => {
                let (table, mut written) = self.write_create_table(area, name, id.as_ref())?;
                written.created = Some(Created::Table(table));
                Ok(written)
            }
            Mutation::AddTableView {
                page,
                after,
                table,
                title,
                tabs,
            } => self.write_add_table_view(page, after.as_ref(), table, title, tabs),
            Mutation::AddComment {
                page,
                text,
                answers,
                id,
            } => self.write_add_comment(page, text, answers.as_ref(), id.as_ref()),
            Mutation::EditComment {
                page,
                comment,
                text,
            } => self.write_edit_comment(page, comment, text),
            Mutation::ResolveComment {
                page,
                comment,
                resolved,
            } => self.write_resolve_comment(page, comment, *resolved),
            Mutation::DeleteComment { page, comment } => self.write_delete_comment(page, comment),
            Mutation::RenameView { page, view, title } => self.write_rename_view(page, view, title),
            Mutation::SetViewTable { page, view, table } => {
                self.write_set_view_table(page, view, table)
            }
            Mutation::SetViewTables { page, view, tables } => {
                self.write_set_view_tables(page, view, tables)
            }
            Mutation::JoinField {
                page,
                view,
                table,
                field,
                column,
            } => self.write_join_field(page, view, table, field, column.as_ref()),
            Mutation::JoinValue {
                page,
                view,
                table,
                option,
                value,
            } => self.write_join_value(page, view, table, option, value.as_ref()),
            Mutation::NameColumn {
                page,
                view,
                column,
                name,
            } => self.write_name_column(page, view, column, name),
            Mutation::ShowColumn {
                page,
                view,
                column,
                shown,
            } => self.write_show_column(page, view, column, *shown),
            Mutation::OrderValues {
                page,
                view,
                column,
                values,
            } => self.write_order_values(page, view, column, values),
            Mutation::AddColumn {
                page,
                view,
                tables,
                name,
                kind,
                column,
            } => self.write_add_column(page, view, tables, name, *kind, column.as_ref()),
            Mutation::AddViewRow {
                page,
                view,
                block,
                place,
                cells,
            } => self.write_add_view_row(page, view, block, place, (cells, by_person)),
            Mutation::MoveViewRow {
                page,
                view,
                block,
                row,
                place,
                ..
            } => {
                let drags = (mutation.regrouped(), by_person);
                self.write_move_view_row(page, view, (block, row), place, drags)
            }
            Mutation::DeleteTable { block } => self.write_delete_table(block),
            Mutation::RenameDatabase { block, name } => self.write_table_field(block, NAME, name),
            Mutation::SetTableIcon { block, icon } => {
                self.write_table_field(block, ICON, checked_icon(icon)?)
            }
            Mutation::AddTableBlock { page, name, fields } => {
                self.write_add_table_block(page, name, fields)
            }
            Mutation::AddFields { block, fields } => self.write_add_fields(block, fields),
            Mutation::SetTab {
                page,
                view,
                tab,
                change,
            } => self.write_set_tab(page, view, tab, change),
            Mutation::SetPageTemplate { block, template } => {
                self.write_page_template(block, template.as_ref())
            }
            Mutation::AddField {
                block,
                place,
                name,
                kind,
            } => {
                if *kind == crate::FieldKind::Id {
                    return Err(Error::WrongKind);
                }
                let doc = self.table_doc(block)?;
                let field = database::add_field(doc, block, place.as_ref(), name, *kind)?;
                Ok(table_changed(block, Some(Created::Field(field))))
            }
            Mutation::AddIdField {
                block,
                place,
                name,
                prefix,
                numbers,
            } => self.write_add_id_field(block, place.as_ref(), name, prefix, numbers.as_ref()),
            Mutation::SetPrefix {
                block,
                field,
                prefix,
            } => self.write_set_prefix(block, field, prefix),
            Mutation::SetFieldFormula {
                block,
                field,
                formula,
            } => self.write_set_formula(block, field, formula),
            Mutation::RenameField { block, field, name } => {
                database::rename_field(self.table_doc(block)?, block, field, name)?;
                Ok(table_changed(block, None))
            }
            Mutation::SetFieldLink {
                block,
                field,
                table,
            } => self.write_set_field_link(block, field, table.as_ref()),
            Mutation::RemoveField { block, field } => {
                let mut written = table_changed(block, None);
                self.field_removed(block, field, &mut written)?;
                let doc = self.table_doc(block)?;
                let shows_ids = database::field_kind(doc, block, field)? == crate::FieldKind::Id;
                database::remove_field(doc, block, field)?;
                if shows_ids {
                    let (doc, index) = self.table_index(block)?;
                    index.show_ids(doc, block)?;
                }
                let loaded = self.docs.get_mut(&Document::Table(block.clone()));
                if let Some(index) = loaded.and_then(|it| it.databases.get_mut(block)) {
                    index.forget(field);
                }
                self.relink_table(block)?;
                Ok(written.also(vec![Document::Workspace]))
            }
            Mutation::AddOption {
                block,
                field,
                name,
                color,
            } => {
                let doc = self.table_doc(block)?;
                let option = database::add_option(doc, block, field, name, *color)?;
                Ok(table_changed(block, Some(Created::Option(option))))
            }
            Mutation::SetOption {
                block,
                field,
                option,
                name,
                color,
            } => {
                let doc = self.table_doc(block)?;
                database::set_option(doc, block, field, option, name, *color)?;
                Ok(table_changed(block, None))
            }
            Mutation::RemoveOption {
                block,
                field,
                option,
            } => {
                let mut written = table_changed(block, None);
                self.option_removed(block, field, option, &mut written)?;
                let (doc, index) = self.table_index(block)?;
                database::remove_option(doc, index, block, field, option)?;
                Ok(written)
            }
            Mutation::SetFieldKind {
                block,
                field,
                kind,
                several,
            } => {
                let (doc, index) = self.table_index(block)?;
                let found = database::choose_kind(doc, block, field)?;
                match database::set_kind(doc, index, block, field, (*kind, *several)) {
                    Err(Error::NoChange) if found => {}
                    set => set?,
                }
                let mut written = table_changed(block, None);
                self.field_retyped(block, field, &mut written)?;
                Ok(written)
            }
            Mutation::SetFieldSeveral {
                block,
                field,
                several,
                rest,
            } => {
                database::choose_kind(self.table_doc(block)?, block, field)?;
                let mut written =
                    self.write_set_several(block, field, *several, rest.as_deref())?;
                self.field_retyped(block, field, &mut written)?;
                Ok(written)
            }
            Mutation::SetFieldAddress {
                block,
                field,
                address,
            } => {
                let (doc, index) = self.table_index(block)?;
                let found = database::choose_kind(doc, block, field)?;
                match database::set_address(doc, index, block, field, *address) {
                    Err(Error::NoChange) if found => {}
                    set => set?,
                }
                let mut written = table_changed(block, None);
                self.field_retyped(block, field, &mut written)?;
                Ok(written)
            }
            Mutation::SetFieldFormat {
                block,
                field,
                format,
            } => {
                let doc = self.table_doc(block)?;
                database::choose_kind(doc, block, field)?;
                database::set_format(doc, block, field, format)?;
                Ok(table_changed(block, None))
            }
            Mutation::AddRow {
                block,
                place,
                cells,
            } => {
                let row = self.write_row(block, place.as_ref(), (cells, by_person))?;
                Ok(table_changed(block, Some(Created::Row(row))))
            }
            Mutation::AddRows { block, rows } => {
                let made: Vec<_> = rows
                    .iter()
                    .map(|cells| self.write_row(block, crate::Place::Last, (cells, by_person)))
                    .collect::<Result<_, _>>()?;
                Ok(table_changed(block, Some(Created::Rows(made))))
            }
            Mutation::SetCells { block, row, cells } => {
                self.write_cells(block, row, (cells, by_person))?;
                Ok(table_changed(block, None))
            }
            Mutation::SetRows {
                block,
                sets,
                placed,
            } => {
                for (rows, cells) in sets {
                    for row in rows {
                        self.write_cells(block, row, (cells, by_person))?;
                    }
                }
                if let Some((rows, place)) = placed {
                    let (doc, index) = self.table_index(block)?;
                    database::move_rows(doc, index, block, (rows, place.as_ref()))?;
                }
                Ok(table_changed(block, None))
            }
            Mutation::ChangeTables { tables } => self.write_change_tables(tables, by_person),
            Mutation::ImportTables {
                place,
                made,
                tables,
                ..
            } => self.write_import_tables(place.as_ref(), made, tables, by_person),
            Mutation::ChangeValues {
                block,
                row,
                cells,
                values,
            } => {
                let mut written = table_changed(block, None);
                for (field, value) in cells {
                    written.absorb(self.write_set_cell(block, row, field, value, by_person)?);
                }
                for change in values {
                    self.write_change_values(block, row, change, by_person)?;
                }
                Ok(written)
            }
            Mutation::MoveRow {
                block, row, place, ..
            } => {
                for (field, from, to) in mutation.regrouped() {
                    self.write_drag(block, row, field, from, (to, by_person))?;
                }
                let (doc, index) = self.table_index(block)?;
                database::move_row(doc, index, block, row, place.as_ref())?;
                Ok(table_changed(block, None))
            }
            Mutation::SetOutsideRow {
                block,
                row,
                state,
                left_out,
            } => self.write_outside(block, row, *state, left_out),
            Mutation::MoveRows {
                from,
                rows,
                to,
                fields,
                apart,
            } => self.write_move_rows((from, rows), to, fields, *apart),
            Mutation::RemoveRow { block, row } => {
                self.write_remove_rows(block, std::slice::from_ref(row))
            }
            Mutation::RemoveRows { block, rows } => self.write_remove_rows(block, rows),
            Mutation::SetCell {
                block,
                row,
                field,
                value,
            } => self.write_set_cell(block, row, field, value, by_person),
            Mutation::SetFirstCell { .. } => Err(Error::WrongKind),
            Mutation::RemoveView { page, view } => self.write_remove_views(page, view, view),
            Mutation::RemoveViews { page, first, last } => {
                self.write_remove_views(page, first, last)
            }
            Mutation::SetTile { page, view, tile } => self.write_tile(page, view, *tile),
            Mutation::MoveViews {
                page,
                first,
                last,
                after,
            } => self.write_move_views(page, first, last, after.as_ref()),
            Mutation::AddTab {
                page,
                view,
                after,
                setup,
            } => self.write_add_tab(page, view, after.as_ref(), setup),
            Mutation::RenameTab {
                page,
                view,
                tab,
                name,
            } => self.write_tab(page, view, tab, |setup| setup.name.clone_from(name)),
            Mutation::SetTabLayout {
                page,
                view,
                tab,
                layout,
            } => self.write_tab(page, view, tab, |setup| setup.layout = *layout),
            Mutation::SetTabGroup {
                page,
                view,
                tab,
                group,
            } => self.write_tab(page, view, tab, |setup| setup.set_group(group.as_ref())),
            Mutation::SetTabCards {
                page,
                view,
                tab,
                cards,
            } => self.write_tab(page, view, tab, |setup| setup.cards.clone_from(cards)),
            Mutation::SetTabGroupUnit {
                page,
                view,
                tab,
                unit,
            } => self.write_tab(page, view, tab, |setup| setup.group_unit = *unit),
            Mutation::SetTabWeek {
                page,
                view,
                tab,
                week,
            } => self.write_tab(page, view, tab, |setup| setup.week = *week),
            Mutation::SetTabDate {
                page,
                view,
                tab,
                date,
            } => self.write_tab(page, view, tab, |setup| setup.date.clone_from(date)),
            Mutation::SetTabSort {
                page,
                view,
                tab,
                sorts,
            } => self.write_tab(page, view, tab, |setup| setup.sorts.clone_from(sorts)),
            Mutation::SetTabFilter {
                page,
                view,
                tab,
                filters,
            } => self.write_tab_filters(page, view, tab, filters),
            Mutation::SetTabTotal {
                page,
                view,
                tab,
                field,
                total,
            } => self.write_tab(page, view, tab, |setup| {
                setup.totals.retain(|kept| kept.field != *field);
                if let Some(total) = total {
                    setup.totals.push(crate::FieldTotal {
                        field: field.clone(),
                        total: total.clone(),
                    });
                }
            }),
            Mutation::SetTabFolded {
                page,
                view,
                tab,
                folded,
            } => self.write_tab(page, view, tab, |setup| setup.folded.clone_from(folded)),
            Mutation::SetTabSubGroup {
                page,
                view,
                tab,
                group,
            } => self.write_tab(page, view, tab, |setup| setup.sub_group.clone_from(group)),
            Mutation::SetTabSubFolded {
                page,
                view,
                tab,
                folded,
            } => self.write_tab(page, view, tab, |setup| setup.sub_folded.clone_from(folded)),
            Mutation::SetTabLimit {
                page,
                view,
                tab,
                field,
                value,
                rows,
            } => self.write_tab(page, view, tab, |setup| {
                setup.set_limit(field, value, *rows)
            }),
            Mutation::SetTabEmptyGroups {
                page,
                view,
                tab,
                field,
                shown,
            } => self.write_tab(page, view, tab, |setup| {
                setup.set_empty_groups(field, *shown);
            }),
            Mutation::SetTabHidden {
                page,
                view,
                tab,
                field,
                value,
                hidden,
            } => self.write_tab(page, view, tab, |setup| {
                setup.set_hidden(field, value, *hidden)
            }),
            Mutation::MoveTab {
                page,
                view,
                tab,
                after,
            } => self.write_tabs(page, view, |doc, entry| {
                tab::move_after(doc, entry, tab, after.as_ref()).map(|()| None)
            }),
            Mutation::RemoveTab { page, view, tab } => self.write_tabs(page, view, |doc, entry| {
                tab::remove(doc, entry, tab).map(|()| None)
            }),
            Mutation::CreateAutomation { setup } => self.write_create_automation(setup),
            Mutation::SetAutomation { automation, setup } => {
                self.write_set_automation(automation, setup)
            }
            Mutation::SetAutomationOn { automation, on } => {
                self.write_automation_on(automation, *on)
            }
            Mutation::EditTemplate { template, area, id } => {
                self.write_edit_template(template, area, id.as_ref())
            }
            Mutation::SetTemplateRemoved { template, removed } => {
                self.write_template_removed(template, *removed)
            }
            Mutation::LeaveAutomationsOff { page } => self.write_leave_automations_off(page),
            Mutation::RemoveAutomation { automation } => self.write_remove_automation(automation),
            Mutation::SetAutomationRole { automation, role } => {
                self.write_automation_role(automation, role)
            }
            Mutation::CreateRole { setup } => self.write_create_role(setup),
            Mutation::SetRole { role, setup } => self.write_set_role(role, setup),
            Mutation::RemoveRole { role } => self.write_remove_role(role),
            Mutation::SetAgentRole { agent, role } => self.write_set_agent_role(agent, role),
            Mutation::ProtectTable { table, roles } => {
                self.write_protect(&Scope::Table(table.clone()), roles)
            }
            Mutation::UnprotectTable { table } => {
                self.write_unprotect(&Scope::Table(table.clone()))
            }
            Mutation::ProtectPage { page, roles } => {
                self.write_protect(&Scope::Page(page.clone()), roles)
            }
            Mutation::UnprotectPage { page } => self.write_unprotect(&Scope::Page(page.clone())),
            Mutation::ProtectSource { source, roles } => {
                self.write_protect(&Scope::Source(source.clone()), roles)
            }
            Mutation::UnprotectSource { source } => {
                self.write_unprotect(&Scope::Source(source.clone()))
            }
            Mutation::RequestAgentGrant {
                host,
                thread,
                profile,
            } => self.write_request_agent_grant(host, thread, profile),
            Mutation::AllowAgentGrant {
                host,
                thread,
                profile,
                role,
                area,
                expires,
            } => {
                let written = self.write_allow_agent_grant(
                    host,
                    thread,
                    profile,
                    role,
                    area.as_ref(),
                    &Through::Here { expires: *expires },
                )?;
                self.end_thread_checks(&agent_grant::key(host, thread));
                Ok(written)
            }
            Mutation::DenyAgentGrant { host, thread } => {
                let written = self.write_agent_grant_state(host, thread, GrantState::Denied)?;
                self.end_unlive_checks();
                Ok(written)
            }
            Mutation::UnlinkAgentGrants { link } => {
                let mut written = Written::new(Document::Workspace, Changed::Workspace);
                for grant in self.grants_over(link)? {
                    let unlinked = GrantState::Unlinked;
                    let ended =
                        self.write_agent_grant_state(&grant.host, &grant.thread, unlinked)?;
                    written.absorb(ended);
                }
                self.end_unlive_checks();
                Ok(written)
            }
            Mutation::RevokeAgentGrant { host, thread } => {
                let written = self.write_agent_grant_state(host, thread, GrantState::Revoked)?;
                self.end_unlive_checks();
                Ok(written)
            }
            Mutation::CreateCapabilities { id } => self.write_create_capabilities(id.as_ref()),
            Mutation::NewInstruction { id } => self.write_new_instruction(None, id.as_ref()),
            Mutation::NewSkill {
                name,
                description,
                by_name,
                id,
            } => self.write_new_skill(name, description, *by_name, id.as_ref()),
            Mutation::AddSkillFile {
                skill,
                path,
                page,
                code,
            } => self.write_add_skill_file(skill, path, page.as_ref(), code.as_ref()),
            Mutation::NewMcpServer { name, connects, id } => {
                self.write_new_mcp_seed(name, *connects, id.as_ref())
            }
            Mutation::RenameCapability { item, name } => self.write_rename_capability(item, name),
            Mutation::DeleteCapability { item } => self.write_delete_capability(item),
            Mutation::SetCodeText { code, text } => self.write_code_text(code, text),
            Mutation::SetSkillDescription { skill, description } => {
                self.write_skill_description(skill, description)
            }
            Mutation::SetSkillByName { skill, by_name } => {
                self.write_skill_by_name(skill, *by_name)
            }
            Mutation::CreateSet { name, id } => self.write_create_set(name, id),
            Mutation::RenameSet { set, name } => self.write_rename_set(set, name),
            Mutation::DeleteSet { set } => self.write_delete_set(set),
            Mutation::SwitchSetEntry { set, entry, on } => {
                self.write_switch_set_entry(set, entry, *on)
            }
            Mutation::SetTools { set, server, tools } => self.write_set_tools(set, server, tools),
            Mutation::SetDefaultSet { set } => self.write_default_set(set.as_ref()),
            Mutation::NewCli {
                name,
                command,
                description,
                id,
            } => self.write_new_cli(name, command, description, id),
            Mutation::EditCli {
                cli,
                name,
                command,
                description,
            } => self.write_edit_cli(cli, name, command, description),
            Mutation::DeleteCli { cli } => self.write_delete_cli(cli),
            Mutation::NewFolder { kind, name } => self.write_new_folder(*kind, name),
            Mutation::RenameFolder { folder, name } => self.write_rename_folder(folder, name),
            Mutation::DeleteFolder { folder } => self.write_delete_folder(folder),
            Mutation::MoveToFolder { item, folder } => {
                self.write_move_to_folder(item, folder.as_ref())
            }
            Mutation::SkipVersion { server, version } => self.write_skip_version(server, version),
            Mutation::StartCapabilities => self.write_start_capabilities(),
            Mutation::TakeOver {
                host,
                instructions,
                skills,
                mcp_servers,
                sets,
            } => self.write_take_over(host, (instructions, skills, mcp_servers), sets),
        }
    }

    fn write_workspace(&mut self, key: &str, value: &str) -> Result<Written, Error> {
        self.doc(&Document::Workspace)?.put(ROOT, key, value)?;
        Ok(Written::new(Document::Workspace, Changed::Workspace))
    }
}
