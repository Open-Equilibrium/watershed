use crate::runtime::{
    fs_guards::{
        decode_utf8, for_each_reader_line_with_limit, read_opened_file_with_limit,
    },
    types::RuntimeError,
};
use std::{
    io::{self},
    path::Path,
};

#[test]
fn bounded_line_reader_consumes_at_most_one_byte_beyond_limit() {
    let mut source = io::Cursor::new(vec![b'x'; 64]);
    let mut visits = 0usize;

    let err = for_each_reader_line_with_limit(&mut source, Path::new("growing.jsonl"), 8, |_| {
        visits += 1;
        Ok(())
    })
    .expect_err("newline-free growth beyond the byte limit is rejected");

    assert!(err.to_string().contains("9 bytes exceeds max 8"), "{err}");
    assert_eq!(source.position(), 9);
    assert_eq!(visits, 0);
}

#[test]
fn bounded_readers_preserve_lines_and_reject_invalid_input() {
    let source = b"first\nsecond";
    let mut observed = Vec::new();
    assert_eq!(
        for_each_reader_line_with_limit(
            io::Cursor::new(source),
            Path::new("records.jsonl"),
            source.len() as u64,
            |line| {
                observed.push(line.to_owned());
                Ok(())
            },
        )
        .expect("bounded lines"),
        source.len() as u64
    );
    assert_eq!(observed, ["first\n", "second"]);

    let visitor_error = for_each_reader_line_with_limit(
        io::Cursor::new(b"line\n"),
        Path::new("records.jsonl"),
        5,
        |_| Err(RuntimeError::Protocol("visitor stopped".to_owned())),
    )
    .expect_err("visitor errors propagate");
    assert!(visitor_error.to_string().contains("visitor stopped"));

    let utf8_error = for_each_reader_line_with_limit(
        io::Cursor::new([0xff, b'\n']),
        Path::new("records.jsonl"),
        2,
        |_| Ok(()),
    )
    .expect_err("invalid UTF-8 rejects");
    assert!(utf8_error.to_string().contains("not valid UTF-8"));
    assert!(
        decode_utf8(Path::new("config.yaml"), vec![0xff])
            .expect_err("invalid config UTF-8 rejects")
            .to_string()
            .contains("not valid UTF-8")
    );

    assert_eq!(
        read_opened_file_with_limit(io::Cursor::new(b"data"), 4, Path::new("config.yaml"), 4)
            .expect("exact bounded file"),
        b"data"
    );
    for (source, declared_len) in [(&b"data"[..], 5), (&b"growing"[..], 4)] {
        assert!(
            read_opened_file_with_limit(
                io::Cursor::new(source),
                declared_len,
                Path::new("config.yaml"),
                4
            )
            .is_err(),
            "{source:?} with declared length {declared_len} must be rejected"
        );
    }
}
