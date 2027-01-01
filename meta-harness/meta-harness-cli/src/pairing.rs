use std::io::{BufRead, IsTerminal, Write};

use tokio::sync::oneshot;

const LONGEST_LINE: usize = 4096;

pub async fn interruptible<T>(work: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    read_until_interrupted(
        work,
        "Interrupted. Run meta host list to see whether the host was linked.",
    )
    .await
}

async fn read_until_interrupted<T>(
    work: impl Future<Output = Result<T, String>>,
    message: &str,
) -> Result<T, String> {
    let interrupted =
        interruption().map_err(|e| format!("Could not listen for an interruption: {e}"))?;
    tokio::select! {
        done = work => done,
        () = interrupted => {
            eprintln!();
            Err(message.to_owned())
        }
    }
}

#[cfg(unix)]
fn interruption() -> std::io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
    })
}

#[cfg(windows)]
fn interruption() -> std::io::Result<impl Future<Output = ()>> {
    let mut interrupt = tokio::signal::windows::ctrl_c()?;
    let mut stop = tokio::signal::windows::ctrl_break()?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = stop.recv() => {}
        }
    })
}

pub async fn code() -> Result<String, String> {
    read("Pairing code: ", |_| code_from(std::io::stdin().lock())).await
}

pub async fn value() -> Result<String, String> {
    let input = read("MCP value: ", |terminal| {
        crate::value_from(std::io::stdin().lock(), terminal)
    });
    read_until_interrupted(input, "Interrupted. The value was not changed.").await
}

async fn read(
    prompt: &str,
    from: impl FnOnce(bool) -> Result<String, String> + Send + 'static,
) -> Result<String, String> {
    let terminal = std::io::stdin().is_terminal();
    let hidden = if terminal {
        let hidden = Hidden::new(std::io::stdin())
            .map_err(|e| format!("Could not hide input on this terminal: {e}"))?;
        eprint!("{prompt}");
        let _ = std::io::stderr().flush();
        Some(hidden)
    } else {
        None
    };
    let (sender, typed) = oneshot::channel();
    std::thread::spawn(move || sender.send(from(terminal)));
    let code = typed
        .await
        .unwrap_or_else(|_| Err("Could not read standard input.".to_owned()));
    if hidden.is_some() {
        drop(hidden);
        eprintln!();
    }
    code
}

fn code_from(input: impl BufRead) -> Result<String, String> {
    let mut line = String::new();
    input
        .take(LONGEST_LINE as u64 + 1)
        .read_line(&mut line)
        .map_err(|e| format!("Could not read the pairing code: {e}"))?;
    if line.len() > LONGEST_LINE {
        return Err("That line is too long for a pairing code.".to_owned());
    }
    match line.trim() {
        "" => Err("No pairing code was given.".to_owned()),
        code => Ok(code.to_owned()),
    }
}

#[cfg(unix)]
struct Hidden<T: std::os::fd::AsFd> {
    terminal: T,
    before: rustix::termios::Termios,
}

#[cfg(unix)]
impl<T: std::os::fd::AsFd> Hidden<T> {
    fn new(terminal: T) -> std::io::Result<Self> {
        use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
        let before = tcgetattr(&terminal)?;
        let mut quiet = before.clone();
        quiet
            .local_modes
            .remove(LocalModes::ECHO | LocalModes::ECHONL);
        tcsetattr(&terminal, OptionalActions::Flush, &quiet)?;
        Ok(Self { terminal, before })
    }
}

#[cfg(unix)]
impl<T: std::os::fd::AsFd> Drop for Hidden<T> {
    fn drop(&mut self) {
        use rustix::termios::{OptionalActions, tcsetattr};
        let _ = tcsetattr(&self.terminal, OptionalActions::Now, &self.before);
    }
}

#[cfg(windows)]
struct Hidden<T: std::os::windows::io::AsRawHandle> {
    terminal: T,
    before: u32,
}

#[cfg(windows)]
impl<T: std::os::windows::io::AsRawHandle> Hidden<T> {
    fn new(terminal: T) -> std::io::Result<Self> {
        use windows_sys::Win32::System::Console::{
            ENABLE_ECHO_INPUT, GetConsoleMode, SetConsoleMode,
        };
        let mut before = 0;
        let handle = terminal.as_raw_handle();
        let hidden = unsafe {
            GetConsoleMode(handle, &mut before) != 0
                && SetConsoleMode(handle, before & !ENABLE_ECHO_INPUT) != 0
        };
        if hidden {
            Ok(Self { terminal, before })
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
}

#[cfg(windows)]
impl<T: std::os::windows::io::AsRawHandle> Drop for Hidden<T> {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Console::SetConsoleMode;
        unsafe { SetConsoleMode(self.terminal.as_raw_handle(), self.before) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_is_the_first_line_without_its_ends() {
        for input in ["ABC-123\n", "ABC-123\r\n", "  ABC-123", "ABC-123\nmore\n"] {
            assert_eq!(
                code_from(input.as_bytes()).as_deref(),
                Ok("ABC-123"),
                "{input:?}"
            );
        }
        for input in ["", "\n", "  \r\n"] {
            assert!(code_from(input.as_bytes()).is_err(), "{input:?}");
        }
        let padded = |length: usize| format!("{:length$}", "ABC-123");
        let longest = padded(LONGEST_LINE - 1) + "\nmore";
        assert_eq!(code_from(longest.as_bytes()).as_deref(), Ok("ABC-123"));
        let too_long = padded(LONGEST_LINE) + "more\n";
        assert!(code_from(too_long.as_bytes()).is_err());
    }

    #[cfg(unix)]
    fn terminal() -> (std::fs::File, impl Fn() -> std::fs::File) {
        use rustix::fs::{Mode, OFlags};
        use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};

        let screen = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&screen).unwrap();
        unlockpt(&screen).unwrap();
        let name = ptsname(&screen, Vec::new()).unwrap();
        let open = move || {
            let terminal =
                rustix::fs::open(&name, OFlags::RDWR | OFlags::NOCTTY, Mode::empty()).unwrap();
            std::fs::File::from(terminal)
        };
        (std::fs::File::from(screen), open)
    }

    #[cfg(unix)]
    #[test]
    fn a_terminal_shows_nothing_of_the_code_and_echoes_again_afterwards() {
        use std::io::Read;

        let (mut screen, open) = terminal();
        let terminal = open();

        let hidden = Hidden::new(&terminal).unwrap();
        screen.write_all(b"SECRET\n").unwrap();
        let read = code_from(std::io::BufReader::new(open()));
        assert_eq!(read.as_deref(), Ok("SECRET"));
        drop(hidden);
        screen.write_all(b"shown\n").unwrap();
        assert_eq!(
            code_from(std::io::BufReader::new(open())).as_deref(),
            Ok("shown")
        );

        let mut seen = [0; 64];
        let count = screen.read(&mut seen).unwrap();
        assert_eq!(&seen[..count], b"shown\r\n");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_interruption_ends_the_work_that_is_waited_for() {
        use rustix::process::{Signal, getpid, kill_process};

        for signal in [Signal::INT, Signal::TERM] {
            let ended = interruptible(async {
                kill_process(getpid(), signal).unwrap();
                std::future::pending::<Result<(), String>>().await
            });
            assert!(ended.await.unwrap_err().contains("Interrupted"));
        }
        assert_eq!(interruptible(async { Ok(7) }).await, Ok(7));
    }
}
