use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::Value;

use crate::config::{
    Action, ApplyReport, BlockState, Blocks, Catalog, Choices, Current, Follows, HostSets,
    LogEntry, MAX_ENTRIES, MAX_SUMMARY, Managed, Proposal, Proposed, Sets, Submission, ValueKind,
    Versions, apply, check_blocks, check_change, check_size, check_text, desired, diff_blocks,
    instance_homes, json, sets, shared, tools, values, versions,
};
use crate::database::{Database, failed};
use crate::thread_sets::{self, Binding, Offered};
use crate::{CarriedTools, ToolChanges};

const SCHEMA: &str = "
CREATE TABLE revision (number INTEGER PRIMARY KEY, blocks TEXT NOT NULL);
CREATE TABLE proposal (
    number INTEGER PRIMARY KEY, summary TEXT NOT NULL, proposed TEXT NOT NULL,
    client TEXT NOT NULL, at_ms INTEGER NOT NULL);
CREATE TABLE log (
    number INTEGER PRIMARY KEY AUTOINCREMENT, at_ms INTEGER NOT NULL, client TEXT NOT NULL,
    action TEXT NOT NULL, proposal INTEGER NOT NULL, revision INTEGER);
INSERT INTO revision (number, blocks) VALUES (0, '{}');
";

const VERSION: i64 = 4;

const TABLES: [&str; 4] = ["revision", "proposal", "log", "stored_block"];

#[cfg(test)]
pub(crate) type Meanwhile = Box<dyn FnMut(&Connection) + Send>;

pub(crate) struct Store {
    db: Mutex<Connection>,
    reconciled: AtomicBool,
    #[cfg(test)]
    pub(crate) meanwhile: Mutex<Option<Meanwhile>>,
}

pub(crate) fn has_this_form(db: &Connection) -> rusqlite::Result<bool> {
    let form: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let mut fresh = Connection::open_in_memory()?;
    if form != VERSION || Store::create(&mut fresh).is_err() {
        return Ok(false);
    }
    if tools::legacy(db)? {
        fresh.execute_batch("ALTER TABLE managed_tool DROP COLUMN target")?;
    }
    if values::legacy(db)? {
        fresh.execute_batch(
            "ALTER TABLE mcp_value RENAME COLUMN source TO target;
             ALTER TABLE mcp_value ADD COLUMN value TEXT NOT NULL;",
        )?;
    }
    Ok(parts(&fresh)?.is_subset(&parts(db)?))
}

fn parts(db: &Connection) -> rusqlite::Result<BTreeSet<String>> {
    db.prepare(
        "SELECT json_array(s.type, s.name, c.name, c.type, c.[notnull], c.dflt_value, c.pk)
         FROM sqlite_schema s LEFT JOIN pragma_table_info(s.name) c",
    )?
    .query_map([], |row| row.get(0))?
    .collect()
}

