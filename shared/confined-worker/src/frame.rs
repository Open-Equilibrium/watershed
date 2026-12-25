use crate::Failure;
use serde::Serialize;
use std::io::{self, Read};

pub fn frame(message: &impl Serialize, max: usize) -> Result<Vec<u8>, Failure> {
    let payload = serde_json::to_vec(message).expect("a protocol message serializes");
    if payload.len() > max {
        return Err(Failure::TooBig(max));
    }
    Ok(frame_bytes(&payload))
}

pub fn frame_bytes(payload: &[u8]) -> Vec<u8> {
    let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
    frame.extend(payload);
    frame
}

pub fn read_frame(input: &mut impl Read, max: usize) -> Result<Option<Vec<u8>>, Failure> {
    let failed = |error: io::Error| Failure::Channel(error.to_string());
    let mut header = [0; 4];
    match input.read_exact(&mut header) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        outcome => outcome.map_err(failed)?,
    }
    let len = u32::from_be_bytes(header) as usize;
    if len > max {
        return Err(Failure::TooBig(max));
    }
    let mut payload = vec![0; len];
    input.read_exact(&mut payload).map_err(failed)?;
    Ok(Some(payload))
}
