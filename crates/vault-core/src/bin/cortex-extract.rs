// Attachment text helper (docs/02 §2):
// - Reads one file from stdin and writes its searchable text to stdout.
// - Fails with no output when the file has no text or the parser gives up.
// - Capped memory turns a decompression bomb into an abort here, not in the app.
// - Crashes write no core dump.
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::{self, Read, Write};
use std::process::ExitCode;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};

use vault_core::{MAX_ATTACHMENT_BYTES, attachment_text};

const MEMORY_LIMIT: usize = 2 << 30;

struct CappedAllocator {
    used: AtomicUsize,
}

// SAFETY: Delegates every call to `System` and only refuses allocations past the cap.
unsafe impl GlobalAlloc for CappedAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let size = layout.size();
        if self.used.fetch_add(size, Ordering::Relaxed) + size > MEMORY_LIMIT {
            self.used.fetch_sub(size, Ordering::Relaxed);
            return ptr::null_mut();
        }
        // SAFETY: Same layout contract as the caller's.
        let block = unsafe { System.alloc(layout) };
        if block.is_null() {
            self.used.fetch_sub(size, Ordering::Relaxed);
        }
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: `block` came from `alloc` with this layout.
        unsafe { System.dealloc(block, layout) };
        self.used.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static ALLOCATOR: CappedAllocator = CappedAllocator {
    used: AtomicUsize::new(0),
};

// A crash on a hostile file must not save the file's bytes as a core dump.
#[cfg(unix)]
fn disable_core_dumps() {
    let none = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: Plain syscalls on this process with a valid rlimit.
    unsafe {
        libc::setrlimit(libc::RLIMIT_CORE, &none);
        #[cfg(target_os = "linux")]
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
    }
}

#[cfg(not(unix))]
fn disable_core_dumps() {}

fn main() -> ExitCode {
    disable_core_dumps();
    let mut bytes = Vec::new();
    let limit = MAX_ATTACHMENT_BYTES as u64;
    let read = io::stdin().take(limit + 1).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() as u64 > limit {
        return ExitCode::FAILURE;
    }
    match attachment_text(&bytes) {
        Some(text) if io::stdout().write_all(text.as_bytes()).is_ok() => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}
