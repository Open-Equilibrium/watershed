use super::{apply, created, started};
use crate::comment::TEXTS;
use crate::{CommentId, MemoryStore, Mutation, PageId, Workspace};

fn say(w: &mut Workspace<MemoryStore>, page: &PageId, text: &str) -> CommentId {
    let comment = Mutation::AddComment {
        page: page.clone(),
        text: text.into(),
        answers: None,
        id: None,
    };
    id_of!(Comment, created(w, comment))
}

fn read<T>(run: impl FnOnce() -> T) -> usize {
    TEXTS.set(0);
    run();
    TEXTS.get()
}

#[test]
fn one_comment_is_read_and_written_without_the_others() {
    let (mut w, _, page) = started::<MemoryStore>();
    let first = say(&mut w, &page, "First");
    for at in 0..20 {
        say(&mut w, &page, &format!("Comment {at}"));
    }
    assert_eq!(read(|| w.comment(&page, &first).unwrap()), 1);
    assert_eq!(read(|| say(&mut w, &page, "One more")), 1);
    let resolved = Mutation::ResolveComment {
        page: page.clone(),
        comment: first,
        resolved: true,
    };
    assert_eq!(read(|| apply(&mut w, resolved).unwrap()), 1);
}
