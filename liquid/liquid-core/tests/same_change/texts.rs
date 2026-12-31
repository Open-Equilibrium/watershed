use super::*;
use liquid_core::{
    Callout, CalloutId, CalloutKind, Mutation as M, SectionEdit, Template, TextMark, TextStyle,
    Tile,
};
use serde_json::json;

pub fn texts(repeated: &mut Repeated) {
    let Things {
        w,
        page,
        section,
        shown,
        ..
    } = Things::new();
    let on = |change| edit(&page, &section, change);
    let (start, end) = (1, 6);
    let bold = move |bold: bool, mark| match bold {
        true => SectionEdit::Mark { start, end, mark },
        false => SectionEdit::Unmark { start, end, mark },
    };
    let todo = |at: usize| TextStyle::Todo {
        done: at.is_multiple_of(2),
    };
    let turns: Vec<(&str, Turn)> = vec![
        ("the same words typed and removed", {
            Box::new(|at, _| on(one_of(at, [letters(1, 0, "very "), letters(1, 5, "")])))
        }),
        ("the same to-do ticked", {
            Box::new(|at, _| {
                on(SectionEdit::Style {
                    at: 0,
                    style: todo(at),
                })
            })
        }),
        ("the same paragraph indented", {
            Box::new(|at, _| {
                on(SectionEdit::Indent {
                    at: 0,
                    level: (at % 2) as u8,
                })
            })
        }),
        ("the same callout turned to another kind", {
            let id = CalloutId::new().unwrap();
            Box::new(move |at, _| {
                let kind = one_of(at, [CalloutKind::Note, CalloutKind::Warning]);
                let callout = Some(Callout {
                    kind,
                    id: id.clone(),
                });
                on(SectionEdit::Callout { at: 0, callout })
            })
        }),
        ("the same paragraph split and joined", {
            let style = TextStyle::Paragraph;
            Box::new(move |at, _| {
                on(one_of(
                    at,
                    [SectionEdit::Split { at: 4, style }, letters(4, 1, "")],
                ))
            })
        }),
        ("the same words bold and not", {
            Box::new(|at, _| on(bold(at.is_multiple_of(2), TextMark::Bold)))
        }),
        ("the same words linked elsewhere", {
            Box::new(|at, _| {
                on(bold(
                    true,
                    TextMark::Link(format!("https://example.com/{at}")),
                ))
            })
        }),
        ("the same words cleared", {
            Box::new(|at, _| {
                on(one_of(
                    at,
                    [
                        bold(true, TextMark::Italic),
                        SectionEdit::Clear { start, end },
                    ],
                ))
            })
        }),
        ("the same Block resized", {
            Box::new(|at, _| M::SetTile {
                page: page.clone(),
                view: shown.clone(),
                tile: Some(Tile {
                    column: 0,
                    span: 5 + (at % 5) as u8,
                    rows: None,
                }),
            })
        }),
    ];
    repeated.all(w, turns);
}

pub fn read_and_edited(repeated: &mut Repeated) {
    let Things { mut w, page, .. } = Things::new();
    let agent = scribe(&mut w, Template::CanEdit);
    let page = page.to_string();
    repeated.kinds.insert("EditPage".into());
    repeated.run(
        &mut w,
        "the same words of a Page edited by an agent",
        &mut |w, at| {
            let asked = json!({ "page": page });
            let (read, _) = w.cli(agent.clone(), "page read", asked).unwrap();
            let [old, new] = one_of(at, [["Some", "Many"], ["Many", "Some"]]);
            let passages = json!([{ "old": old, "new": new }]).to_string();
            let asked = json!({ "page": page, "version": read["version"], "text": passages });
            w.cli(agent.clone(), "page edit", asked).unwrap();
            Ok(true)
        },
    );
}