pub(crate) fn refused(path: &Path, home: &Path) -> String {
    format!(
        "This version of Meta-Harness cannot open {} and changed nothing: move the folder {} aside \
         with its T3 data after stopping Meta-Harness with `meta service uninstall`, or keep using \
         the version that wrote it.",
        path.display(),
        home.display()
    )
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut db = Connection::open(path).map_err(failed)?;
        let empty = "SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema)";
        if db.query_row(empty, [], |row| row.get(0)).map_err(failed)? {
            Self::create(&mut db)?;
        } else if !has_this_form(&db).map_err(failed)? {
            return Err(refused(path, path.parent().unwrap_or(path)));
        }
        values::forget_local_values(&db)?;
        if tools::legacy(&db).map_err(failed)? {
            let tx = db.transaction().map_err(failed)?;
            tools::upgrade(&tx, &current(&tx)?.blocks)?;
            tx.commit().map_err(failed)?;
        }
        Ok(Self {
            db: Mutex::new(db),
            reconciled: AtomicBool::new(true),
            #[cfg(test)]
            meanwhile: Mutex::default(),
        })
    }

    fn create(db: &mut Connection) -> Result<(), String> {
        let mut triggers = String::new();
        for table in TABLES {
            for verb in ["UPDATE", "DELETE"] {
                triggers.push_str(&format!(
                    "CREATE TRIGGER {table}_no_{verb} BEFORE {verb} ON {table} \
                     BEGIN SELECT RAISE(ABORT, '{table} rows never change'); END;\n"
                ));
            }
        }
        let tx = db.transaction().map_err(failed)?;
        tx.execute_batch(&format!(
            "{SCHEMA} {} {} {} {} {} {} {} {} {} {} {} {} {} {}",
            crate::hosts::SCHEMA,
            crate::agents::SCHEMA,
            crate::arrival::SCHEMA,
            crate::routines::SCHEMA,
            values::SCHEMA,
            desired::SCHEMA,
            sets::SCHEMA,
            instance_homes::SCHEMA,
            shared::SCHEMA,
            tools::SCHEMA,
            versions::SCHEMA,
            crate::instruction_sources::SCHEMA,
            thread_sets::SCHEMA,
            crate::unfinished_moves::SCHEMA
        ))
        .map_err(failed)?;
        tx.pragma_update(None, "user_version", VERSION)
            .map_err(failed)?;
        tx.execute_batch(&triggers).map_err(failed)?;
        tx.commit().map_err(failed)
    }

    pub fn reconciled(&self) -> bool {
        self.reconciled.load(Ordering::SeqCst)
    }

    pub fn set_reconciled(&self, reconciled: bool) {
        self.reconciled.store(reconciled, Ordering::SeqCst);
    }

    pub(crate) fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        let db = crate::util::lock(&self.db);
        #[cfg(test)]
        if let Some(meanwhile) = &mut *crate::util::lock(&self.meanwhile) {
            meanwhile(&db);
        }
        db
    }

    pub fn current(&self) -> Result<Current, String> {
        current(&self.db())
    }

    pub fn current_in(&self, settings: &Value) -> Result<Current, String> {
        current_with(&self.db(), Some(settings))
    }

    pub fn observe(&self, settings: &Value) -> Result<(), String> {
        if settings["mcpServers"].is_object() {
            let mut db = self.db();
            let tx = db.transaction().map_err(failed)?;
            let held = tools::load(&tx)?;
            for (name, recorded) in held.servers {
                if !recorded.is_empty() && tools::target(&settings["mcpServers"][&name]) != recorded
                {
                    tx.run(
                        "DELETE FROM managed_tool WHERE kind='mcp_server' AND name=?1",
                        [name],
                    )?;
                }
            }
            tx.commit().map_err(failed)?;
        }
        Ok(())
    }

    pub fn confirm_values(
        &self,
        settings: &Value,
        only: Option<&str>,
        mut managed: Managed,
    ) -> Result<(), String> {
        let mut db = self.db();
        let tx = db.transaction().map_err(failed)?;
        let catalog = catalog(&tx)?;
        if !settings["mcpServers"].is_object() && !catalog.values.is_empty() {
            return Err("T3 did not report its MCP servers.".to_owned());
        }
        let present = catalog
            .values
            .present(&catalog.blocks, &catalog.managed, settings);
        catalog.values.confirm(&tx, &present, only)?;
        managed.observe(settings);
        tools::save(&tx, &managed)?;
        tx.commit().map_err(failed)
    }

    pub fn remember_key(&self, server: &str, kind: ValueKind, key: &str) -> Result<(), String> {
        let db = self.db();
        values::remember(&db, &current(&db)?.blocks, server, kind, key)
    }

    pub fn versions(&self) -> Result<Versions, String> {
        let db = self.db();
        versions::report(&db, &current(&db)?.blocks)
    }

    pub fn check_versions(&self, on: bool) -> Result<(), String> {
        versions::switch(&self.db(), on)
    }

    pub fn sets(&self) -> Result<HostSets, String> {
        let db = self.db();
        Ok(HostSets {
            follows: desired::follows(&db)?,
            sets: sets::load(&db)?,
        })
    }

    pub fn takes_sets(&self) -> Result<bool, String> {
        Ok(self.sets()?.sets.is_some())
    }

    pub fn catalog(&self) -> Result<Catalog, String> {
        catalog(&self.db())
    }

    pub fn offered(&self) -> Result<Offered, String> {
        offered(&self.db())
    }

    pub(crate) fn offered_to(&self, thread: &str) -> Result<(Offered, Option<Binding>), String> {
        let db = self.db();
        Ok((offered(&db)?, thread_sets::bound(&db, thread)?))
    }

    pub(crate) fn offered_after(&self, thread: &str) -> Result<(Offered, Option<Binding>), String> {
        let db = self.db();
        Ok((offered(&db)?, thread_sets::earlier(&db, thread)?))
    }

    pub(crate) fn gives_nothing(&self, thread: &str) -> Result<bool, String> {
        Ok(!self.takes_sets()? && thread_sets::earlier(&self.db(), thread)?.is_none())
    }

    pub(crate) fn rebind(
        &self,
        thread: &str,
        next: impl FnOnce(&Offered, Option<&Binding>) -> Result<Option<Binding>, String>,
    ) -> Result<Option<Binding>, String> {
        let mut db = self.db();
        let tx = db.transaction().map_err(failed)?;
        let earlier = thread_sets::earlier(&tx, thread)?;
        let binding = next(&offered(&tx)?, earlier.as_ref())?;
        thread_sets::set(&tx, thread, binding.as_ref())?;
        tx.commit().map_err(failed)?;
        Ok(binding)
    }

    pub(crate) fn arrive(
        &self,
        thread: &str,
        turn: u64,
        mut carried: CarriedTools,
        adopting: bool,
    ) -> Result<Option<Binding>, String> {
        let mut db = self.db();
        let tx = db.transaction().map_err(failed)?;
        let (blocks, follows) = (current(&tx)?.blocks, desired::follows(&tx)?);
        let offered = offered(&tx)?;
        let ToolChanges { skills, servers } = &mut carried.changes;
        carried.ceilings.hold_missed(servers, &offered.servers);
        skills.retain(|name, _| blocks.skills.contains_key(name));
        servers.retain(|name, _| blocks.mcp_servers.contains_key(name));
        let workspace = follows.as_ref().map(|follows| follows.workspace.as_str());
        if !carried.assumed {
            thread_sets::drop_assumed(&tx, thread)?;
        }
        let given = thread_sets::take_given(&tx, thread)?;
        let own = thread_sets::bound(&tx, thread)?.is_some();
        if let Some(copy) = thread_sets::earlier(&tx, thread)?.filter(|_| !own) {
            carried.ceilings.extend(copy.ceilings);
        }
        thread_sets::drop_copy(&tx, thread)?;
        thread_sets::arrive(&tx, &offered, workspace, thread, turn, carried)?;
        let bound = thread_sets::bound(&tx, thread)?;
        if adopting && !own {
            thread_sets::mark_copy(&tx, thread, given.as_deref())?;
        }
        tx.commit().map_err(failed)?;
        Ok(bound)
    }

    pub fn hold(&self, managed: &Managed) -> Result<(), String> {
        let mut db = self.db();
        let tx = db.transaction().map_err(failed)?;
        tools::save(&tx, managed)?;
        tx.commit().map_err(failed)
    }

    fn settle<T>(
        &self,
        recorded: Result<T, String>,
        restore: impl FnOnce() -> Result<(), String>,
    ) -> Result<T, String> {
        match recorded {
            Ok(value) => {
                self.set_reconciled(true);
                Ok(value)
            }
            Err(error) => Err(match restore() {
                Ok(()) => {
                    self.set_reconciled(true);
                    error
                }
                Err(restore) => {
                    self.set_reconciled(false);
                    format!("{error}. The harness homes could not be restored: {restore}")
                }
            }),
        }
    }

    pub fn propose(&self, client: &str, summary: &str, proposed: Proposed) -> Result<u64, String> {
        self.file_proposal(client, summary, |revision| match proposed {
            Proposed::Changes(changes) => Submission {
                reviewed_import: None,
                changes,
                sources: Default::default(),
            }
            .checked(revision),
            Proposed::Restore(_) => Ok(proposed),
            Proposed::Sourced { .. } => Err("The host supplies the base revision.".to_owned()),
        })
    }

    pub fn submit(
        &self,
        client: &str,
        summary: &str,
        submission: Submission,
    ) -> Result<u64, String> {
        self.file_proposal(client, summary, |revision| submission.checked(revision))
    }

    fn file_proposal(
        &self,
        client: &str,
        summary: &str,
        build: impl FnOnce(u64) -> Result<Proposed, String>,
    ) -> Result<u64, String> {
        let mut db = self.db();
        let tx = db.transaction().map_err(failed)?;
        let base = current(&tx)?;
        let proposed = build(base.revision)?;
        let next = match &proposed {
            Proposed::Changes(changes) | Proposed::Sourced { changes, .. } => {
                if changes.len() > MAX_ENTRIES {
                    return Err(format!("A proposal holds at most {MAX_ENTRIES} changes."));
                }
                changes.iter().try_for_each(check_change)?;
                let mut blocks = base.blocks.clone();
                changes
                    .iter()
                    .cloned()
                    .for_each(|change| apply(&mut blocks, change));
                blocks
            }
            Proposed::Restore(revision) => blocks_of(&tx, *revision)?
                .ok_or_else(|| format!("There is no revision {revision}."))?,
        };
        if matches!(proposed, Proposed::Sourced { .. }) {
            crate::config::check_capacity(&next)?;
            proposed.check_import(&base, &next)?;
        }
        if next == base.blocks {
            return Err(format!(
                "The proposal would not change revision {}.",
                base.revision
            ));
        }
        let number = file(&tx, client, summary, &proposed)?;
        tx.commit().map_err(failed)?;
        Ok(number)
    }

    pub fn follows(&self) -> Result<Option<Follows>, String> {
        desired::follows(&self.db())
    }

    pub fn follow(&self, follows: &Follows) -> Result<(), String> {
        desired::check(follows, &Choices::default())?;
        desired::follow(&self.db(), follows)
    }

    pub fn compare(
        &self,
        workspace: &str,
        wanted: &Blocks,
        settings: Option<&Value>,
    ) -> Result<ApplyReport, String> {
        check_blocks(wanted)?;
        let db = self.db();
        desired::followed(&db, workspace)?;
        let base = current_with(&db, settings)?;
        let baseline = desired::baseline(&db, workspace)?;
        let deleted = desired::deleted(&db, workspace)?;
        let before = (&baseline, &deleted);
        let plan = desired::plan(&base.blocks, before, wanted, &Choices::default());
        let deletes = values::deletes(&base, wanted);
        Ok(plan.report(base.revision, base.values, &deletes, || BlockState::Pending))
    }

    pub fn apply_placed(
        &self,
        workspace: &Follows,
        wanted: &Blocks,
        sets: Option<&Sets>,
        choices: &Choices,
        write: impl Fn(&Blocks) -> Result<(), String>,
        settings: Option<&Value>,
    ) -> Result<ApplyReport, String> {
        desired::check(workspace, choices)?;
        check_blocks(wanted)?;
        sets.map_or(Ok(()), |sets| sets::check(sets, wanted))?;
        let mut db = self.db();
        let tx = db.transaction().map_err(failed)?;
        desired::followed(&tx, &workspace.workspace)?;
        let base = current_with(&tx, settings)?;
        let deletes = values::deletes(&base, wanted);
        let previous = sets::load(&tx)?;
        choices.check_seen(&base.blocks, &deletes)?;
        let baseline = desired::baseline(&tx, &workspace.workspace)?;
        let deleted = desired::deleted(&tx, &workspace.workspace)?;
        let before = (&baseline, &deleted);
        let plan = desired::plan(&base.blocks, before, wanted, choices);
        check_size(&plan.target)?;
        let same = previous
            .as_ref()
            .filter(|old| old.workspace().is_none_or(|id| id == workspace.workspace));
        let mut reconciled = sets.cloned();
        if let Some(new) = &mut reconciled {
            let held = &plan.target.mcp_servers;
            let placed = |name: &String| held.get(name) == wanted.mcp_servers.get(name);
            if let Some(old) = same {
                let old = &old.server_ids;
                let bound = values::load(&tx)?.keys(&base.blocks);
                for (name, id) in &new.server_ids {
                    if !base.blocks.mcp_servers.contains_key(name) || old.get(name) == Some(id) {
                        continue;
                    }
                    let replaced = placed(name)
                        && bound.contains_key(name)
                        && (old.contains_key(name) || old.values().any(|was| was == id));
                    let displaced = bound
                        .keys()
                        .any(|from| old.get(from) == Some(id) && !held.contains_key(from));
                    if replaced || displaced {
                        return Err("Apply this change in two steps, first freeing the MCP server name and then reusing it.".to_owned());
                    }
                }
            }
            new.server_ids.retain(|name, _| placed(name));
            if let Some(old) = same {
                for (name, id) in &old.server_ids {
                    if held.contains_key(name) {
                        new.server_ids
                            .entry(name.clone())
                            .or_insert_with(|| id.clone());
                    }
                }
            }
        }
        let requested = sets;
        let sets = reconciled.as_ref();
        desired::follow(&tx, workspace)?;
        let rename = same.zip(sets).map(|(old, new)| [old, new]);
        values::prune(&tx, [&base.blocks, &plan.target], rename)?;
        if let Some(settings) = settings {
            let mut next = Catalog {
                blocks: plan.target.clone(),
                ..catalog(&tx)?
            };
            let refused = next.placed_in(settings).refused;
            if let Some(reason) = next.values.renamed().find_map(|name| refused.get(name)) {
                return Err(reason.clone());
            }
        }
        if let Some(before) = previous {
            let after = sets.unwrap_or(&before);
            let left = before
                .workspace()
                .filter(|left| after.workspace() != Some(*left));
            let placed = left.map(|left| desired::baseline(&tx, left)).transpose()?;
            let placed = placed.as_ref().unwrap_or(&baseline);
            let blocks = [placed, &base.blocks, &plan.target];
            thread_sets::follow(&tx, [&before, after], blocks, requested)?;
        }
        desired::set_baseline(&tx, &workspace.workspace, &plan, wanted)?;
        if let Some(sets) = sets {
            let before = desired::sent(&tx, &workspace.workspace)?;
            let sent = sets.sent.clone();
            let sent = sent.map(|sent| sent.taken(&plan, before.as_ref()));
            desired::set_sent(&tx, &workspace.workspace, sent.as_ref())?;
            sets::save(
                &tx,
                &Sets {
                    sent,
                    ..sets.clone()
                },
            )?;
        }
        if plan.target == base.blocks {
            if !self.reconciled() {
                write(&base.blocks)?;
                self.set_reconciled(true);
            }
            tx.commit().map_err(failed)?;
            return Ok(plan.report(base.revision, base.values, &deletes, || BlockState::Applied));
        }
        let client = format!("Workspace {}", workspace.name);
        let changes = diff_blocks(&plan.target, &base.blocks)
            .into_iter()
            .map(|difference| difference.change)
            .collect();
        let summary = format!("Apply the Workspace {}", workspace.name);
        let recorded = file(&tx, &client, &summary, &Proposed::Changes(changes))
            .and_then(|number| record(&tx, &client, number, base.revision, &plan.target, &write))
            .and_then(|current| tx.commit().map_err(failed).map(|()| current));
        Ok(match self.settle(recorded, || write(&base.blocks)) {
            Ok(current) => plan.report(current.revision, current.values, &deletes, || {
                BlockState::Applied
            }),
            Err(error) => plan.report(base.revision, base.values, &deletes, || {
                BlockState::Failed(error.clone())
            }),
        })
    }

    pub fn pending(&self) -> Result<Vec<Proposal>, String> {
        let db = self.db();
        db.all(
            "SELECT number, summary, proposed, client, at_ms FROM proposal \
             WHERE number NOT IN (SELECT proposal FROM log WHERE action != 'proposed') \
             ORDER BY number",
            [],
            |row| {
                let (number, summary, client, at_ms) =
                    (row.get(0)?, row.get(1)?, row.get(3)?, row.get(4)?);
                Ok(parse(&row.get::<_, String>(2)?).map(|proposed| Proposal {
                    number: count(number),
                    summary,
                    proposed,
                    client,
                    at_ms: count(at_ms),
                }))
            },
        )?
    }

    pub fn approve(
        &self,
        client: &str,
        number: u64,
        write: impl Fn(&Blocks) -> Result<(), String>,
    ) -> Result<Current, String> {
        self.approve_reviewed(client, number, None, write)
    }

    pub fn approve_reviewed(
        &self,
        client: &str,
        number: u64,
        reviewed: Option<(u64, &str)>,
        write: impl Fn(&Blocks) -> Result<(), String>,
    ) -> Result<Current, String> {
        let mut db = self.db();
        let tx = db.transaction().map_err(failed)?;
        let mut proposed: Proposed = parse(&undecided(&tx, number)?)?;
        let base = current(&tx)?;
        let current = match reviewed {
            Some((revision, digest)) => revision == base.revision && digest == proposed.digest(),
            None => match &proposed {
                Proposed::Sourced { base_revision, .. } => *base_revision == base.revision,
                Proposed::Changes(changes) => {
                    let filed = filed_at(&tx, number)?;
                    !changes
                        .iter()
                        .any(|c| matches!(c, crate::Change::Skill { .. }))
                        && (filed == base.revision || untouched(&tx, filed, &base.blocks, changes)?)
                }
                Proposed::Restore(_) => filed_at(&tx, number)? == base.revision,
            },
        };
        if !current {
            return Err(
                "The proposal or revision changed. Review it again before approving.".to_owned(),
            );
        }
        let blocks = match &mut proposed {
            Proposed::Changes(changes) | Proposed::Sourced { changes, .. } => {
                let mut blocks = base.blocks.clone();
                for change in changes.drain(..) {
                    apply(&mut blocks, change);
                }
                check_size(&blocks)?;
                proposed.check_import(&base, &blocks)?;
                blocks
            }
            Proposed::Restore(revision) => {
                blocks_of(&tx, *revision)?.ok_or("The revision to restore is gone.")?
            }
        };
        values::prune(&tx, [&base.blocks, &blocks], None)?;
        let recorded = record(&tx, client, number, base.revision, &blocks, &write)
            .and_then(|current| tx.commit().map_err(failed).map(|()| current));
        self.settle(recorded, || write(&base.blocks))
    }

    pub fn reject(&self, client: &str, number: u64) -> Result<(), String> {
        let mut db = self.db();
        let tx = db.transaction().map_err(failed)?;
        undecided(&tx, number)?;
        log(&tx, now_ms(), client, Action::Rejected, number, None)?;
        tx.commit().map_err(failed)
    }

    pub fn log(&self) -> Result<Vec<LogEntry>, String> {
        let db = self.db();
        db.all(
            "SELECT number, at_ms, client, action, proposal, revision FROM log ORDER BY number",
            [],
            |row| {
                let (number, at_ms, client) = (row.get(0)?, row.get(1)?, row.get(2)?);
                let (action, proposal): (String, _) = (row.get(3)?, row.get(4)?);
                let revision: Option<i64> = row.get(5)?;
                Ok(parse(&format!("\"{action}\"")).map(|action| LogEntry {
                    number: count(number),
                    at_ms: count(at_ms),
                    client,
                    action,
                    proposal: count(proposal),
                    revision: revision.map(count),
                }))
            },
        )?
    }
}

