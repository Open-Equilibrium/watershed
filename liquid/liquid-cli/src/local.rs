use liquid_channel::Failure;

use crate::protocol::Connection;

const NOT_RUNNING: &str = "Liquid is not running; open the Workspace in Liquid first.";

#[cfg(unix)]
pub(super) fn open() -> Result<Connection, Failure> {
    use std::io::BufReader;
    use std::os::unix::net::UnixStream;

    use liquid_channel::{CLIENT_WAIT, LONGEST_ANSWER};

    use crate::protocol::failed;

    let path = liquid_channel::socket_path().map_err(failed)?;
    let stream = UnixStream::connect(&path).map_err(|error| unreachable(&path, &error))?;
    stream.set_read_timeout(Some(CLIENT_WAIT)).map_err(failed)?;
    stream
        .set_write_timeout(Some(CLIENT_WAIT))
        .map_err(failed)?;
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
