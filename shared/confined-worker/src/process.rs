use crate::{Failure, Launch, read_frame};
use std::{
    io::{BufReader, Write},
    process::Child,
    sync::{
        Mutex, MutexGuard, PoisonError,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::Instant,
};

pub struct Process {
    child: Mutex<Child>,
    requests: Sender<Vec<u8>>,
    responses: Mutex<Receiver<Result<Vec<u8>, Failure>>>,
}

impl Process {
    pub fn start(launch: Launch) -> Result<Self, Failure> {
        let max_response = launch.max_response;
        let mut child = launch.spawn()?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let mut stdout = BufReader::new(child.stdout.take().expect("stdout is piped"));
        let (requests, frames) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || {
            frames
                .into_iter()
                .try_for_each(|frame| stdin.write_all(&frame))
        });
        let (responses, received) = mpsc::channel();
        thread::spawn(move || {
            while let Some(frame) = read_frame(&mut stdout, max_response).transpose() {
                let failed = frame.is_err();
                if responses.send(frame).is_err() || failed {
                    break;
                }
            }
        });
        Ok(Self {
            child: Mutex::new(child),
            requests,
            responses: Mutex::new(received),
        })
    }

    pub fn exchange(&self, frame: Vec<u8>, deadline: Instant) -> Result<Vec<u8>, Failure> {
        self.requests.send(frame).map_err(|_| Failure::Stopped)?;
        self.receive(deadline)
    }

    pub fn receive(&self, deadline: Instant) -> Result<Vec<u8>, Failure> {
        let left = deadline.saturating_duration_since(Instant::now());
        match locked(&self.responses).recv_timeout(left) {
            Ok(received) => received,
            Err(RecvTimeoutError::Timeout) => Err(Failure::TimedOut),
            Err(RecvTimeoutError::Disconnected) => Err(Failure::Stopped),
        }
    }

    pub fn id(&self) -> u32 {
        locked(&self.child).id()
    }

    pub fn running(&self) -> bool {
        matches!(locked(&self.child).try_wait(), Ok(None))
    }

    pub fn stop(&self) {
        let mut child = locked(&self.child);
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Process {
    fn drop(&mut self) {
        self.stop();
    }
}
