use rusqlite::Connection;

use super::AutomationTransferStatus as Status;
use crate::agents::AgentCarry;
use crate::config::json;
use crate::database::{Database, failed};
use crate::hosts::{self, Access, ClientKind};
use crate::store::parse;

pub(crate) const PENDING: &str = "The transfer is still pending.";

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Sender {
    pub client: String,
    pub paired: i64,
    pub access: Access,
}

pub(crate) struct Transfer {
    pub job: String,
    pub thread: String,
    pub sender: Sender,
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
        let sender = &self.sender;
        Ok(hosts::clients(db)?.iter().any(|client| {
            client.kind == ClientKind::Host
                && client.name == sender.client
                && Some(client.since_ms) == u64::try_from(sender.paired).ok()
                && client.access == sender.access
                && sender.access != Access::ReadOnly
        }))
    }

    pub fn accept(&self, db: &Connection) -> Result<Option<Status>, String> {
        let (job, thread, handoff) = (&*self.job, &*self.thread, &*self.carry.handoff);
        check_handoff(handoff)?;
        if job.trim().is_empty() || job.trim() != job || !self.authorized(db)? {
            return Err("Invalid transfer job or sender.".into());
        }
        let (sender, payload) = (json(&self.sender), json(&self.carry));
        let fingerprint = hosts::digest(&payload);
        let same = db.found(
            "SELECT thread=?2 AND sender=?3 AND handoff=?4
             AND (fingerprint=?5 OR state='refused') FROM agent_transfer WHERE job=?1",
            [job, thread, &sender, handoff, &fingerprint],
            |r| r.get::<_, bool>(0),
        )?;
        match same {
            Some(false) => return Err("That transfer job belongs to another request.".into()),
            Some(true) => return status(db, thread, job),
            None => {}
        }
        if super::acknowledged(db, thread, handoff)? {
            let known: bool = db.one(
                "SELECT EXISTS(SELECT 1 FROM agent_transfer WHERE thread=?1 AND handoff=?2
                 AND sender=?3 AND fingerprint=?4 AND state='succeeded')",
                [thread, handoff, &sender, &fingerprint],
                |row| row.get(0),
            )?;
            if !known {
                return Err("That handoff acknowledged a different transfer.".into());
            }
            return Ok(Some(Status::Succeeded));
        }
        idle(db, thread)?;
        receipt(db, thread, handoff, &self.sender)?;
        check_arrival(db, thread, handoff)?;
        db.run(
            "INSERT INTO agent_transfer
             (job, thread, handoff, sender, fingerprint, payload, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending')",
            [job, thread, handoff, &sender, &fingerprint, &payload],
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
    sender: &Sender,
) -> Result<Option<Status>, String> {
    check_handoff(handoff)?;
    let found = db.found(
        "SELECT job, sender = ?3 FROM agent_transfer WHERE thread = ?1 AND handoff = ?2
         ORDER BY rowid DESC LIMIT 1",
        [thread, handoff, &json(sender)],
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
                  AND state != 'refused' ORDER BY rowid DESC LIMIT 1)",
        [thread],
    )?;
    super::end(&tx, agent)?;
    tx.commit().map_err(failed)
}

pub(crate) fn refuse(
    db: &Connection,
    (job, thread, handoff): (&str, &str, &str),
    sender: &Sender,
) -> Result<(), String> {
    db.run(
        "INSERT OR IGNORE INTO agent_transfer (job, thread, handoff, sender, fingerprint, state)
         VALUES (?1, ?2, ?3, ?4, '', 'refused')",
        [job, thread, handoff, &json(sender)],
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
    let sql = "SELECT thread, sender, payload FROM agent_transfer
               WHERE job=?1 AND state='pending'";
    let row: Option<[String; 3]> =
        db.found(sql, [job], |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?]))?;
    let Some([thread, sender, payload]) = row else {
        return Ok(None);
    };
    Ok(Some(Transfer {
        job: job.into(),
        thread,
        sender: parse(&sender)?,
        carry: parse(&payload)?,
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
        "SELECT handoff FROM agent_transfer WHERE thread=?1 AND state != 'refused'
         ORDER BY rowid DESC LIMIT 1",
        [thread],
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
        Some("succeeded") => Some(Status::Succeeded),
        Some("failed" | "refused") => Some(Status::Failed),
        Some("unconfirmed") => Some(Status::Unconfirmed),
        None => None,
        _ => return Err("Unknown transfer status.".into()),
    })
}
