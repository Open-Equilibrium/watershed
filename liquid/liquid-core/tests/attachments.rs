#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, Attachment, BlockKind, Created, Error, MAX_ATTACHMENT, Media, Mutation, Operation, PART,
    PageId, PersonId, ViewId,
};

fn page() -> (Workspace, PageId, ViewId) {
    let (mut workspace, _, page) = private_page("Trip to Lisbon");
    let (_, view) = section(&mut workspace, &page, None, "What we planned to spend:");
    (workspace, page, view)
}

fn bytes(len: usize) -> Vec<u8> {
    (0..len).map(|at| (at % 251) as u8).collect()
}

fn add(workspace: &mut Workspace, file: &[u8]) -> Attachment {
    let mut upload = workspace.begin_upload(&owner(), file.len() as u64).unwrap();
    for slice in file.chunks(PART / 3 + 7) {
        workspace.upload(&mut upload, slice).unwrap();
    }
    assert_eq!(upload.written(), file.len() as u64);
    workspace.finish_upload(upload).unwrap()
}

fn read_back(workspace: &mut Workspace, attachment: &Attachment) -> Vec<u8> {
    let mut read = Vec::new();
    let mut index = 0;
    while let Some(part) = workspace.attachment_part(&attachment.id, index).unwrap() {
        assert!(part.len() <= PART, "parts of at most 1 MiB");
        read.extend(part);
        index += 1;
    }
    read
}

#[test]
fn a_file_is_kept_in_parts_and_a_media_block_shows_it() {
    let (mut workspace, page, intro) = page();
    let content = bytes(2 * PART + PART / 2);
    let attachment = add(&mut workspace, &content);
    assert_eq!(attachment.size, content.len() as u64);
    assert_eq!(
        attachment.id.as_str().len(),
        64,
        "named by its SHA-256, in hex"
    );
    assert_eq!(read_back(&mut workspace, &attachment), content);
    assert_eq!(
        workspace.attachment_size(&attachment.id).unwrap(),
        Some(content.len() as u64)
    );

    let Created::Block { block, view } = created(
        &mut workspace,
        Mutation::AddMediaBlock {
            page: page.clone(),
            after: Some(intro),
            name: "Lisbon trip budget.pdf".into(),
            media_type: "application/pdf".into(),
            attachment: attachment.id.clone(),
        },
    ) else {
        panic!("a Media Block")
    };
    let kinds: Vec<_> = workspace
        .views(&page, 0, 10)
        .unwrap()
        .into_iter()
        .map(|view| view.kind)
        .collect();
    assert_eq!(kinds, [BlockKind::Section, BlockKind::Media]);
    workspace.close_page(&page);
    assert_eq!(
        workspace.media(&page, &block).unwrap(),
        Some(Media {
            name: "Lisbon trip budget.pdf".into(),
            media_type: "application/pdf".into(),
            attachment: attachment.id.clone(),
            size: content.len() as u64,
        }),
        "stored, so read again after the Page closed"
    );
    assert_eq!(
        paragraphs(&mut workspace, &page, &block),
        None,
        "no Section"
    );
    assert!(matches!(
        &workspace.history(None, 1).unwrap()[0].operation,
        Operation::Mutation(Mutation::AddMediaBlock { .. })
    ));

    apply(
        &mut workspace,
        Mutation::RemoveView {
            page: page.clone(),
            view,
        },
    )
    .unwrap();
    assert_eq!(workspace.media(&page, &block).unwrap(), None, "deleted");
}

#[test]
fn a_file_past_5_gib_or_past_its_declared_size_is_refused() {
    let (mut workspace, ..) = page();
    assert_eq!(MAX_ATTACHMENT, 5 << 30);
    assert!(matches!(
        workspace.begin_upload(&owner(), MAX_ATTACHMENT + 1),
        Err(Error::TooLarge)
    ));
    assert!(workspace.begin_upload(&owner(), MAX_ATTACHMENT).is_ok());

    let mut upload = workspace.begin_upload(&owner(), 4).unwrap();
    assert_eq!(workspace.upload(&mut upload, b"12345"), Err(Error::Changed));
    let mut upload = workspace.begin_upload(&owner(), 4).unwrap();
    workspace.upload(&mut upload, b"123").unwrap();
    assert_eq!(workspace.finish_upload(upload).err(), Some(Error::Changed));

    let stranger = Actor::Person(PersonId::new("someone else"));
    assert!(matches!(
        workspace.begin_upload(&stranger, 4),
        Err(Error::NotAllowed)
    ));
}

#[test]
fn an_upload_finishes_only_in_the_workspace_that_began_it() {
    let (mut first, ..) = page();
    let (mut second, ..) = page();
    let mut upload = first.begin_upload(&owner(), 3).unwrap();
    first.upload(&mut upload, b"abc").unwrap();
    assert!(matches!(
        second.finish_upload(upload),
        Err(Error::Storage(_))
    ));
}

#[test]
fn files_no_document_uses_are_forgotten_and_used_ones_kept() {
    let (mut workspace, page, intro) = page();
    let used = add(&mut workspace, &bytes(5));
    let unused = add(&mut workspace, &bytes(7));
    common::block(
        &mut workspace,
        Mutation::AddMediaBlock {
            page,
            after: Some(intro),
            name: "used.png".into(),
            media_type: "image/png".into(),
            attachment: used.id.clone(),
        },
    );
    workspace
        .forget_unused(vec![used.id.clone(), unused.id.clone()])
        .unwrap();
    assert_eq!(workspace.attachment_size(&used.id).unwrap(), Some(5));
    assert_eq!(workspace.attachment_size(&unused.id).unwrap(), None);
}
