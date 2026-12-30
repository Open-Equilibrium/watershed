use liquid_core::{Created, MemoryStore, Mutation, Workspace};
use serde_json::{Value, json};

type Turn<'a> = Box<dyn Fn(usize, Option<&Created>) -> Mutation + 'a>;

pub fn change(kind: &str, with: Value) -> Mutation {
    let given: Vec<String> = with.as_object().unwrap().keys().cloned().collect();
    let read: Mutation = serde_json::from_value(json!({ kind: with }))
        .unwrap_or_else(|error| panic!("{kind}: {error}"));
    let written = format!("{read:?}");
    for name in given {
        assert!(
            written.contains(&format!("{name}: ")),
            "{kind} has no {name}"
        );
    }
    read
}

pub fn change_of(kind: &str, mut with: Value, more: Value) -> Mutation {
    let Value::Object(more) = more else {
        panic!("{kind}: names with values")
    };
    with.as_object_mut().unwrap().extend(more);
    change(kind, with)
}

pub fn made(w: &mut Workspace<MemoryStore>, kind: &str, with: Value) -> Value {
    named(&super::created(w, change(kind, with)))
}

fn named(created: &Created) -> Value {
    match created {
        Created::Area(id) => json!(id),
        Created::Page(id) => json!(id),
        Created::Block { view, .. } => json!(view),
        Created::Table(id) | Created::Code(id) => json!(id),
        Created::Field(id) => json!(id),
        Created::Row(id) => json!(id),
        Created::Rows(ids) => json!(ids),
        Created::Option(id) => json!(id),
        Created::Tab(id) => json!(id),
        Created::Elements(ids) => json!(ids),
        Created::Line(id) => json!(id),
        Created::Automation(id) => json!(id),
        Created::Role(id) => json!(id),
        Created::Source(id) => json!(id),
        Created::Sources(ids) => json!(ids),
        Created::SourceTab(id) => json!(id),
        Created::Set(id) => json!(id),
        Created::Cli(id) => json!(id),
        Created::Folder(id) => json!(id),
        Created::Comment(id) => json!(id),
        other => panic!("{other:?} has no name here"),
    }
}

pub fn same<'a>(name: &'a str, turn: impl Fn(usize) -> Mutation + 'a) -> (&'a str, Turn<'a>) {
    (name, Box::new(move |at, _| turn(at)))
}

pub fn pair<'a>(
    name: &'a str,
    make: impl Fn() -> Mutation + 'a,
    remove: impl Fn(Value) -> Mutation + 'a,
) -> (&'a str, Turn<'a>) {
    let turn = move |at: usize, last: Option<&Created>| match at % 2 {
        0 => make(),
        _ => remove(last.map_or(Value::Null, named)),
    };
    (name, Box::new(turn))
}
