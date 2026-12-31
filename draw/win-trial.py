from pathlib import Path
import sys
if sys.platform!='win32':raise SystemExit('Windows trial only')
root=Path('liquid/liquid-app-runtime/src')
p=root/'fault.rs'
s=p.read_text().replace('use rustix::time::{ClockId, clock_gettime};','')
a=s.index('fn thread_cpu_nanos()')
b=s.index('fn cpu_deadline()',a)
p.write_text(s[:a]+'''#[cfg(all(windows,feature="unconfined-for-tests"))]
fn thread_cpu_nanos() -> u64 {
    #[link(name="kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> isize;
        fn GetThreadTimes(h:isize, created:*mut u64, ended:*mut u64, kernel:*mut u64, user:*mut u64) -> i32;
    }
    let (mut created, mut ended, mut kernel, mut user)=(0,0,0_u64,0_u64);
    if unsafe { GetThreadTimes(GetCurrentThread(), &mut created, &mut ended, &mut kernel, &mut user) } == 0 {
        std::process::abort();
    }
    kernel.saturating_add(user).saturating_mul(100)
}

'''+s[b:])
p=root/'memory.rs'
s=p.read_text().replace('os::fd::FromRawFd,','os::windows::io::{AsRawHandle,FromRawHandle},')
s=s.replace('File::from_raw_fd(1)','File::from_raw_handle(std::io::stdout().as_raw_handle())')
p.write_text(s)
p=root/'worker.rs'
s=p.read_text()
a=s.index('use rustix::{')
s=s[:a]+s[s.index('use serde_json',a):]
a=s.index('fn close_what_the_host_left_open()')
b=s.index('fn last_words()',a)
p.write_text(s[:a]+'''#[cfg(all(windows,feature="unconfined-for-tests"))]
fn close_what_the_host_left_open() -> io::Result<()> {
    type Handler = unsafe extern "C" fn(*const u16,*const u16,*const u16,u32,usize);
    unsafe extern "C" {
        fn _getmaxstdio() -> i32;
        fn _get_osfhandle(fd:i32) -> isize;
        fn _close(fd:i32) -> i32;
        fn _set_thread_local_invalid_parameter_handler(f:Option<Handler>) -> Option<Handler>;
    }
    unsafe extern "C" fn vacant(_e:*const u16,_f:*const u16,_p:*const u16,_l:u32,_r:usize){}
    unsafe {
        let n=_getmaxstdio();
        if n<3 {return Err(io::Error::other("no standard streams"));}
        let old=_set_thread_local_invalid_parameter_handler(Some(vacant));
        let bad=(3..n).any(|fd| _get_osfhandle(fd)!=-1 && _close(fd)!=0);
        _set_thread_local_invalid_parameter_handler(old);
        if bad {return Err(io::Error::other("open descriptor"));}
    }
    Ok(())
}

'''+s[b:])
p=root/'host.rs'
s=p.read_text().replace('.stderr(Stdio::null())','.stderr(Stdio::inherit())').replace('.current_dir("/")','.current_dir(program.parent().ok_or_else(|| worker("no trial directory"))?)')
p.write_text(s)
p=Path("liquid/app/tool/app_lab_workspace.dart")
s=p.read_text().replace("server.stderr.transform(utf8.decoder).listen(stderr.write);","server.stderr.transform(utf8.decoder).listen((text)=>File('diagnostics.txt').writeAsStringSync(text,mode:FileMode.append));")
p.write_text(s)

p=Path("Cargo.toml")
p.write_text(p.read_text()+'''
[profile.dev.package.rquickjs-sys]
opt-level = 2
[profile.dev.package.rquickjs-core]
opt-level = 2
[profile.dev.package.liquid-app-runtime]
opt-level = 2
''')
