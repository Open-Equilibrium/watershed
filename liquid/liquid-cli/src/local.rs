#[cfg(unix)]
use std::os::unix::net::UnixStream;

use liquid_channel::Failure;

use crate::protocol::Connection;

const NOT_RUNNING: &str = "Liquid is not running; open the Workspace in Liquid first.";

#[cfg(unix)]
pub(super) fn open() -> Result<Connection, Failure> {
    let path = liquid_channel::socket_path().map_err(crate::protocol::failed)?;
    connection(UnixStream::connect(&path).map_err(|error| unreachable(&path, &error))?)
}

#[cfg(unix)]
fn connection(stream: UnixStream) -> Result<Connection, Failure> {
    use std::io::{BufReader, ErrorKind};

    use liquid_channel::{CLIENT_WAIT, LONGEST_ANSWER};

    use crate::protocol::failed;

    let closed_or_set = |set: std::io::Result<()>| match set {
        Err(error) if error.kind() != ErrorKind::InvalidInput => Err(failed(error)),
        _ => Ok(()),
    };
    closed_or_set(stream.set_read_timeout(Some(CLIENT_WAIT)))?;
    closed_or_set(stream.set_write_timeout(Some(CLIENT_WAIT)))?;
    Ok(Connection {
        writer: Box::new(stream.try_clone().map_err(failed)?),
        reader: Box::new(BufReader::new(stream)),
        unanswered: || failed("Liquid closed the channel without an answer."),
        patience: LONGEST_ANSWER,
        unheard: false,
        _ends: None,
    })
}

#[cfg(not(unix))]
pub(super) fn open() -> Result<Connection, Failure> {
    Err(Failure::new("not_running", NOT_RUNNING))
}

#[cfg(unix)]
fn unreachable(path: &std::path::Path, error: &std::io::Error) -> Failure {
    use std::io::ErrorKind;

    if let Ok(reason) = std::fs::read_to_string(liquid_channel::off_path(path)) {
        return Failure::new("channel_off", reason.trim());
    }
    match error.kind() {
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => {
            Failure::new("not_running", NOT_RUNNING)
        }
        ErrorKind::PermissionDenied => Failure::new(
            "permission_denied",
            format!("liq may not open Liquid's channel: {error}"),
        ),
        _ => crate::protocol::failed(error),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    use super::connection;

    #[test]
    fn an_answer_is_read_though_liquid_has_closed_the_channel() {
        let (stream, mut liquid) = UnixStream::pair().unwrap();
        liquid.write_all(b"full\n").unwrap();
        drop(liquid);
        let mut connection = connection(stream).expect("a connection");
        assert_eq!(connection.answer().ok().as_deref(), Some("full\n"));
    }
}
