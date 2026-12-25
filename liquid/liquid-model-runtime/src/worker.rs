use std::{
    io::{self, Read, Write},
    process::ExitCode,
};

use confined_worker::{Confinement, close_what_the_host_left_open, frame, read_frame};

use crate::engine::{Engine, Failure};
use crate::protocol::{Decide, MAX_LABELS, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Part, Response};

const MODEL_FILE: i32 = 2;
const TRIED: &str = "Ready";

struct Labels {
    names: Vec<String>,
    tokens: Vec<i32>,
}

impl Labels {
    fn of(engine: &Engine) -> Result<Self, Failure> {
        let letters = || (b'A'..=b'Z').map(char::from);
        let pairs = letters().flat_map(|first| letters().map(move |then| format!("{first}{then}")));
        let mut labels = Self {
            names: Vec::new(),
            tokens: Vec::new(),
        };
        for name in letters().map(String::from).chain(pairs) {
            if let [token] = engine.tokens(&name, false)?[..]
                && labels.names.len() < MAX_LABELS
            {
                labels.names.push(name);
                labels.tokens.push(token);
            }
        }
        Ok(labels)
    }
}

fn failed(failure: Failure) -> Response {
    match failure {
        Failure::NoGraphics => Response::NoGraphics,
        Failure::TooLong => Response::TooLong,
        Failure::NoContext => Response::Failed {
            reason: "there is not enough memory for the text".into(),
        },
        Failure::NotFinished => Response::Failed {
            reason: "the model did not finish the text".into(),
        },
        Failure::Other(reason) => Response::Failed {
            reason: reason.into(),
        },
    }
}

fn opened() -> Result<(Engine, Labels), Failure> {
    let mut engine = Engine::open(MODEL_FILE)?;
    let labels = Labels::of(&engine)?;
    let word = Part {
        text: TRIED.into(),
        mark: false,
    };
    let tried = engine.decide(&[word], &labels.tokens);
    tried.map_err(|failure| match failure {
        Failure::NoContext | Failure::NotFinished => Failure::NoGraphics,
        other => other,
    })?;
    Ok((engine, labels))
}

fn decided(engine: &mut Engine, labels: &Labels, request: &[u8]) -> Response {
    let Ok(Decide { prompt, options }) = serde_json::from_slice(request) else {
        return failed(Failure::Other("the request cannot be read"));
    };
    let Some(labels) = labels.tokens.get(..options) else {
        return failed(Failure::Other("the question has too many options"));
    };
    match engine.decide(&prompt, labels) {
        Ok(scores) => Response::Scores { scores },
        Err(failure) => failed(failure),
    }
}

fn serve(input: &mut impl Read, output: &mut impl Write) -> Option<()> {
    let mut answer = |response: &Response| {
        let frame = frame(response, MAX_RESPONSE_BYTES).ok()?;
        output.write_all(&frame).and_then(|()| output.flush()).ok()
    };
    let (mut engine, labels) = match opened() {
        Ok(opened) => opened,
        Err(failure) => return answer(&failed(failure)),
    };
    answer(&Response::Ready {
        labels: labels.names.clone(),
    })?;
    while let Some(request) = read_frame(input, MAX_REQUEST_BYTES).ok()? {
        answer(&decided(&mut engine, &labels, &request))?;
    }
    Some(())
}

pub fn worker_main(args: impl IntoIterator<Item = String>) -> ExitCode {
    if Confinement::from_args(&mut args.into_iter()).is_none() {
        eprintln!(
            "liquid-model-worker runs only when its host confines it: pass --confinement seatbelt"
        );
        return ExitCode::from(2);
    }
    let closed = close_what_the_host_left_open();
    match closed.map(|()| serve(&mut io::stdin().lock(), &mut io::stdout().lock())) {
        Ok(Some(())) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}
