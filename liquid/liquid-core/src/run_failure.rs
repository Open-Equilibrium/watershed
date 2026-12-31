use serde::{Deserialize, Serialize};

use crate::start::interrupted;
use crate::store::Store;
use crate::{Automation, Capability, Changed, Document, Error, LastRun, Ran, Workspace, clock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunFailure {
    MayNotRead,
    MayNotChange,
    Gone,
    Unfit,
    TooMuch,
    Refused,
}

impl RunFailure {
    fn of(error: &Error) -> Self {
        match error {
            Error::Denied {
                capability: Capability::Read,
                ..
            } => Self::MayNotRead,
            Error::Denied { .. } | Error::NotAllowed => Self::MayNotChange,
            Error::NotFound | Error::Purged => Self::Gone,
            Error::WrongKind | Error::OutOfRange | Error::Formula { .. } => Self::Unfit,
            Error::Limit(_) | Error::TooMany | Error::TooLong | Error::TooLarge => Self::TooMuch,
            _ => Self::Refused,
        }
    }

    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::MayNotRead => "its Role may not read something it uses",
            Self::MayNotChange => "its Role may not change something it uses",
            Self::Gone => "something it uses is gone",
            Self::Unfit => "a value does not fit its field",
            Self::TooMuch => "it would write more than one run may",
            Self::Refused => "one of its steps was refused",
        }
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn keep_failure(&mut self, automation: &Automation, ran: &mut Ran) {
        let Err(error) = &ran.outcome else {
            return;
        };
        if interrupted(error) {
            return;
        }
        match self.write_failure(automation, RunFailure::of(error)) {
            Ok(()) => ran.changed.push(Changed::Automations),
            Err(_) => self.rollback(),
        }
    }

    fn write_failure(&mut self, automation: &Automation, failed: RunFailure) -> Result<(), Error> {
        let last = LastRun {
            at: clock::now_ms() / 1000,
            failed: Some(failed),
            ..LastRun::default()
        };
        self.write_last(automation, &last)?;
        self.write_unrecorded(&[Document::Workspace], &[])
    }
}
