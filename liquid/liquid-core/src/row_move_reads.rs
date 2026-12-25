use std::collections::HashSet;

use crate::agent::unreadable;
use crate::row_move::{fits, has_room};
use crate::store::Store;
use crate::{Actor, BlockId, Cell, Error, Field, FieldKind, FieldMove, Mutation};
use crate::{Permission, RowId, Workspace};

#[derive(Clone, Copy, PartialEq)]
enum Named {
    Shown,
    Withheld,
    Gone,
}

impl<S: Store> Workspace<S> {
    pub(crate) fn check_named(
        &mut self,
        proposer: &Permission,
        mutation: &Mutation,
    ) -> Result<(), Error> {
        match self.named_by(proposer, mutation)? {
            Named::Shown => Ok(()),
            Named::Withheld | Named::Gone => Err(unreadable()),
        }
    }

    pub(crate) fn proposer_rights(&mut self, proposer: &Actor) -> Result<Permission, Error> {
        let Actor::Agent { profile, .. } = proposer else {
            return Ok(Permission::Owner);
        };
        match self.authority(proposer) {
            Err(Error::NoGrant) => Ok(Permission::Role(self.agent_role(profile)?)),
            known => known,
        }
    }

    pub(crate) fn check_still_named(
        &mut self,
        proposer: &Actor,
        mutation: &Mutation,
    ) -> Result<(), Error> {
        let named = matches!(
            mutation,
            Mutation::MoveRows { .. } | Mutation::StartPagesAgain { .. }
        );
        if !named || !matches!(proposer, Actor::Agent { .. }) {
            return Ok(());
        }
        let reader = self.proposer_rights(proposer)?;
        if let Mutation::StartPagesAgain {
            block, template, ..
        } = mutation
        {
            return self.check_still_read(&reader, block, template.as_ref());
        }
        match self.named_by(&reader, mutation)? {
            Named::Withheld => Err(Error::Refused(
                "This move would write a name into the row that its agent may not read. \
                 Deny it and move the row yourself."
                    .into(),
            )),
            Named::Shown | Named::Gone => Ok(()),
        }
    }

    pub(crate) fn told_title(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        row: &RowId,
    ) -> Result<Option<String>, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let hidden = self.hidden_fields(reader, table, &database, &[])?;
        if database
            .title()
            .is_some_and(|title| hidden.contains(&title.id))
        {
            return Ok(None);
        }
        let title = self.shown_title(reader, table, row)?;
        Ok(Some(title).filter(|title| !title.is_empty()))
    }

    fn named_by(&mut self, reader: &Permission, mutation: &Mutation) -> Result<Named, Error> {
        let Mutation::MoveRows {
            from,
            rows,
            to,
            fields,
            ..
        } = mutation
        else {
            return Ok(Named::Shown);
        };
        if matches!(reader, Permission::Owner) {
            return Ok(Named::Shown);
        }
        let (Some(source), Some(target)) = (self.database(from)?, self.database(to)?) else {
            return Ok(Named::Shown);
        };
        let hidden = self.hidden_fields(reader, from, &source, &[])?;
        let title = source.title().map(|title| &title.id);
        let mut found = Named::Shown;
        let links = |field: &&Field| field.kind == FieldKind::Link;
        for field in source.fields.iter().filter(links) {
            let how = fields.iter().find(|(known, _)| *known == field.id);
            let into = match how.map(|(_, how)| how) {
                _ if title == Some(&field.id) => target.title().filter(|into| fits(field, into)),
                Some(FieldMove::Into { field: into, .. }) => target.field(into).ok(),
                Some(FieldMove::Add) => Some(field),
                Some(FieldMove::LeaveOut) => continue,
                Some(FieldMove::Page) | None => None,
            };
            let written = into.filter(|into| into.kind == FieldKind::Link);
            let always = written.is_none_or(|into| field.several && !into.several);
            let hidden = hidden.contains(&field.id);
            if always && hidden {
                return Ok(Named::Withheld);
            }
            let (_, index) = self.table_index(from)?;
            let mut linked = HashSet::new();
            for row in rows {
                if let Some(Cell::Links(held)) = index
                    .cells(row)
                    .and_then(|cells| cells.get(field.id.as_str()))
                    && (always || written.is_some_and(|into| !has_room(into, held.len())))
                {
                    linked.extend(held.iter().cloned());
                }
            }
            if hidden && !linked.is_empty() {
                return Ok(Named::Withheld);
            }
            if let Some(table) = &field.link {
                match self.shown_links(reader, table, linked)? {
                    Named::Shown => {}
                    Named::Withheld => return Ok(Named::Withheld),
                    Named::Gone => found = Named::Gone,
                }
            }
        }
        Ok(found)
    }

    fn shown_links(
        &mut self,
        reader: &Permission,
        table: &BlockId,
        linked: HashSet<RowId>,
    ) -> Result<Named, Error> {
        let mut found = Named::Shown;
        let mut readable: Vec<(BlockId, bool)> = Vec::new();
        for row in linked {
            let (there, now) = self.living(table, &row)?;
            if !self.row_lives(&(there.clone(), now))? {
                found = Named::Gone;
                continue;
            }
            let known = readable.iter().find(|(known, _)| *known == there);
            let shown = match known {
                Some((_, shown)) => *shown,
                None => {
                    let shown = self.shows_table(reader, &there)?;
                    readable.push((there, shown));
                    shown
                }
            };
            if !shown {
                return Ok(Named::Withheld);
            }
        }
        Ok(found)
    }
}
