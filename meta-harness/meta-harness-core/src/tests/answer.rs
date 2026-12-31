use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::ShownName;
use crate::t3::answer::{Answer, answers, logins, words};

#[derive(serde::Deserialize, Debug, Default, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Tone {
    #[default]
    Plain,
    VeryLoud,
}

words!(Tone);

answers! {
    #[derive(Debug, PartialEq)]
    pub struct Track {
        pub key: String = "id" required,
        pub title: ShownName,
        pub tone: Tone,
        pub plays: u32 = "stats.plays",
        pub ended: Option<String> = "endedAt",
        pub singers: Vec<String> => |track| logins(&track["people"]),
    }

    #[derive(Debug, PartialEq)]
    pub struct Album {
        pub tracks: Vec<Track>,
        pub first: Option<Track>,
        pub years: BTreeMap<String, u64>,
    }
}

#[test]
fn an_answer_reads_each_field_from_its_place() {
    let sent = json!({"id": "t1", "title": "One", "tone": "very-loud", "endedAt": "noon",
        "stats": {"plays": 3}, "people": [{"login": "ann"}, {"login": "bo"}]});
    let read = Track {
        key: "t1".to_owned(),
        title: "One".to_owned().into(),
        tone: Tone::VeryLoud,
        plays: 3,
        ended: Some("noon".to_owned()),
        singers: vec!["ann".to_owned(), "bo".to_owned()],
    };
    assert_eq!(Track::read(&sent), Some(read));
}

#[test]
fn a_missing_or_unknown_field_is_empty_and_an_entry_without_what_it_requires_is_left_out() {
    let odd = json!({"id": "t2", "title": 7, "tone": "new-in-t3", "endedAt": null,
        "stats": {"plays": u64::MAX}});
    let empty = |plays| Track {
        key: "t2".to_owned(),
        title: String::new().into(),
        tone: Tone::Plain,
        plays,
        ended: None,
        singers: Vec::new(),
    };
    let album = Album::of(
        &json!({"tracks": [odd, {"title": "No id"}, "text", {"id": "t2"}],
        "first": {"title": "No id"}, "years": {"one": 1999, "two": "soon"}}),
    );
    assert_eq!(album.tracks, [empty(u32::MAX), empty(0)]);
    assert_eq!(album.first, None);
    assert_eq!(album.years, BTreeMap::from([("one".to_owned(), 1999)]));
    assert_eq!(Album::read(&Value::Null), None);
}
