use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, Instant},
};

use confined_worker::{Confinement, Failure, Launch, Process, frame, shipped_program};
use liquid_core::{Answer, Ask};

use crate::decision::{answer, prompt};
use crate::protocol::{Decide, MAX_LABELS, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Part, Response};

pub const SEATBELT_PROFILE: &str = r#"(version 1)
(deny default)
(allow process-exec (literal (param "WORKER")))
(allow sysctl-read (sysctl-name "hw.memsize" "hw.pagesize_compat" "kern.osproductversion"))
(allow file-read* (literal "/") (subpath "/System/Library/Extensions"))
(allow file-read-metadata (literal (param "FOLDER")))
(allow iokit-open-user-client (iokit-user-client-class "AGXDeviceUserClient"))
(allow mach-lookup (global-name "com.apple.MTLCompilerService"))
(deny process-info*)
(allow process-info* (target self))
(deny process-info-codesignature)
(deny iokit-get-properties)
(allow iokit-get-properties (iokit-property "MetalPluginName" "MetalPluginClassName"))
(deny syscall-unix (syscall-number SYS_gethostuuid SYS_getfsstat SYS_getfsstat64 SYS_getlogin))
(deny syscall-unix (syscall-number SYS_getpgid SYS_getsid SYS_getpriority SYS_kqueue))
(deny syscall-mig (kernel-mig-routine io_object_get_class io_registry_create_iterator))
(deny syscall-mig (kernel-mig-routine io_registry_entry_create_iterator io_registry_entry_get_child_iterator))
(deny syscall-mig (kernel-mig-routine io_registry_entry_get_parent_iterator io_registry_entry_get_name))
(deny syscall-mig (kernel-mig-routine io_registry_entry_get_name_in_plane io_registry_entry_get_location_in_plane))
(deny syscall-mig (kernel-mig-routine io_registry_entry_get_path io_registry_entry_get_path_ool))
(deny syscall-mig (kernel-mig-routine io_registry_entry_from_path io_registry_entry_from_path_ool))
"#;

const WORKER: &str = "liquid-model-worker";
const OPENING: Duration = Duration::from_secs(120);
const DECIDING: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperFailure {
    NoGraphics,
    Stopped(String),
}

pub struct Helper {
    process: Process,
    labels: OnceLock<Vec<String>>,
}

pub fn worker_program(executable: &Path) -> Result<PathBuf, HelperFailure> {
    Ok(shipped_program(executable, "Helpers", WORKER)?)
}

fn stopped(reason: &str) -> HelperFailure {
    HelperFailure::Stopped(reason.into())
}

impl From<Failure> for HelperFailure {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::NotStarted(reason) | Failure::Channel(reason) => Self::Stopped(reason),
            Failure::TooBig(_) => stopped("the text is too long for the model"),
            Failure::TimedOut => stopped("the model took too long"),
            Failure::Stopped => stopped("the model's process ended"),
        }
    }
}

fn read(payload: &[u8]) -> Result<Response, HelperFailure> {
    serde_json::from_slice(payload).map_err(|_| stopped("the model's process sent no answer"))
}

fn are_labels(labels: &[String]) -> bool {
    let is_label = |label: &String| {
        !label.is_empty() && label.len() <= 2 && label.bytes().all(|b| b.is_ascii_uppercase())
    };
    labels.len() <= MAX_LABELS
        && labels.iter().all(is_label)
        && labels.is_sorted_by(|a, b| (a.len(), a) < (b.len(), b))
}

impl Helper {
    pub fn start(
        program: &Path,
        confinement: Confinement,
        file: File,
    ) -> Result<Self, HelperFailure> {
        let process = Process::start(Launch {
            program,
            profile: SEATBELT_PROFILE,
            confinement,
            flag: None,
            stderr: file.into(),
            max_response: MAX_RESPONSE_BYTES,
        })?;
        Ok(Self {
            process,
            labels: OnceLock::new(),
        })
    }

    pub fn ready(&self) -> Result<(), HelperFailure> {
        if self.labels.get().is_some() {
            return Ok(());
        }
        match read(&self.process.receive(Instant::now() + OPENING)?)? {
            Response::Ready { labels } if are_labels(&labels) => {
                let _ = self.labels.set(labels);
                Ok(())
            }
            Response::NoGraphics => Err(HelperFailure::NoGraphics),
            Response::Failed { reason } => Err(HelperFailure::Stopped(reason)),
            _ => Err(stopped("the model's process sent no answer")),
        }
    }

    pub fn stop(&self) {
        self.process.stop();
    }

    pub fn running(&self) -> bool {
        self.process.running()
    }

    pub fn id(&self) -> u32 {
        self.process.id()
    }

    pub fn decide(&self, ask: &Ask) -> Result<Vec<Answer>, HelperFailure> {
        self.ready()?;
        (0..ask.questions.len())
            .map(|at| self.answer(ask, at))
            .collect()
    }

    fn answer(&self, ask: &Ask, at: usize) -> Result<Answer, HelperFailure> {
        let labels = self.labels.get().map_or(&[][..], Vec::as_slice);
        let mut examples = &ask.examples[..];
        loop {
            let prompt = prompt(ask, at, examples, labels)
                .ok_or_else(|| stopped("the field has too many options for the model"))?;
            let options = ask.questions[at].options.len() + 1;
            if let Some(scores) = self.scores(prompt, options)? {
                let given = Some(scores).filter(|scores| scores.len() == options);
                return given
                    .and_then(|scores| answer(&scores))
                    .ok_or_else(|| stopped("the model gave no usable answer"));
            }
            if examples.is_empty() {
                return Err(stopped("the text is too long for the model"));
            }
            examples = &examples[examples.len().div_ceil(2)..];
        }
    }

    fn scores(&self, prompt: Vec<Part>, options: usize) -> Result<Option<Vec<f32>>, HelperFailure> {
        let request = frame(&Decide { prompt, options }, MAX_REQUEST_BYTES)?;
        let answered = self.process.exchange(request, Instant::now() + DECIDING)?;
        match read(&answered)? {
            Response::Scores { scores } => Ok(Some(scores)),
            Response::TooLong => Ok(None),
            Response::Failed { reason } => Err(HelperFailure::Stopped(reason)),
            _ => Err(stopped("the model's process sent no answer")),
        }
    }
}
