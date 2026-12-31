use rustix::{
    process::{Resource, Rlimit, setrlimit},
    thread::set_no_new_privs,
};
use std::io;

const SECCOMP: i64 = 317;
const SET_FILTER: i64 = 1;
const EVERY_THREAD: i64 = 1;

const NUMBER: u32 = 0;
const ARCHITECTURE: u32 = 4;
const SECOND_ARGUMENT: u32 = 24;
const THIRD_ARGUMENT: u32 = 32;

const LOAD: u16 = 0x20;
const IF_EQUAL: u16 = 0x15;
const IF_ANY_BIT: u16 = 0x45;
const ANSWER: u16 = 0x06;

const ALLOWED: u32 = 0x7fff_0000;
const NOT_PERMITTED: u32 = 0x0005_0001;
const X86_64: u32 = 0xc000_003e;
const EXECUTABLE: u32 = 4;
const WAKE_IN_OWN_PROCESS: u32 = 129;
const NO_CORE_NOT_EVEN_TO_A_PROGRAM: u64 = 1;

const MMAP: u32 = 9;
const FUTEX: u32 = 202;
const CALLS: [(&str, u32); 14] = [
    ("read", 0),
    ("write", 1),
    ("munmap", 11),
    ("brk", 12),
    ("rt_sigaction", 13),
    ("rt_sigprocmask", 14),
    ("rt_sigreturn", 15),
    ("mremap", 25),
    ("getpid", 39),
    ("gettimeofday", 96),
    ("gettid", 186),
    ("clock_gettime", 228),
    ("exit_group", 231),
    ("getrandom", 318),
];

unsafe extern "C" {
    fn syscall(number: i64, ...) -> i64;
    fn tzset();
}

#[repr(C)]
struct Step(u16, u8, u8, u32);

#[repr(C)]
struct Program {
    length: u16,
    steps: *const Step,
}

pub fn confine() -> io::Result<()> {
    unsafe { tzset() };
    let core = Some(NO_CORE_NOT_EVEN_TO_A_PROGRAM);
    setrlimit(
        Resource::Core,
        Rlimit {
            current: core,
            maximum: core,
        },
    )?;
    set_no_new_privs(true)?;
    let mut steps = vec![
        Step(LOAD, 0, 0, ARCHITECTURE),
        Step(IF_EQUAL, 1, 0, X86_64),
        Step(ANSWER, 0, 0, NOT_PERMITTED),
        Step(LOAD, 0, 0, NUMBER),
    ];
    for (_, call) in CALLS {
        steps.push(Step(IF_EQUAL, 0, 1, call));
        steps.push(Step(ANSWER, 0, 0, ALLOWED));
    }
    steps.extend([
        Step(IF_EQUAL, 0, 4, FUTEX),
        Step(LOAD, 0, 0, SECOND_ARGUMENT),
        Step(IF_EQUAL, 0, 1, WAKE_IN_OWN_PROCESS),
        Step(ANSWER, 0, 0, ALLOWED),
        Step(ANSWER, 0, 0, NOT_PERMITTED),
        Step(IF_EQUAL, 0, 3, MMAP),
        Step(LOAD, 0, 0, THIRD_ARGUMENT),
        Step(IF_ANY_BIT, 1, 0, EXECUTABLE),
        Step(ANSWER, 0, 0, ALLOWED),
        Step(ANSWER, 0, 0, NOT_PERMITTED),
    ]);
    let program = Program {
        length: steps.len() as u16,
        steps: steps.as_ptr(),
    };
    match unsafe { syscall(SECCOMP, SET_FILTER, EVERY_THREAD, &raw const program) } {
        0 => Ok(()),
        -1 => Err(io::Error::last_os_error()),
        thread => Err(io::Error::other(format!("thread {thread} stays outside"))),
    }
}

#[cfg(test)]
mod tests {
    use super::{MMAP, confine, syscall};
    use rustix::process::{getppid, test_kill_process};
    use std::{
        arch::asm,
        fs::{self, File},
        net::{TcpListener, UdpSocket},
        os::unix::net::UnixDatagram,
        process::{Command, exit},
        thread,
    };

    const MPROTECT: i64 = 10;
    const PROBE: &str = "LIQUID_SECCOMP_PROBE";
    const READ_WRITE: i64 = 3;
    const EXECUTE: i64 = 5;
    const OWN_AND_EMPTY: i64 = 0x22;
    const TIME_OF_32_BIT: i64 = 13;

    fn memory(rights: i64) -> i64 {
        unsafe {
            syscall(
                MMAP.into(),
                0_i64,
                4096_i64,
                rights,
                OWN_AND_EMPTY,
                -1_i64,
                0_i64,
            )
        }
    }

    fn turned_executable() -> bool {
        unsafe { syscall(MPROTECT, memory(READ_WRITE), 4096_i64, EXECUTE) == 0 }
    }

    fn called_as_32_bit() -> bool {
        let mut answer = TIME_OF_32_BIT;
        unsafe {
            asm!("push rbx", "xor ebx, ebx", "int 0x80", "pop rbx", inlateout("rax") answer, out("r8") _, out("r9") _, out("r10") _, out("r11") _);
        }
        answer as i32 > 0
    }

    fn probe(confined: bool) -> ! {
        let (parent, written) = (getppid().unwrap(), std::env::temp_dir().join(PROBE));
        if confined {
            confine().unwrap();
        }
        for (what, reached) in [
            ("a file", File::open("/etc/hosts").is_ok()),
            ("the facts of a file", fs::metadata("/etc/hosts").is_ok()),
            ("a folder", fs::read_dir("/").is_ok()),
            ("a new file", File::create(&written).is_ok()),
            ("a TCP socket", TcpListener::bind("127.0.0.1:0").is_ok()),
            ("a UDP socket", UdpSocket::bind("127.0.0.1:0").is_ok()),
            ("a local socket", UnixDatagram::unbound().is_ok()),
            ("a program", Command::new("/bin/true").status().is_ok()),
            ("a thread", thread::Builder::new().spawn(|| ()).is_ok()),
            ("another process", test_kill_process(parent).is_ok()),
            ("executable memory", memory(EXECUTE) > 0),
            ("memory turned executable", turned_executable()),
            ("a call of a 32-bit program", called_as_32_bit()),
            ("memory", memory(READ_WRITE) > 0),
        ] {
            if reached {
                println!("\nreached {what}");
            }
        }
        exit(0)
    }

    #[test]
    fn a_confined_process_reaches_no_file_network_process_or_executable_memory() {
        if let Ok(confined) = std::env::var(PROBE) {
            probe(confined == "yes");
        }
        let reached = |confined: &str| {
            let mut probe = Command::new(std::env::current_exe().unwrap());
            probe
                .args([
                    "a_confined_process_reaches",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(PROBE, confined);
            let output = probe.output().unwrap();
            assert!(output.status.success(), "{output:?}");
            let lines = String::from_utf8(output.stdout).unwrap();
            let reached = lines
                .lines()
                .filter_map(|line| line.strip_prefix("reached "));
            reached.map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(reached("no").len(), 14);
        fs::remove_file(std::env::temp_dir().join(PROBE)).unwrap();
        assert_eq!(reached("yes"), ["memory"]);
    }
}
