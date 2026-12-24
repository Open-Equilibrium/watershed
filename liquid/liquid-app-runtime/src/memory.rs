use std::{
    alloc::{GlobalAlloc, Layout, System},
    fs::File,
    io::Write,
    mem::ManuallyDrop,
    os::fd::FromRawFd,
    process::abort,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

static LIMIT: AtomicUsize = AtomicUsize::new(usize::MAX);
static USED: AtomicUsize = AtomicUsize::new(0);

pub struct CappedAllocator;

static LAST: OnceLock<Vec<u8>> = OnceLock::new();

pub fn cap(bytes: usize, last: Option<Vec<u8>>) {
    if let Some(last) = last {
        let _ = LAST.set(last);
    }
    LIMIT.store(bytes, Relaxed);
}

fn refused(size: usize) -> *mut u8 {
    USED.fetch_sub(size, Relaxed);
    if let Some(last) = LAST.get() {
        let mut output = ManuallyDrop::new(unsafe { File::from_raw_fd(1) });
        let _ = output.write_all(last);
        abort();
    }
    std::ptr::null_mut()
}

unsafe impl GlobalAlloc for CappedAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let size = layout.size();
        if USED.fetch_add(size, Relaxed).saturating_add(size) > LIMIT.load(Relaxed) {
            return refused(size);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, place: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let grown = size.saturating_sub(layout.size());
        if USED.fetch_add(grown, Relaxed).saturating_add(grown) > LIMIT.load(Relaxed) {
            return refused(grown);
        }
        let moved = unsafe { System.realloc(place, layout, size) };
        let unused = if moved.is_null() {
            grown
        } else {
            layout.size().saturating_sub(size)
        };
        USED.fetch_sub(unused, Relaxed);
        moved
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        USED.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(place, layout) }
    }
}
