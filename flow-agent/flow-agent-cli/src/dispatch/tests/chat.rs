use super::super::chat::{CHAT_REFERENCE_REQUIRED, read_chat_reference};
use flow_agent_core::RuntimeError;
use std::io::Cursor;

#[test]
fn chat_reader_rejects_increasing_overlong_references_before_consuming_the_tail() {
    let utf8_byte_bound = (core_script::MAX_BLOCK_NAME_CHARS + 1) * 4;
    for input_chars in [core_script::MAX_BLOCK_NAME_CHARS + 1, utf8_byte_bound * 8] {
        let mut input = vec![b'x'; input_chars];
        input.push(b'\n');
        let input_len = input.len() as u64;
        let mut reader = Cursor::new(input);
        let result = read_chat_reference(&mut reader);

        assert!(
            reader.position() < input_len,
            "{input_chars} overlong input characters must fail before consuming the tail"
        );
        assert!(
            matches!(result, Err(RuntimeError::Usage(message)) if message == CHAT_REFERENCE_REQUIRED),
            "{input_chars} overlong input characters must be a usage error"
        );
    }
}
