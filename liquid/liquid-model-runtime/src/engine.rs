use std::{
    ffi::{c_char, c_int},
    ptr::NonNull,
};

use crate::protocol::Part;

const NO_GRAPHICS: c_int = 1;
const NOT_LOADED: c_int = 2;
const NO_CONTEXT: c_int = 3;
const SIZES: [u32; 3] = [2048, 4096, 8192];

#[repr(C)]
struct Opened {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn engine_open(descriptor: c_int, opened: *mut *mut Opened) -> c_int;
    fn engine_tokens(
        engine: *const Opened,
        text: *const c_char,
        length: i32,
        special: bool,
        tokens: *mut i32,
        room: i32,
    ) -> i32;
    fn engine_decide(
        engine: *mut Opened,
        size: u32,
        tokens: *const i32,
        count: i32,
        labels: *const i32,
        options: i32,
        scores: *mut f32,
    ) -> c_int;
}

pub(crate) struct Engine(NonNull<Opened>);

pub(crate) enum Failure {
    NoGraphics,
    TooLong,
    NoContext,
    NotFinished,
    Other(&'static str),
}

fn outcome(code: c_int) -> Result<(), Failure> {
    match code {
        0 => Ok(()),
        NO_GRAPHICS => Err(Failure::NoGraphics),
        NOT_LOADED => Err(Failure::Other("the model file could not be loaded")),
        NO_CONTEXT => Err(Failure::NoContext),
        _ => Err(Failure::NotFinished),
    }
}

impl Engine {
    pub(crate) fn open(descriptor: c_int) -> Result<Self, Failure> {
        let mut opened = std::ptr::null_mut();
        outcome(unsafe { engine_open(descriptor, &raw mut opened) })?;
        let opened = NonNull::new(opened);
        opened
            .map(Self)
            .ok_or(Failure::Other("the model file could not be loaded"))
    }

    pub(crate) fn tokens(&self, text: &str, mark: bool) -> Result<Vec<i32>, Failure> {
        let length = i32::try_from(text.len()).map_err(|_| Failure::TooLong)?;
        let mut tokens = vec![0; text.len() + 1];
        let room = i32::try_from(tokens.len()).map_err(|_| Failure::TooLong)?;
        let (engine, text) = (self.0.as_ptr(), text.as_ptr().cast());
        let count = unsafe { engine_tokens(engine, text, length, mark, tokens.as_mut_ptr(), room) };
        let count = usize::try_from(count).map_err(|_| Failure::TooLong)?;
        tokens.truncate(count);
        Ok(tokens)
    }

    pub(crate) fn decide(&mut self, prompt: &[Part], labels: &[i32]) -> Result<Vec<f32>, Failure> {
        let mut tokens = Vec::new();
        for part in prompt {
            tokens.extend(self.tokens(&part.text, part.mark)?);
        }
        let fits = |size: &&u32| tokens.len() < **size as usize;
        let size = SIZES.iter().find(fits).ok_or(Failure::TooLong)?;
        let mut scores = vec![0.0; labels.len()];
        outcome(unsafe {
            engine_decide(
                self.0.as_ptr(),
                *size,
                tokens.as_ptr(),
                tokens.len() as i32,
                labels.as_ptr(),
                labels.len() as i32,
                scores.as_mut_ptr(),
            )
        })?;
        Ok(scores)
    }
}
