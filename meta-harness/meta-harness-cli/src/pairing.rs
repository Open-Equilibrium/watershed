use std::io::{BufRead, IsTerminal, Write};

use tokio::sync::oneshot;

const PROMPT: &str = "Pairing code: ";
const LONGEST_LINE: u64 = 4096;

pub async fn code() -> Result<String, String> {
    if !std::io::stdin().is_terminal() {
        return code_from(std::io::stdin().lock());
    }
    let hidden = Hidden::new(std::io::stdin())
        .map_err(|e| format!("Could not hide the pairing code on this terminal: {e}"))?;
    eprint!("{PROMPT}");
    let _ = std::io::stderr().flush();
    let (sender, typed) = oneshot::channel();
    std::thread::spawn(move || sender.send(code_from(std::io::stdin().lock())));
    let code = tokio::select! {
        code = typed => code.unwrap_or_else(|_| Err("Could not read the pairing code.".to_owned())),
        _ = tokio::signal::ctrl_c() => Err("No pairing code was given.".to_owned()),
    };
    drop(hidden);
    eprintln!();
    code
}

fn code_from(input: impl BufRead) -> Result<String, String> {
    let mut line = String::new();
    input
        .take(LONGEST_LINE)
        .read_line(&mut line)
        .map_err(|e| format!("Could not read the pairing code: {e}"))?;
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
    }

    #[cfg(unix)]
    #[test]
    fn a_terminal_shows_nothing_of_the_code_and_echoes_again_afterwards() {
        use std::io::Read;

        use rustix::fs::{Mode, OFlags};
        use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};

        let screen = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&screen).unwrap();
        unlockpt(&screen).unwrap();
        let name = ptsname(&screen, Vec::new()).unwrap();
        let open = || {
            let terminal =
                rustix::fs::open(&name, OFlags::RDWR | OFlags::NOCTTY, Mode::empty()).unwrap();
            std::fs::File::from(terminal)
        };
        let terminal = open();
        let mut screen = std::fs::File::from(screen);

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
}
