#![allow(clippy::unwrap_used)]

mod common;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjType, ROOT, ReadDoc};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::*;
use liquid_core::{
    Actor, Allows, AppAsset, AppFiles, BlockId, ChangeKind, DiffLine, Document, Error, Grant,
    Mutation, Origin, PART, PageId, Permission, Purge, Request, Sensitive, Store, Target, Template,
    ViewId, Write,
};
use serde_json::{Value, json};

const APP: &str = r#"import { app } from "liquid:app";
export default app({ tables: {}, queries: {}, actions: {} });"#;

struct Shop {
    w: Workspace,
    page: PageId,
    app: BlockId,
    view: ViewId,
}

impl Shop {
    fn new() -> Self {
        let (mut w, _, page) = app_workspace();
        let (app, view) = create_app(&mut w, &page, APP);
        Self { w, page, app, view }
    }

    fn change(&mut self, mutation: Mutation) -> Result<liquid_core::Applied, Error> {
        apply(&mut self.w, mutation)
    }

    fn put(&mut self, path: &str, asset: &AppAsset) -> Result<liquid_core::Applied, Error> {
        self.change(Mutation::SetAppDraftAsset {
            page: self.page.clone(),
            block: self.app.clone(),
            path: path.into(),
            asset: asset.clone(),
        })
    }

    fn applied(&mut self, number: u32) {
        let (page, block) = (self.page.clone(), self.app.clone());
        self.change(Mutation::SetAppDraftCheck {
            page: page.clone(),
            block: block.clone(),
            summary: "Checked".into(),
        })
        .unwrap();
        self.change(Mutation::ApplyAppDraft {
            page,
            block,
            number,
            confirm: false,
        })
        .unwrap();
    }

    fn files(&mut self) -> AppFiles {
        self.w.app(&self.page, &self.app).unwrap().files
    }

    fn held(&mut self, path: &str) -> Option<AppAsset> {
        self.files().assets.get(path).cloned()
    }

    fn stored(&mut self, asset: &AppAsset) -> bool {
        let size = self.w.attachment_size(&asset.attachment).unwrap();
        size.is_some_and(|size| self.w.asset_bytes(asset).unwrap().len() as u64 == size)
    }

    fn with_old_text(self, path: &str) -> Self {
        let document = Document::App(self.app.clone());
        let mut store = self.w.into_store();
        let mut doc = AutoCommit::load(&store.chunks(&document).unwrap().concat()).unwrap();
        let (_, files) = doc.get(ROOT, "files").unwrap().unwrap();
        let file = doc.put_object(&files, path, ObjType::Text).unwrap();
        doc.splice_text(&file, 0, 0, "iVBORw0KGgo=").unwrap();
        let snapshot = doc.save();
        let old = Write::Replace { document, snapshot };
        store.migrate(&[old]).unwrap();
        let mut w = Workspace::open(store).unwrap();
        run_apps(&mut w);
        Self { w, ..self }
    }

    fn remove(&mut self, path: &str) -> Result<liquid_core::Applied, Error> {
        self.change(Mutation::RemoveAppDraftFile {
            page: self.page.clone(),
            block: self.app.clone(),
            path: path.into(),
        })
    }

    fn copied(&mut self) -> (BlockId, ViewId) {
        let copy = Mutation::CopyBlock {
            page: self.page.clone(),
            source: self.page.clone(),
            view: self.view.clone(),
            after: None,
        };
        block(&mut self.w, copy)
    }

    fn removed_for_good(&mut self, app: &BlockId, view: &ViewId) {
        self.change(Mutation::RemoveViews {
            page: self.page.clone(),
            first: view.clone(),
            last: view.clone(),
        })
        .unwrap();
        self.w.purge(&owner(), &Purge::App(app.clone())).unwrap();
    }
}

#[test]
fn deleting_for_good_keeps_a_file_until_no_app_version_draft_or_copy_names_it() {
    let mut shop = Shop::new();
    let logo = asset(&mut shop.w, "logo.png", &png(4, 3, b"logo"));
    let old = asset(&mut shop.w, "logo.png", &png(4, 3, b"old"));
    let media = Mutation::AddMediaBlock {
        id: None,
        page: shop.page.clone(),
        after: None,
        name: "logo.png".into(),
        media_type: "image/png".into(),
        attachment: logo.attachment.clone(),
    };
    let (_, shown) = block(&mut shop.w, media);
    shop.put("logo.png", &old).unwrap();
    shop.put("logo.png", &logo).unwrap();
    shop.change(Mutation::RemoveView {
        page: shop.page.clone(),
        view: shown,
    })
    .unwrap();
    let page = shop.page.clone();
    shop.w.purge(&owner(), &Purge::Page(page)).unwrap();
    assert!(shop.stored(&logo), "the draft names it");
    assert!(shop.stored(&old), "undo brings it back");

    shop.applied(2);
    let (copy, copy_view) = shop.copied();
    let (app, view) = (shop.app.clone(), shop.view.clone());
    shop.removed_for_good(&app, &view);
    assert!(shop.stored(&logo), "the copy names it");
    assert!(
        !shop.stored(&old),
        "only the removed App's History named it"
    );
    shop.removed_for_good(&copy, &copy_view);
    assert!(!shop.stored(&logo));
}