fn file(tx: &Connection, client: &str, summary: &str, proposed: &Proposed) -> Result<u64, String> {
    check_text("The summary", summary, MAX_SUMMARY)?;
    let at = now_ms();
    tx.run(
        "INSERT INTO proposal (summary, proposed, client, at_ms) VALUES (?1, ?2, ?3, ?4)",
        params![summary, json(proposed), client, sql(at)],
    )?;
    let number = u64::try_from(tx.last_insert_rowid()).map_err(|e| e.to_string())?;
    log(tx, at, client, Action::Proposed, number, None)?;
    Ok(number)
}

fn record(
    tx: &Connection,
    client: &str,
    proposal: u64,
    base: u64,
    blocks: &Blocks,
    write: impl Fn(&Blocks) -> Result<(), String>,
) -> Result<Current, String> {
    write(blocks)?;
    let revision = base + 1;
    tx.run(
        "INSERT INTO revision (number, blocks) VALUES (?1, ?2)",
        params![sql(revision), shared::save(tx, blocks)?],
    )?;
    log(
        tx,
        now_ms(),
        client,
        Action::Approved,
        proposal,
        Some(revision),
    )?;
    Ok(Current {
        revision,
        blocks: blocks.clone(),
        values: values::load(tx)?.keys(blocks),
        sets: followed_sets(tx)?,
    })
}

