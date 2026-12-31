use liquid_core::{Error, quoted};

pub(crate) fn message(error: Error) -> String {
    match error {
        Error::NoGrant => "Allow this thread in Liquid's Chat first.".into(),
        Error::NotAllowed => "not allowed".into(),
        Error::NotFound => "not found".into(),
        Error::OutOfRange => "text position out of range".into(),
        Error::NoChange => "the write changes nothing".into(),
        Error::NoCheck => "Check this draft first.".into(),
        Error::DraftChanged => "the draft has changed since; review the new one".into(),
        Error::SectionBoundary => "a Section starts here".into(),
        Error::WrongKind => "the value is not of its kind or not valid".into(),
        Error::TooMany => "it holds the most it may".into(),
        Error::TooLong => "no more fit at this spot; move one of its neighbors first".into(),
        Error::Nested => "a Page cannot move inside itself".into(),
        Error::Limit(limit) if limit.name == "bytes" => {
            format!("that is more than {} MB at once", limit.value >> 20)
        }
        Error::Limit(limit) => format!("{} is reached: it allows {}", limit.name, limit.value),
        Error::TooLarge => format!(
            "a file can be at most 5 GiB; a Page holds at most {} MiB, so move some of its Blocks elsewhere",
            liquid_core::MAX_PAGE_BYTES >> 20
        ),
        Error::Formula { at } => format!("the formula can't be read from character {}", at + 1),
        Error::Denied { capability, table } => {
            format!("its Role allows no {capability} on {}", quoted(&table))
        }
        Error::Changed => "the file changed while it was added; add it again".into(),
        Error::Conflict => {
            "a later change touched the same thing; restore a version instead".into()
        }
        Error::Passage(error) => error.to_string(),
        Error::Loses => "what would be lost has changed; look at it again".into(),
        Error::MovedSince(since) => format!(
            "undo is no longer possible: the row in {} was changed or moved since",
            quoted(&since.table)
        ),
        Error::Purged => "its content was deleted for good".into(),
        Error::Unopened(unopened) => unopened.to_string(),
        Error::Random => "the random source failed".into(),
        Error::Canceled => "it was canceled".into(),
        Error::Refused(message)
        | Error::Document(message)
        | Error::Storage(message)
        | Error::App(message) => message,
    }
}