#[test]
fn a_file_of_an_undone_copy_is_there_when_a_redo_brings_the_copy_back() {
    let mut shop = Shop::new();
    let logo = asset(&mut shop.w, "logo.png", &png(4, 3, b"logo"));
    shop.put("logo.png", &logo).unwrap();
    shop.applied(2);
    let (copy, _) = shop.copied();
    let undone = shop.w.undo(&owner()).unwrap().unwrap().action;
    let (app, view) = (shop.app.clone(), shop.view.clone());
    shop.removed_for_good(&app, &view);
    assert!(shop.stored(&logo), "a redo shows the copy again");
    shop.w.revert(&owner(), &[undone]).unwrap();
    let copy = shop.w.app(&shop.page, &copy).unwrap();
    assert_eq!(copy.files.assets["logo.png"], logo);
    let bytes = shop.w.asset_bytes(&logo).unwrap();
    assert_eq!(bytes, png(4, 3, b"logo"));
}

#[test]
fn undo_and_redo_of_a_draft_name_the_picture_of_each_step() {
    let mut shop = Shop::new();
    let first = asset(&mut shop.w, "logo.png", &png(4, 3, b"first"));
    let second = asset(&mut shop.w, "logo.png", &png(8, 6, b"second"));
    shop.put("logo.png", &first).unwrap();
    shop.w.undo(&owner()).unwrap().unwrap();
    let summary = shop.w.app_summary(&shop.page, &shop.app).unwrap();
    assert!(summary.draft.is_none());
    shop.w.redo(&owner()).unwrap().unwrap();
    shop.put("logo.png", &second).unwrap();
    shop.w.undo(&owner()).unwrap().unwrap();
    shop.applied(2);
    assert_eq!(shop.held("logo.png"), Some(first.clone()));

    shop.remove("logo.png").unwrap();
    shop.w.undo(&owner()).unwrap().unwrap();
    shop.put("other.png", &second).unwrap();
    shop.applied(3);
    assert_eq!(shop.held("logo.png"), Some(first));
    assert_eq!(shop.held("other.png"), Some(second));
}

#[test]
fn an_undone_copy_that_is_deleted_for_good_gives_up_its_file_and_stays_gone() {
    let mut shop = Shop::new();
    let logo = asset(&mut shop.w, "logo.png", &png(4, 3, b"logo"));
    shop.put("logo.png", &logo).unwrap();
    shop.applied(2);
    let (copy, _) = shop.copied();
    let undone = shop.w.undo(&owner()).unwrap().unwrap().action;
    let (app, view) = (shop.app.clone(), shop.view.clone());
    shop.removed_for_good(&app, &view);
    assert!(shop.stored(&logo));
    shop.w.purge(&owner(), &Purge::App(copy.clone())).unwrap();
    assert!(!shop.stored(&logo));
    assert!(shop.w.revert(&owner(), &[undone]).is_err());
    assert!(shop.w.app(&shop.page, &copy).is_err());
}

#[test]
fn a_page_deleted_for_good_leaves_the_files_of_its_app_until_the_app_goes_too() {
    let mut shop = Shop::new();
    let logo = asset(&mut shop.w, "logo.png", &png(4, 3, b"logo"));
    shop.put("logo.png", &logo).unwrap();
    shop.applied(2);
    let page = shop.page.clone();
    let delete = Mutation::DeletePage { page: page.clone() };
    shop.change(delete.clone()).unwrap();
    shop.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(shop.held("logo.png"), Some(logo.clone()));
    shop.change(delete).unwrap();
    shop.w.purge(&owner(), &Purge::Page(page)).unwrap();
    assert!(shop.stored(&logo));
    let app = shop.app.clone();
    shop.w.purge(&owner(), &Purge::App(app)).unwrap();
    assert!(!shop.stored(&logo));
}