fn followed_sets(db: &Connection) -> Result<Option<Sets>, String> {
    let (sets, follows) = (sets::load(db)?, desired::follows(db)?);
    let (Some(sets), Some(follows)) = (&sets, follows) else {
        return Ok(sets);
    };
    Ok(Some(Sets {
        sent: desired::sent(db, &follows.workspace)?,
        ..sets.clone()
    }))
}

pub(crate) fn current(db: &Connection) -> Result<Current, String> {
    current_with(db, None)
}

fn current_with(db: &Connection, settings: Option<&Value>) -> Result<Current, String> {
    let (revision, blocks): (i64, String) = db.one(
        "SELECT number, blocks FROM revision ORDER BY number DESC LIMIT 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let blocks = shared::load(db, &blocks)?;
    let mut values = values::load(db)?;
    if let Some(settings) = settings {
        values = values.present(&blocks, &tools::load(db)?, settings);
    }
    Ok(Current {
        revision: count(revision),
        values: values.keys(&blocks),
        sets: followed_sets(db)?,
        blocks,
    })
}

fn catalog(db: &Connection) -> Result<Catalog, String> {
    let Current { blocks, sets, .. } = current(db)?;
    let values = values::load(db)?;
    Ok(Catalog {
        blocks,
        values,
        sets: sets.is_some(),
        managed: tools::load(db)?,
    })
}

fn offered(db: &Connection) -> Result<Offered, String> {
    let Current { blocks, sets, .. } = current(db)?;
    let ceilings = thread_sets::host_ceilings(db)?;
    Ok(Offered::of(sets, &blocks, tools::load(db)?, ceilings))
}

fn blocks_of(db: &Connection, revision: u64) -> Result<Option<Blocks>, String> {
    db.found(
        "SELECT blocks FROM revision WHERE number = ?1",
        [sql(revision)],
        |row| row.get::<_, String>(0),
    )?
    .map(|text| shared::load(db, &text))
    .transpose()
}

fn filed_at(db: &Connection, number: u64) -> Result<u64, String> {
    db.one(
        "SELECT COALESCE((SELECT revision FROM log WHERE number < filed.number \
         AND revision IS NOT NULL ORDER BY number DESC LIMIT 1), 0) \
         FROM log AS filed WHERE proposal = ?1 AND action = 'proposed'",
        [sql(number)],
        |row| row.get(0),
    )
    .map(count)
}

fn untouched(
    db: &Connection,
    filed: u64,
    now: &Blocks,
    changes: &[crate::Change],
) -> Result<bool, String> {
    let before = blocks_of(db, filed)?.ok_or("The proposal's revision is gone.")?;
    Ok(changes.iter().all(|change| match change {
        crate::Change::Instruction { name, .. } => {
            before.instructions.get(name) == now.instructions.get(name)
        }
        crate::Change::McpServer { name, .. } => {
            before.mcp_servers.get(name) == now.mcp_servers.get(name)
        }
        crate::Change::Skill { .. } => false,
    }))
}

fn undecided(db: &Connection, number: u64) -> Result<String, String> {
    let proposed: String = db
        .found(
            "SELECT proposed FROM proposal WHERE number = ?1",
            [sql(number)],
            |row| row.get(0),
        )?
        .ok_or_else(|| format!("There is no proposal {number}."))?;
    let decided: bool = db.one(
        "SELECT EXISTS (SELECT 1 FROM log WHERE proposal = ?1 AND action != 'proposed')",
        [sql(number)],
        |row| row.get(0),
    )?;
    if decided {
        return Err(format!("Proposal {number} was already decided."));
    }
    Ok(proposed)
}

fn log(
    db: &Connection,
    at: u64,
    client: &str,
    action: Action,
    proposal: u64,
    revision: Option<u64>,
) -> Result<(), String> {
    let action = json(&action);
    db.run(
        "INSERT INTO log (at_ms, client, action, proposal, revision) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            sql(at),
            client,
            action.trim_matches('"'),
            sql(proposal),
            revision.map(sql)
        ],
    )
}

pub(crate) fn create_private_dir(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path)
        .map_err(|e| format!("Could not create {}: {e}", path.display()))?;
    crate::platform::owner_only(path, true)
}

pub(crate) fn write_private(path: &Path, text: &str) -> Result<(), String> {
    crate::platform::write_atomic(path, text.as_bytes(), true)
        .map_err(|e| format!("Could not write {}: {e}", path.display()))
}

pub(crate) fn sql(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(crate) fn count(value: i64) -> u64 {
    u64::try_from(value).unwrap_or_default()
}

pub(crate) fn parse<T: for<'a> Deserialize<'a>>(text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|e| format!("The Meta-Harness store is damaged: {e}"))
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
