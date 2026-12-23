use serde::Serialize;

use crate::Error;

const WHOLE: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ask {
    pub instruction: String,
    pub row: Vec<(String, String)>,
    pub examples: Vec<Example>,
    pub questions: Vec<Question>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Example {
    pub row: Vec<(String, String)>,
    pub answers: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Question {
    pub field: String,
    pub options: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub percents: Vec<u8>,
    pub unsure: Option<u8>,
}

impl Answer {
    fn fits(&self, question: &Question) -> bool {
        let given = || self.percents.iter().chain(&self.unsure);
        let sum: usize = given().map(|percent| usize::from(*percent)).sum();
        self.percents.len() == question.options.len()
            && given().all(|percent| usize::from(*percent) <= WHOLE)
            && sum.abs_diff(WHOLE) <= given().count()
    }
}

impl Ask {
    pub(crate) fn check(&self, answers: &[Answer]) -> Result<(), Error> {
        let mut pairs = answers.iter().zip(&self.questions);
        match answers.len() == self.questions.len() && pairs.all(|(given, to)| given.fits(to)) {
            true => Ok(()),
            false => Err(Error::Refused("the model gave no usable answer".into())),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelFailure {
    Canceled,
    Missing,
    Stopped(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelInfo {
    pub name: String,
    pub maker: String,
    pub license: String,
    pub license_url: String,
    pub source: String,
    pub bytes: u64,
    pub memory: u64,
    pub update: Option<u64>,
    pub millis_per_row: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub loaded: u64,
    pub total: u64,
    pub seconds_left: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelState {
    TooLittleMemory { needs: u64, has: u64 },
    NoGraphics,
    Missing,
    Loading(Progress),
    Paused(Progress),
    Interrupted(Progress),
    NoSpace { needs: u64, free: u64 },
    WrongFile,
    Checking,
    Ready,
    Removing,
}

pub trait LocalModel: Send + Sync {
    fn info(&self) -> ModelInfo;
    fn state(&self) -> ModelState;
    fn load(&self);
    fn pause(&self);
    fn remove(&self);
    fn watch(&self, changed: Box<dyn Fn() + Send + Sync>);
    fn decide(&self, ask: &Ask) -> Result<Vec<Answer>, ModelFailure>;
    fn cancel(&self);
}