#[test]
fn versions_undo_and_the_comparison_name_the_picture_of_their_time() {
    let mut shop = Shop::new();
    let first = asset(&mut shop.w, "logo.png", &png(4, 3, b"first"));
    let second = asset(&mut shop.w, "logo.png", &png(8, 6, &[7; 1_200]));
    shop.put("logo.png", &first).unwrap();
    assert_eq!(shop.held("logo.png"), None);
    shop.applied(2);
    assert_eq!(shop.held("logo.png"), Some(first.clone()));

    shop.put("logo.png", &second).unwrap();
    let draft = shop.w.app_summary(&shop.page, &shop.app).unwrap().draft;
    let changes = draft.unwrap().changes;
    let [change] = changes.as_slice() else {
        panic!("{changes:?}");
    };
    assert_eq!(change.kind, ChangeKind::Changed);
    let of = |number: fn(&DiffLine) -> bool| {
        let lines = change.lines.iter().filter(move |line| number(line));
        lines.map(|line| line.text.as_str()).collect::<String>()
    };
    assert!(of(DiffLine::is_removed).contains("Picture, 4 × 3, 29 bytes"));
    let added = of(DiffLine::is_added);
    assert!(added.contains("Picture, 8 × 6, 1.2 KB") && added.contains(second.attachment.as_str()));
    shop.applied(3);
    assert_eq!(shop.held("logo.png"), Some(second));
    shop.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(shop.held("logo.png"), Some(first.clone()));
    shop.remove("logo.png").unwrap();
    shop.applied(3);
    assert_eq!(shop.held("logo.png"), None);
    shop.change(Mutation::RestoreAppVersion {
        page: shop.page.clone(),
        block: shop.app.clone(),
        number: 2,
        confirm: false,
    })
    .unwrap();
    assert_eq!(shop.held("logo.png"), Some(first));
}

#[test]
fn a_picture_left_as_text_can_be_removed_or_replaced_without_a_draft() {
    let path = "logo.png";
    let mut shop = Shop::new().with_old_text(path);
    assert_eq!(shop.remove("gone.png").unwrap_err(), Error::NoChange);
    let agent = scribe(&mut shop.w, Template::CanManage);
    let args = json!({"app": shop.app.to_string(), "path": path});
    shop.w.cli(agent, "app draft rm", args).unwrap();
    shop.applied(2);
    assert!(!shop.files().texts.contains_key(path));

    let mut shop = Shop::new().with_old_text(path);
    let agent = scribe(&mut shop.w, Template::CanManage);
    let app = shop.app.to_string();
    sent(&mut shop, &agent, &app, &png(4, 3, b"logo")).unwrap();
    shop.applied(2);
    let files = shop.files();
    assert!(!files.texts.contains_key(path));
    assert_eq!(files.assets[path].dots(), Some((4, 3)));
}

#[test]
fn a_draft_takes_only_a_stored_file_of_the_named_kind() {
    let mut shop = Shop::new();
    let logo = asset(&mut shop.w, "logo.png", &png(4, 3, b"logo"));
    let refused = |outcome: Result<liquid_core::Applied, Error>| match outcome {
        Err(Error::App(message)) => message,
        other => panic!("{other:?}"),
    };
    for path in ["logo.ttf", "logo.svg", "logo.ts", "logo"] {
        assert!(refused(shop.put(path, &logo)).contains("ends in .png"));
    }
    let gone = AppAsset {
        attachment: liquid_core::AttachmentId::parse(&"a".repeat(64)).unwrap(),
        ..logo.clone()
    };
    assert_eq!(shop.put("logo.png", &gone).unwrap_err(), Error::NotFound);
    let longer = AppAsset {
        size: logo.size + 1,
        ..logo
    };
    assert_eq!(shop.put("logo.png", &longer).unwrap_err(), Error::NotFound);
    let text = Mutation::SetAppDraftFile {
        page: shop.page.clone(),
        block: shop.app.clone(),
        path: "logo.png".into(),
        text: "iVBORw0KGgo=".into(),
    };
    assert!(refused(shop.change(text)).contains("a picture or font is a file"));
}

fn sent(
    shop: &mut Shop,
    actor: &Actor,
    app: &str,
    bytes: &[u8],
) -> Result<Value, liquid_channel::Failure> {
    let args = json!({"app": app, "path": "logo.png"});
    let path = shop.w.asset_target(actor, &args)?;
    let logo = asset(&mut shop.w, &path, bytes);
    let sent = shop.w.write_asset(actor, &args, logo);
    sent.map(|(value, _)| value)
}

fn read(shop: &mut Shop, actor: &Actor, mut args: Value) -> Result<Value, liquid_channel::Failure> {
    args["app"] = json!(shop.app.to_string());
    let read = shop.w.cli(actor.clone(), "app read", args);
    read.map(|(value, _)| value)
}

