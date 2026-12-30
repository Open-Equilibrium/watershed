pub(crate) static LISTING: std::sync::Mutex<()> = std::sync::Mutex::new(());

macro_rules! assert_wire {
    ($value:expr, $($field:expr),+ $(,)?) => {{
        use crate::frb_generated::SseEncode;
        use flutter_rust_bridge::for_generated::SseSerializer;
        let mut actual = SseSerializer::new();
        $value.sse_encode(&mut actual);
        let mut expected = SseSerializer::new();
        $($field.sse_encode(&mut expected);)+
        assert_eq!(actual.cursor.into_inner(), expected.cursor.into_inner());
    }};
}

mod access;
mod agent;
mod app;
mod app_view;
mod automation;
mod blocks;
mod capabilities;
mod capabilities_area;
mod capability_sent;
mod capability_sets;
mod cells;
mod channel;
mod charts;
mod comments;
mod convert;
mod database;
mod file_database;
mod following;
mod host;
mod hosts;
mod joined;
mod linked;
mod linked_calls;
mod local_model;
mod markdown;
mod moving;
mod opening;
mod private_text;
mod provider_setup;
mod reach;
mod reader;
mod record;
mod render;
mod routine_requests;
mod row_ids;
mod row_pages;
mod scheduled_tasks;
mod screen;
mod service;
mod several_rows;
mod several_values;
mod skills;
mod source;
mod space;
mod stream;
mod sub_groups;
mod t3;
mod table_files;
mod templates;
#[cfg(feature = "test-harness")]
mod test_entry;
mod tidy;
mod typing;
mod typing_model;
mod typing_templates;
mod values;
mod waiting;
mod workspace;
