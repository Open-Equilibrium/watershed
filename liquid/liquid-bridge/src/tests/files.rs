use meta_harness_core::{ContentMatch, ContentSearch, FileContents, FileEntry, Listing, Span};

use crate::api::files::{
    BridgeContentSearch, BridgeFileContents, BridgeFileListing, BridgeTextSpan,
};

#[test]
fn listings_contents_and_searches_cross_the_bridge_with_their_flags() {
    let listing = BridgeFileListing::from(Listing {
        entries: vec![
            FileEntry {
                path: "src".to_owned(),
                directory: true,
                ignored: false,
            },
            FileEntry {
                path: "target".to_owned(),
                directory: true,
                ignored: true,
            },
        ],
        truncated: true,
    });
    assert_eq!(listing.entries.len(), 2);
    assert!(listing.entries[1].ignored);
    assert!(listing.truncated);

    let contents = BridgeFileContents::from(FileContents {
        path: "notes.md".to_owned(),
        text: "hi".to_owned(),
        truncated: false,
        read_only: true,
    });
    assert_eq!(
        (contents.path.as_str(), contents.read_only),
        ("notes.md", true)
    );

    let search = BridgeContentSearch::from(ContentSearch {
        matches: vec![ContentMatch {
            path: "notes.md".to_owned(),
            line: 3,
            text: "hello".to_owned(),
            spans: vec![Span { start: 0, end: 4 }],
        }],
        truncated: false,
        regex_error: Some("unclosed group".to_owned()),
    });
    assert_eq!(search.matches[0].line, 3);
    assert_eq!(
        search.matches[0].spans,
        vec![BridgeTextSpan { start: 0, end: 4 }]
    );
    assert_eq!(search.regex_error.as_deref(), Some("unclosed group"));

    let beyond_the_bridge = BridgeContentSearch::from(ContentSearch {
        matches: vec![ContentMatch {
            path: "big.txt".to_owned(),
            line: u64::MAX,
            text: String::new(),
            spans: vec![Span {
                start: u64::MAX,
                end: 1,
            }],
        }],
        truncated: true,
        regex_error: None,
    });
    assert_eq!(beyond_the_bridge.matches[0].line, i64::MAX);
    assert_eq!(beyond_the_bridge.matches[0].spans[0].start, i64::MAX);
    assert!(beyond_the_bridge.truncated);
}
