use crate::runtime::{
    responses::{
        MAX_RESPONSES_DECODED_STREAM_BYTES, MAX_RESPONSES_EVENT_BYTES,
        MAX_RESPONSES_LINE_BYTES, ParsedSseStream, SseDecoder,
    },
    types::RuntimeError,
};

fn parse_sse_stream(source: impl AsRef<str>) -> Result<Vec<serde_json::Value>, RuntimeError> {
    Ok(parse_sse_stream_with_metadata(source)?.values)
}

fn parse_sse_stream_with_metadata(
    source: impl AsRef<str>,
) -> Result<ParsedSseStream, RuntimeError> {
    let mut decoder = SseDecoder::default();
    decoder.push(source.as_ref().as_bytes())?;
    decoder.finish()
}

fn sse_array_event_with_canonical_size(target: usize) -> String {
    const ITEMS_PER_LINE: usize = 32_000;
    assert!(target >= 5);
    let item_count = (target - 1) / 4;
    let base_size = 4 * item_count + 1;
    let first_item_length = target - base_size + 1;
    let mut event = format!("data:[\"{}\",\n", "x".repeat(first_item_length));

    for index in 1..item_count {
        if (index - 1) % ITEMS_PER_LINE == 0 {
            event.push_str("data:");
        }
        event.push_str("\"x\"");
        if index + 1 != item_count {
            event.push(',');
        } else {
            event.push(']');
        }
        if index % ITEMS_PER_LINE == 0 || index + 1 == item_count {
            event.push('\n');
        }
    }
    event.push('\n');
    event
}

#[test]
fn responses_line_budget() {
    let accepted = format!(":{}\n\n", "x".repeat(MAX_RESPONSES_LINE_BYTES - 1));
    assert!(parse_sse_stream(accepted).is_ok());
    let rejected = format!(":{}\n\n", "x".repeat(MAX_RESPONSES_LINE_BYTES));
    assert!(parse_sse_stream(rejected).is_err());
}

#[test]
fn responses_decoded_stream_budget_is_checked_before_retention() {
    const BULK_ITEM_BYTES: usize = 1_000_000;
    let bulk_event = sse_array_event_with_canonical_size(BULK_ITEM_BYTES);
    let exact_count = MAX_RESPONSES_DECODED_STREAM_BYTES / BULK_ITEM_BYTES;
    let remainder = MAX_RESPONSES_DECODED_STREAM_BYTES % BULK_ITEM_BYTES;
    let remainder_event = sse_array_event_with_canonical_size(remainder);
    let mut decoder = SseDecoder::default();

    for _ in 0..exact_count {
        decoder
            .push(bulk_event.as_bytes())
            .expect("bounded bulk event");
    }
    decoder
        .push(remainder_event.as_bytes())
        .expect("exact decoded stream budget");
    assert_eq!(
        decoder.decoded_stream_bytes(),
        MAX_RESPONSES_DECODED_STREAM_BYTES
    );
    assert_eq!(decoder.retained_value_count(), exact_count + 1);

    assert!(decoder.push(b"data:true\n\n").is_err());
    assert_eq!(
        decoder.decoded_stream_bytes(),
        MAX_RESPONSES_DECODED_STREAM_BYTES
    );
    assert_eq!(decoder.retained_value_count(), exact_count + 1);
}

#[test]
fn responses_reject_data_after_the_terminal_sentinel() {
    let trailing_data = parse_sse_stream("data:[DONE]\n\ndata:{}\n\n")
        .expect_err("data after the terminal sentinel is rejected");
    assert!(
        trailing_data
            .to_string()
            .contains("data after its terminal sentinel")
    );
}

#[test]
fn responses_reject_duplicate_json_object_keys() {
    let error = parse_sse_stream(
        "data:{\"type\":\"response.created\",\"type\":\"response.completed\"}\n\n",
    )
    .expect_err("ambiguous SSE JSON is rejected");

    assert!(
        error.to_string().contains("duplicate JSON object key"),
        "{error}"
    );
}

