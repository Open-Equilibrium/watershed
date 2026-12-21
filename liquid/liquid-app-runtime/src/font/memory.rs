use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

static LIMIT: AtomicUsize = AtomicUsize::new(usize::MAX);
static USED: AtomicUsize = AtomicUsize::new(0);

pub struct CappedAllocator;

pub(super) fn cap(bytes: usize) {
    LIMIT.store(bytes, Relaxed);
}

unsafe impl GlobalAlloc for CappedAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let size = layout.size();
        if USED.fetch_add(size, Relaxed).saturating_add(size) > LIMIT.load(Relaxed) {
            USED.fetch_sub(size, Relaxed);
            return std::ptr::null_mut();
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn realloc(&self, place: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let grown = size.saturating_sub(layout.size());
        if USED.fetch_add(grown, Relaxed).saturating_add(grown) > LIMIT.load(Relaxed) {
            USED.fetch_sub(grown, Relaxed);
            return std::ptr::null_mut();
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