#[test]
fn an_agent_reads_the_files_of_an_app_by_path_and_only_where_its_role_reads_the_app() {
    let mut shop = Shop::new();
    let scribe = scribe(&mut shop.w, Template::CanManage);
    let app = shop.app.to_string();
    let bytes = png(40, 30, &vec![9; PART + 5]);
    assert!(sent(&mut shop, &scribe, &app, &bytes).unwrap()["action"].is_string());
    let seen = read(&mut shop, &scribe, json!({})).unwrap();
    let logo = &seen["draft"]["assets"]["logo.png"];
    assert_eq!(logo["dots"], json!([40, 30]));
    assert_eq!(logo["size"], bytes.len());
    assert_eq!(seen["assets"], json!({}));
    assert!(seen["draft"]["files"]["logo.png"].is_null());
    let mut saved = Vec::new();
    for part in 0..2 {
        let part = json!({"save": "logo.png", "part": part});
        let part = read(&mut shop, &scribe, part).unwrap();
        assert_eq!(part["id"], logo["id"]);
        saved.extend(STANDARD.decode(part["bytes"].as_str().unwrap()).unwrap());
    }
    assert_eq!(saved, bytes);
    for wrong in [
        json!({"save": "logo.png", "part": 2}),
        json!({"save": "gone.png"}),
        json!({"save": logo["id"]}),
        json!({"save": "app.ts"}),
    ] {
        let refused = read(&mut shop, &scribe, wrong).unwrap_err();
        assert_eq!(refused.code, "not_found");
    }

    let office = area(&mut shop.w, "Office");
    allow_grant(&mut shop.w, "t", Template::CanManage, Some(office), None);
    let hidden = read(&mut shop, &scribe, json!({"save": "logo.png"})).unwrap_err();
    assert_eq!(hidden.code, "denied");
    let target = json!({"app": app, "path": "logo.png"});
    assert!(shop.w.asset_target(&scribe, &target).is_err());
}

#[test]
fn a_file_that_no_draft_takes_is_forgotten() {
    let mut shop = Shop::new();
    let place = Target::Area(shop.w.areas().unwrap()[0].id.clone());
    let scribe = scribe(&mut shop.w, Template::CanManage);
    let app = shop.app.to_string();
    let grant = |allows: Allows| {
        vec![Grant {
            target: place.clone(),
            allows,
        }]
    };
    let known = |shop: &mut Shop, bytes: &[u8]| {
        let mut other = workspace();
        let mut upload = other.begin_upload(&owner(), bytes.len() as u64).unwrap();
        other.upload(&mut upload, bytes).unwrap();
        let id = other.finish_upload(upload).unwrap().id;
        shop.w.attachment_size(&id).unwrap().is_some()
    };
    let reads = role(&mut shop.w, grant(READ), Sensitive::ALL.into());
    set_agent_role(&mut shop.w, reads);
    let refused = png(4, 3, b"refused");
    let args = json!({"app": app, "path": "logo.png"});
    let early = shop.w.asset_target(&scribe, &args).unwrap_err();
    assert_eq!(early.code, "app", "a reader's file is refused unread");
    let logo = asset(&mut shop.w, "logo.png", &refused);
    let late = shop.w.write_asset(&scribe, &args, logo).unwrap_err();
    assert_eq!(late, early);
    assert!(!known(&mut shop, &refused));

    let suggests = role(&mut shop.w, grant(SUGGEST), Sensitive::ALL.into());
    set_agent_role(&mut shop.w, suggests);
    for (bytes, approved) in [(png(4, 3, b"yes"), true), (png(4, 3, b"no"), false)] {
        sent(&mut shop, &scribe, &app, &bytes).unwrap();
        assert!(known(&mut shop, &bytes));
        let proposal = shop.w.proposals().unwrap()[0].id.clone();
        if approved {
            shop.w
                .approve(&owner(), &Permission::Owner, &proposal)
                .unwrap();
        } else {
            shop.w
                .deny(&owner(), &Permission::Owner, &proposal)
                .unwrap();
        }
        assert_eq!(known(&mut shop, &bytes), approved);
    }
    let mut upload = shop.w.begin_upload(&owner(), 5).unwrap();
    shop.w.upload(&mut upload, b"mine!").unwrap();
    let unplaced = shop.w.finish_upload(upload).unwrap().id;
    let Target::Area(area) = place.clone() else {
        panic!("an Area")
    };
    let named = Request {
        actor: scribe.clone(),
        origin: Origin::Cli,
        mutation: Mutation::CreatePage {
            table: None,
            id: None,
            area,
            parent: None,
            title: unplaced.to_string(),
        },
    };
    shop.w.apply(named).unwrap();
    let proposal = shop.w.proposals().unwrap()[0].id.clone();
    shop.w
        .deny(&owner(), &Permission::Owner, &proposal)
        .unwrap();
    assert!(shop.w.attachment_size(&unplaced).unwrap().is_some());

    let waiting = png(4, 3, b"waiting");
    sent(&mut shop, &scribe, &app, &waiting).unwrap();
    let (app, view) = (shop.app.clone(), shop.view.clone());
    shop.removed_for_good(&app, &view);
    assert!(
        !known(&mut shop, &waiting),
        "its proposal went with the App"
    );
}
