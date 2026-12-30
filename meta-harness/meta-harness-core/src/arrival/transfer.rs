use rusqlite::{Connection, params};

use super::AutomationTransferStatus as Status;
use crate::agents::AgentCarry;
use crate::database::{Database, failed};
use crate::hosts::{self, Access, ClientKind};

pub(crate) const PENDING: &str = "The transfer is still pending.";

pub(crate) struct Transfer {
    pub job: String,
    pub thread: String,
    pub client: String,
    pub paired: i64,
    pub access: Access,
    pub carry: AgentCarry,
}

fn check_handoff(handoff: &str) -> Result<(), String> {
    if handoff.is_empty() || handoff.trim() != handoff {
        return Err("Invalid transfer handoff.".into());
    }
    Ok(())
}

impl Transfer {
    pub fn authorized(&self, db: &Connection) -> Result<bool, String> {
        Ok(hosts::clients(db)?.iter().any(|client| {
            client.kind == ClientKind::Host
                && client.name == self.client
                && Some(client.since_ms) == u64::try_from(self.paired).ok()
                && client.access == self.access
                && self.access != Access::ReadOnly
        }))
    }

    pub fn accept(&self, db: &Connection) -> Result<Option<Status>, String> {
        check_handoff(&self.carry.handoff)?;
        if self.job.trim().is_empty() || self.job.trim() != self.job || !self.authorized(db)? {
            return Err("Invalid transfer job or sender.".into());
        }
        let payload = serde_json::to_string(&self.carry).map_err(|e| e.to_string())?;
        let fingerprint = hosts::digest(&payload);
        let same = db.found(
            "SELECT thread=?2 AND client=?3 AND paired=?4 AND access=?5 AND fingerprint=?6
             AND handoff=?7 FROM agent_transfer WHERE job=?1",
            params![
                self.job,
                self.thread,
                self.client,
                self.paired,
                self.access.as_str(),
                fingerprint,
                self.carry.handoff
            ],
            |r| r.get::<_, bool>(0),
        )?;
        match same {
            Some(false) => return Err("That transfer job belongs to another request.".into()),
            Some(true) => return status(db, &self.thread, &self.job),
            None => {}
        }
        if super::acknowledged(db, &self.thread, &self.carry.handoff)? {
            let inserted = db.changed(
                "INSERT INTO agent_transfer
                 (job, thread, handoff, client, paired, access, fingerprint, state)
                 SELECT ?1, thread, handoff, client, paired, access, fingerprint, 'replayed'
                 FROM agent_transfer WHERE thread=?2 AND handoff=?3 AND client=?4
                 AND paired=?5 AND access=?6 AND fingerprint=?7 AND state='succeeded' LIMIT 1",
                params![
                    self.job,
                    self.thread,
                    self.carry.handoff,
                    self.client,
                    self.paired,
                    self.access.as_str(),
                    fingerprint
                ],
            )?;
            if inserted != 1 {
                return Err("That handoff acknowledged a different transfer.".into());
            }
            return Ok(Some(Status::Succeeded));
        }
        idle(db, &self.thread)?;
        receipt(
            db,
            &self.thread,
            &self.carry.handoff,
            &self.client,
            self.paired,
            self.access,
        )?;
        check_arrival(db, &self.thread, &self.carry.handoff)?;
        let insert = "INSERT INTO agent_transfer
            (job, thread, handoff, client, paired, access, fingerprint, payload, state)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending')";
        db.run(
            insert,
            params![
                self.job,
                self.thread,
                self.carry.handoff,
                self.client,
                self.paired,
                self.access.as_str(),
                fingerprint,
                payload
            ],
        )?;
        Ok(None)
    }
}

pub(crate) const OTHER_SENDER: &str = "That transfer belongs to another sender.";

pub(crate) fn idle(db: &Connection, thread: &str) -> Result<(), String> {
    let pending: bool = db.one(
        "SELECT EXISTS(SELECT 1 FROM agent_transfer WHERE thread=?1 AND state='pending')",
        [thread],
        |r| r.get(0),
    )?;
    if pending {
        return Err(PENDING.into());
    }
    Ok(())
}

pub(crate) fn receipt(
    db: &Connection,
    thread: &str,
    handoff: &str,
    client: &str,
    paired: i64,
    access: Access,
) -> Result<Option<Status>, String> {
    check_handoff(handoff)?;
    let found = db.found(
        "SELECT job, client = ?3 AND paired = ?4 AND access = ?5
         FROM agent_transfer WHERE thread = ?1 AND handoff = ?2 AND state != 'replayed'
         ORDER BY rowid DESC LIMIT 1",
        params![thread, handoff, client, paired, access.as_str()],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)),
    )?;
    match found {
        Some((job, true)) => status(db, thread, &job),
        Some((_, false)) => Err(OTHER_SENDER.into()),
        None => Ok(None),
    }
}

