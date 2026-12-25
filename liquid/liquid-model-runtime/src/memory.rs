use std::ffi::CStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressure {
    None,
    Some,
    Critical,
}

pub trait Memory: Send + Sync {
    fn whole(&self) -> u64;
    fn pressure(&self) -> Pressure;
}

pub struct ThisMac;

impl Memory for ThisMac {
    fn whole(&self) -> u64 {
        read(c"hw.memsize").unwrap_or(0)
    }

    fn pressure(&self) -> Pressure {
        match read::<u32>(c"kern.memorystatus_vm_pressure_level") {
            Some(1) => Pressure::None,
            Some(4) => Pressure::Critical,
            _ => Pressure::Some,
        }
    }
}

trait Number: Default {}
impl Number for u32 {}
impl Number for u64 {}

#[cfg(target_os = "macos")]
fn read<N: Number>(name: &CStr) -> Option<N> {
    let mut found = N::default();
    let mut size = size_of::<N>();
    let read = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&raw mut found).cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (read == 0 && size == size_of::<N>()).then_some(found)
}

#[cfg(not(target_os = "macos"))]
fn read<N: Number>(_: &CStr) -> Option<N> {
    None
}