#[test]
fn responses_incremental_chunk_boundaries_preserve_sse_semantics() {
    let mut decoder = SseDecoder::default();
    decoder.push(b"data: {\"first\":").expect("first chunk");
    decoder.push(b"1}\r").expect("split carriage return");
    decoder
        .push(b"\n\ndata: {\"second\":2}\n\ndata:[DO")
        .expect("middle chunk");
    decoder.push(b"NE]\n\n").expect("terminal chunk");

    let parsed = decoder.finish().expect("incremental stream");
    assert_eq!(
        parsed.values,
        vec![
            serde_json::json!({"first": 1}),
            serde_json::json!({"second": 2})
        ]
    );
    assert_eq!(parsed.dispatched_events, 3);
    assert!(parsed.terminal_sentinel);
}

#[test]
fn terminal_event_decoding_is_independent_of_chunking() {
    const LINE_BYTES: usize = 64 * 1024;
    let budget = MAX_RESPONSES_DECODED_STREAM_BYTES + MAX_RESPONSES_EVENT_BYTES;
    let base = "data:{\"type\":\"response.completed\",\"response\":{\"id\":\"\"}}\n\n";
    let completion = format!(
        "data:{{\"type\":\"response.completed\",\"response\":{{\"id\":\"{}\"}}}}\n\n",
        "r".repeat(LINE_BYTES - base.len())
    );
    assert_eq!(completion.len(), LINE_BYTES);
    let comment = format!(":{}\n", "x".repeat(LINE_BYTES - 2));
    let mut stream = comment.repeat(budget / LINE_BYTES - 1);
    stream.push_str(&completion);
    stream.push('\n');

    let mut one_push = SseDecoder::ending_at_terminal_event();
    one_push
        .push(stream.as_bytes())
        .expect("the completion ends the reply within the wire budget");
    assert!(one_push.reply_ended());

    let mut split_pushes = SseDecoder::ending_at_terminal_event();
    for chunk in stream.as_bytes().chunks(4096) {
        split_pushes
            .push(chunk)
            .expect("split pushes end the reply within the wire budget");
    }
    assert!(split_pushes.reply_ended());
}

#[test]
fn sse_decoder_accepts_cr_only_lines_and_an_initial_bom() {
    let completion = "data:{\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\"}}";
    for source in [
        format!("\u{feff}{completion}\n\n"),
        format!("{completion}\r\r"),
    ] {
        let values = parse_sse_stream(source).expect("line terminators and BOM are accepted");
        assert_eq!(values.len(), 1);
    }
}

#[test]
fn terminal_event_decoding_is_independent_of_chunking_at_crlf() {
    const LINE_BYTES: usize = 64 * 1024;
    let budget = MAX_RESPONSES_DECODED_STREAM_BYTES + MAX_RESPONSES_EVENT_BYTES;
    let comment = format!(":{}\r\n", "x".repeat(LINE_BYTES - 3));
    assert_eq!(comment.len(), LINE_BYTES);
    let split_at = LINE_BYTES - 1;
    let base = "data:{\"type\":\"response.completed\",\"response\":{\"id\":\"\"}}\n\n";
    for (extra_bytes, accepted) in [(0, true), (1, false)] {
        let completion = format!(
            "data:{{\"type\":\"response.completed\",\"response\":{{\"id\":\"{}\"}}}}\n\n",
            "r".repeat(LINE_BYTES - base.len() + extra_bytes)
        );
        let mut stream = comment.repeat(budget / LINE_BYTES - 1);
        stream.push_str(&completion);
        stream.push('\n');
        let bytes = stream.as_bytes();

        let mut one_push = SseDecoder::ending_at_terminal_event();
        let one = one_push.push(bytes);
        let mut split_pushes = SseDecoder::ending_at_terminal_event();
        let split = split_pushes
            .push(&bytes[..split_at])
            .and_then(|()| split_pushes.push(&bytes[split_at..]));

        assert_eq!(one.is_ok(), accepted, "one push, {extra_bytes} extra bytes");
        assert_eq!(
            split.is_ok(),
            accepted,
            "push split after a CR, {extra_bytes} extra bytes"
        );
    }
}