pub(crate) fn check_arrival(
    db: &Connection,
    thread: &str,
    requested: &str,
) -> Result<Option<String>, String> {
    let unfinished = super::unfinished(db, thread)?;
    if unfinished.is_some() && handoff(db, thread)?.as_deref() != Some(requested) {
        return Err("Another handoff has unfinished work on this thread.".into());
    }
    Ok(unfinished)
}

pub(crate) fn release(db: &Connection, thread: &str, agent: &str) -> Result<(), String> {
    let tx = db.unchecked_transaction().map_err(failed)?;
    tx.run(
        "UPDATE agent_transfer SET state='failed' WHERE state='unconfirmed'
         AND job=(SELECT job FROM agent_transfer WHERE thread=?1
                  AND state NOT IN ('replayed','refused') ORDER BY rowid DESC LIMIT 1)",
        [thread],
    )?;
    super::end(&tx, agent)?;
    tx.commit().map_err(failed)
}

pub(crate) fn refuse(
    db: &Connection,
    (job, thread, handoff): (&str, &str, &str),
    client: &str,
    paired: i64,
    access: Access,
) -> Result<(), String> {
    db.run(
        "INSERT OR IGNORE INTO agent_transfer
         (job, thread, handoff, client, paired, access, fingerprint, state)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', 'refused')",
        params![job, thread, handoff, client, paired, access.as_str()],
    )
}

pub(crate) fn pending(db: &Connection) -> Result<Vec<String>, String> {
    db.all(
        "SELECT job FROM agent_transfer WHERE state='pending' ORDER BY rowid",
        [],
        |row| row.get(0),
    )
}

pub(crate) fn load(db: &Connection, job: &str) -> Result<Option<Transfer>, String> {
    type Request = (String, String, i64, String, String);
    let sql = "SELECT thread, client, paired, access, payload FROM agent_transfer
               WHERE job=?1 AND state='pending'";
    let row: Option<Request> = db.found(sql, [job], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
    })?;
    let Some((thread, client, paired, mode, payload)) = row else {
        return Ok(None);
    };
    let access = Access::parse(&mode).ok_or("Unknown transfer access.")?;
    let carry = serde_json::from_str(&payload).map_err(|_| "Unreadable transfer request.")?;
    Ok(Some(Transfer {
        job: job.into(),
        thread,
        client,
        paired,
        access,
        carry,
    }))
}

pub(crate) fn finish(db: &Connection, job: &str, state: Status) -> Result<(), String> {
    let state = match state {
        Status::Succeeded => "succeeded",
        Status::Failed => "failed",
        Status::Unconfirmed => "unconfirmed",
        Status::Pending => return Err(PENDING.into()),
    };
    if db.changed(
        "UPDATE agent_transfer SET state=?2,payload=NULL WHERE job=?1 AND state='pending'",
        [job, state],
    )? != 1
    {
        return Err("The transfer job was not pending.".into());
    }
    Ok(())
}

pub(crate) fn handoff(db: &Connection, thread: &str) -> Result<Option<String>, String> {
    db.found(
        "SELECT handoff FROM agent_transfer WHERE thread=?1 AND state NOT IN ('replayed','refused')
         ORDER BY rowid DESC LIMIT 1",
        [thread],
        |r| r.get(0),
    )
}

pub(crate) fn job(db: &Connection, thread: &str, handoff: &str) -> Result<Option<String>, String> {
    db.found(
        "SELECT job FROM agent_transfer WHERE thread=?1 AND handoff=?2 AND state!='replayed'
         ORDER BY rowid DESC LIMIT 1",
        [thread, handoff],
        |r| r.get(0),
    )
}

pub(crate) fn status(db: &Connection, thread: &str, job: &str) -> Result<Option<Status>, String> {
    let state: Option<String> = db.found(
        "SELECT state FROM agent_transfer WHERE thread=?1 AND job=?2",
        [thread, job],
        |r| r.get(0),
    )?;
    Ok(match state.as_deref() {
        Some("pending") => Some(Status::Pending),
        Some("succeeded" | "replayed") => Some(Status::Succeeded),
        Some("failed" | "refused") => Some(Status::Failed),
        Some("unconfirmed") => Some(Status::Unconfirmed),
        None => None,
        _ => return Err("Unknown transfer status.".into()),
    })
}
