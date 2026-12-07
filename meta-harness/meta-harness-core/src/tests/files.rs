use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, ok};
use crate::files::{ContentMatch, ContentQuery, ContentSearch, FileContents, Files, Listing, Span};
use crate::git::FileEntry;

const CWD: &str = "/repo";

async fn files(
    answer: impl Fn(&str, &Value, &str) -> Vec<Message> + Send + 'static,
) -> (Fake, Files) {
    let fake = Fake::start(answer).await;
    let client = fake.client().await;
    (fake, Files::new(client, CWD.to_owned()))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_lists_its_entries_and_marks_the_ignored_ones() {
    let page = json!({
        "entries": [
            {"path": "src", "kind": "directory"},
            {"path": "node_modules", "kind": "directory", "ignored": true},
            {"path": "README.md", "kind": "file"},
        ],
        "truncated": true,
    });
    let (fake, files) = files(move |_, _, id| vec![ok(id, page.clone())]).await;
    let listing = files.list(Some("docs")).await.unwrap();
    assert_eq!(
        listing,
        Listing {
            entries: vec![
                FileEntry {
                    path: "src".to_owned(),
                    directory: true,
                    ignored: false,
                },
                FileEntry {
                    path: "node_modules".to_owned(),
                    directory: true,
                    ignored: true,
                },
                FileEntry {
                    path: "README.md".to_owned(),
                    directory: false,
                    ignored: false,
                },
            ],
            truncated: true,
        }
    );
    assert_eq!(
        fake.payloads("projects.listEntries"),
        vec![json!({"cwd": CWD, "directoryPath": "docs"})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_read_with_its_text_and_whether_it_is_read_only() {
    let contents = json!({
        "relativePath": "src/lib.rs",
        "contents": "fn main() {}",
        "byteLength": 12,
        "truncated": false,
        "readOnly": true,
    });
    let (fake, files) = files(move |_, _, id| vec![ok(id, contents.clone())]).await;
    let read = files.read("src/lib.rs").await.unwrap();
    assert_eq!(
        read,
        FileContents {
            path: "src/lib.rs".to_owned(),
            text: "fn main() {}".to_owned(),
            truncated: false,
            read_only: true,
        }
    );
    assert_eq!(
        fake.payloads("projects.readFile"),
        vec![json!({"cwd": CWD, "relativePath": "src/lib.rs"})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_content_search_sends_its_options_and_maps_each_matching_line() {
    let matches = json!({
        "matches": [{
            "path": "src/lib.rs",
            "lineNumber": 3,
            "lineContent": "let needle = 1;",
            "matchRanges": [{"start": 4, "end": 10}],
        }],
        "truncated": false,
    });
    let (fake, files) = files(move |_, _, id| vec![ok(id, matches.clone())]).await;
    let search = files
        .search(&ContentQuery {
            query: "needle".to_owned(),
            limit: 200,
            case_sensitive: true,
            whole_word: false,
            regex: false,
        })
        .await
        .unwrap();
    assert_eq!(
        search,
        ContentSearch {
            matches: vec![ContentMatch {
                path: "src/lib.rs".to_owned(),
                line: 3,
                text: "let needle = 1;".to_owned(),
                spans: vec![Span { start: 4, end: 10 }],
            }],
            truncated: false,
            regex_error: None,
        }
    );
    assert_eq!(
        fake.payloads("projects.searchContents"),
        vec![json!({
            "cwd": CWD,
            "query": "needle",
            "limit": 200,
            "caseSensitive": true,
            "wholeWord": false,
            "useRegex": false,
        })]
    );
}
