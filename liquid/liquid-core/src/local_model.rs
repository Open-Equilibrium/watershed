#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub instruction: String,
    pub row: Vec<(String, String)>,
    pub examples: Vec<Example>,
    pub questions: Vec<Question>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Example {
    pub row: Vec<(String, String)>,
    pub answers: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub field: String,
    pub options: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub percents: Vec<u8>,
    pub unsure: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelFailure {
    Canceled,
    Missing,
    Stopped(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub loaded: u64,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelState {
    Impossible(String),
    Missing,
    Loading(Progress),
    Paused(Progress),
    Checking,
    Ready,
    Failed(String),
    Removing,
}

pub trait LocalModel: Send + Sync {
    fn state(&self) -> ModelState;
    fn decide(&self, ask: &Ask) -> Result<Vec<Answer>, ModelFailure>;
    fn cancel(&self);
}
