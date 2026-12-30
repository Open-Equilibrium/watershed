use std::slice::from_ref;

use liquid_core::{
    Actor, BlockId, Document, Embed, Error, MAX_EMBED_TEXT, Mutation, Origin, PageId, Purge,
    Request, Store, Template,
};

use super::entries;
use crate::common::*;

fn embed(address: &str) -> Embed {
    Embed {
        name: "CRM".into(),
        address: address.into(),
    }
}

fn add(page: &PageId, address: &str) -> Mutation {
    Mutation::AddEmbed {
        page: page.clone(),
        after: None,
        id: None,
        embed: embed(address),
    }
}

fn set(page: &PageId, block: &BlockId, address: &str) -> Mutation {
    Mutation::SetEmbed {
        page: page.clone(),
        block: block.clone(),
        embed: embed(address),
    }
}

fn mine(w: &mut Workspace, page: &PageId, block: &BlockId) -> (String, bool) {
    let (embed, entered_here) = w.embed(page, block).unwrap().unwrap();
    (embed.address, entered_here)
}

#[test]
fn only_the_address_a_person_entered_counts_as_entered_here() {
    let (mut w, _, page) = private_page("Sales");
    let (web, view) = block(&mut w, add(&page, "https://crm.example"));
    assert_eq!(
        mine(&mut w, &page, &web),
        ("https://crm.example/".into(), true)
    );
    let agent = scribe(&mut w, Template::CanEdit);
    let act = |w: &mut Workspace, actor: &Actor, mutation: Mutation| {
        w.apply(Request {
            actor: actor.clone(),
            origin: Origin::Cli,
            mutation,
        })
    };
    let same = act(&mut w, &agent, set(&page, &web, "https://crm.example"));
    assert!(matches!(same, Err(Error::NoChange)));
    let router = "http://192.168.1.1/";
    act(&mut w, &agent, set(&page, &web, router)).unwrap();
    assert_eq!(mine(&mut w, &page, &web), (router.into(), false));
    apply(&mut w, set(&page, &web, router)).unwrap();
    assert_eq!(mine(&mut w, &page, &web), (router.into(), true));

    act(&mut w, &agent, add(&page, router)).unwrap();
    let copy = Mutation::CopyBlock {
        page: page.clone(),
        after: Some(view.clone()),
        source: page.clone(),
        view,
    };
    let copied = block(&mut w, copy).0;
    assert_eq!(mine(&mut w, &page, &copied), (router.into(), false));
    let all = w.views(&page, 0, usize::MAX).unwrap();
    let entered = all.iter().filter(|view| mine(&mut w, &page, &view.block).1);
    assert_eq!(entered.count(), 1);
}

#[test]
fn an_embed_holds_a_web_address_and_nothing_else() {
    let (mut w, _, page) = private_page("Sales");
    for address in [
        "",
        "crm.example",
        "file:///etc/hosts",
        "javascript:alert(1)",
        "data:text/html,Bank",
        "https://bank.example@evil.example/",
    ] {
        let refused = apply(&mut w, add(&page, address));
        assert!(matches!(refused, Err(Error::OutOfRange)), "{address}");
    }
    let (web, _) = block(&mut w, add(&page, "http://0x7f.1/\u{202e}a b"));
    let plain = "http://127.0.0.1/%E2%80%AEa%20b";
    assert_eq!(mine(&mut w, &page, &web).0, plain);
    let alike = "https://b\u{430}nk.example";
    apply(&mut w, set(&page, &web, alike)).unwrap();
    assert_eq!(mine(&mut w, &page, &web).0, "https://xn--bnk-6cd.example/");
    for long in [
        "a".repeat(MAX_EMBED_TEXT),
        "\u{e4}".repeat(MAX_EMBED_TEXT / 4),
    ] {
        let refused = apply(&mut w, add(&page, &format!("https://crm.example/{long}")));
        assert!(matches!(refused, Err(Error::TooLong)));
    }
}

#[test]
fn history_an_export_and_a_later_version_name_the_embed() {
    let (mut w, _, page) = private_page("Sales");
    let (web, _) = block(&mut w, add(&page, "https://crm.example"));
    let action = apply(&mut w, set(&page, &web, "https://crm.example/new"))
        .unwrap()
        .action;
    assert_eq!(entries(&mut w)[0].title, "Changed a Block on “Sales”");
    let changes = w.changes(from_ref(&action)).unwrap();
    assert_eq!(
        (changes[0].kind.as_str(), changes[0].after.as_deref()),
        ("Embed", Some("CRM https://crm.example/new"))
    );
    let export = w.export_markdown(&page, false).unwrap();
    assert_eq!(
        export.files[0].text,
        "# Sales\n\n[CRM](https://crm.example/new)\n"
    );
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(mine(&mut w, &page, &web).0, "https://crm.example/");
}

#[test]
fn an_embed_between_callouts_goes_with_its_page_into_a_copy_and_out_of_history() {
    let (mut w, area, page) = private_page("Sales");
    let (_, view) = section(&mut w, &page, None, "Ours");
    let note = Mutation::PasteMarkdown {
        ours: false,
        page: page.clone(),
        view,
        at: 5,
        delete: 0,
        text: "\n\n> [!NOTE]\n> Ask first\n\n> [!TIP]\n> Later".into(),
    };
    apply(&mut w, note).unwrap();
    let after = w.views(&page, 0, usize::MAX).unwrap().pop();
    let last = Mutation::AddEmbed {
        page: page.clone(),
        after: after.map(|view| view.id),
        id: None,
        embed: embed("https://old.example"),
    };
    let (old, _) = block(&mut w, last);
    apply(&mut w, set(&page, &old, "https://crm.example")).unwrap();
    let text = |w: &mut Workspace, page: &PageId| {
        w.export_markdown(page, false).unwrap().files[0]
            .text
            .clone()
    };
    let before = text(&mut w, &page);
    let end = "> [!TIP]\n> Later\n\n[CRM](https://crm.example/)\n";
    assert!(before.ends_with(end), "{before}");
    let copy = id_of!(Page, created(&mut w, page_from(&area, &page)));
    assert_eq!(text(&mut w, &copy), before);

    w.purge(&owner(), &Purge::Page(page.clone())).unwrap();
    assert_eq!(text(&mut w, &page), before);
    assert_eq!(
        mine(&mut w, &page, &old),
        ("https://crm.example/".into(), true)
    );
    let mut store = w.into_store();
    for chunk in store.chunks(&Document::Page(page)).unwrap() {
        assert!(!String::from_utf8_lossy(&chunk).contains("old.example"));
    }
}
