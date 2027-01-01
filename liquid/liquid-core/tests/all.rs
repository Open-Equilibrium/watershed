#![allow(clippy::unwrap_used)]

mod agent_automations;
mod agent_grants;
mod agent_paste;
mod agent_review;
mod agent_tables;
mod agent_turns;
mod agents;
mod app_cli;
mod app_files;
mod apps;
#[path = "assign/main.rs"]
mod assign;
mod automations;
mod calculation;
mod capabilities;
mod capability_sets;
mod change_rows;
mod cli;
mod cli_files;
mod clipboard_cells;
mod common;
mod csv_file;
mod database;
mod file_values;
mod file_values_model;
mod fill_step;
mod formula;
mod found_field;
mod found_kind;
mod held_rows;
mod hidden_rows;
mod moved_text;
mod page_edits;
mod page_hidden;
mod paste_random;
mod private_text;
mod purge_model;
mod repository_sources;
mod reverted_work;
mod routine_requests;
mod row_merge;
#[cfg(feature = "test-clock")]
mod scheduled;
mod select_history;
mod several_rows;
mod several_values;
mod sources;
mod step_conditions;
mod sub_groups;
mod table_changes;
mod table_export;
mod table_fill;
mod table_import;
mod table_paste;
mod table_round_trip;
#[path = "templates/main.rs"]
mod templates;
mod value_loss;
mod whiteboard;
#[path = "workspace/main.rs"]
mod workspace;

#[test]
fn this_program_names_every_test_file() {
    let named = include_str!("all.rs");
    let own = include_str!("../Cargo.toml");
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let missing: Vec<String> = std::fs::read_dir(tests)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension().is_some_and(|kind| kind == "rs") || path.join("main.rs").exists()
        })
        .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
        .filter(|name| !named.lines().any(|line| line == format!("mod {name};")))
        .filter(|name| !own.lines().any(|line| line == format!("name = \"{name}\"")))
        .collect();
    assert_eq!(
        missing,
        Vec::<String>::new(),
        "neither tests/all.rs nor Cargo.toml names them, so they never run"
    );
}
