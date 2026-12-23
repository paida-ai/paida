//! Optional Linux/glibc memory-retention diagnostics (test binaries only).
//! Reads `/proc/self/{status,smaps_rollup}` counters and `/proc/self/{task,fd}`
//! counts (no paths or thread names recorded), plus glibc `mallinfo2()`.
//! Units: `/proc` memory is KiB (`*_kib`), `mallinfo2` sizes are bytes
//! (`*_bytes`), counts are raw counts. `fd_count` includes the temporary
//! `read_dir` descriptor. Non-`linux-gnu` targets return `supported: false`
//! and `trim_for_diagnostics() == false`; glibc < 2.33 reports `mallinfo2: null`.
//! `sample()` never calls `malloc_trim`; trimming is strictly opt-in.

use serde_json::Value;
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
use serde_json::json;

#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod linux_gnu {
    use core::ffi::{c_char, c_int, c_void};
    use serde_json::{Map, Value, json};
    use std::{fs, ptr, sync::OnceLock};

    const STATUS_KEYS: &[&str] = &[
        "VmPeak", "VmSize", "VmHWM", "VmRSS", "RssAnon", "RssFile", "RssShmem", "VmData", "VmSwap",
        "Threads",
    ];
    const SMAPS_KEYS: &[&str] = &[
        "Rss",
        "Pss",
        "Pss_Anon",
        "Pss_File",
        "Pss_Shmem",
        "Shared_Clean",
        "Shared_Dirty",
        "Private_Clean",
        "Private_Dirty",
        "Referenced",
        "Anonymous",
        "Swap",
        "SwapPss",
    ];

    /// Matches glibc `<malloc.h>` `struct mallinfo2` (glibc >= 2.33).
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Mallinfo2 {
        arena: usize,    // Non-mmapped arena bytes.
        ordblks: usize,  // Free chunks count.
        smblks: usize,   // Free fastbin blocks count.
        hblks: usize,    // Active mmap regions count.
        hblkhd: usize,   // Active mmap bytes.
        _usmblks: usize, // Always 0 on glibc.
        fsmblks: usize,  // Freed fastbin bytes.
        uordblks: usize, // Total allocated arena bytes.
        fordblks: usize, // Total free (retained) arena bytes.
        keepcost: usize, // Top-most releasable bytes.
    }
    const _: () = assert!(core::mem::size_of::<Mallinfo2>() == 10 * core::mem::size_of::<usize>());

    type Mallinfo2Fn = unsafe extern "C" fn() -> Mallinfo2;
    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn malloc_trim(pad: usize) -> c_int;
    }
    fn read_mallinfo2() -> Option<Mallinfo2> {
        static READ: OnceLock<Option<Mallinfo2Fn>> = OnceLock::new();
        let f = (*READ.get_or_init(|| {
            // SAFETY: glibc RTLD_DEFAULT is NULL. A missing mallinfo2
            // (glibc < 2.33) produces no reading, never a guessed layout.
            let symbol = unsafe { dlsym(ptr::null_mut(), c"mallinfo2".as_ptr()) };
            if symbol.is_null() {
                return None;
            }
            // SAFETY: mallinfo2 has ABI struct mallinfo2 mallinfo2(void).
            Some(unsafe { core::mem::transmute::<*mut c_void, Mallinfo2Fn>(symbol) })
        }))?;
        // SAFETY: glibc's read-only accounting accepts no arguments.
        Some(unsafe { f() })
    }

    fn parse_proc_fields(path: &str, keys: &[&str]) -> Value {
        let Ok(text) = fs::read_to_string(path) else {
            return Value::Null;
        };
        let mut out = Map::new();
        for line in text.lines() {
            let Some((raw_key, rest)) = line.split_once(':') else {
                continue;
            };
            let key = raw_key.trim();
            if !keys.contains(&key) {
                continue;
            }
            let mut parts = rest.split_ascii_whitespace();
            let Some(val) = parts.next().and_then(|s| s.parse::<u64>().ok()) else {
                continue;
            };
            let is_count = key == "Threads";
            if !is_count && !parts.next().is_some_and(|u| u.eq_ignore_ascii_case("kB")) {
                continue;
            }
            let field = if is_count {
                key.to_owned()
            } else {
                format!("{key}_kib")
            };
            out.insert(field, Value::from(val));
        }
        Value::Object(out)
    }

    fn count_dir_entries(path: &str) -> Option<usize> {
        fs::read_dir(path)
            .ok()
            .map(|it| it.filter(Result::is_ok).count())
    }

    pub(super) fn sample() -> Value {
        let status = parse_proc_fields("/proc/self/status", STATUS_KEYS);
        let smaps = parse_proc_fields("/proc/self/smaps_rollup", SMAPS_KEYS);
        let task_count = count_dir_entries("/proc/self/task");
        let fd_count = count_dir_entries("/proc/self/fd");
        let mallinfo2 = read_mallinfo2().map(|m| {
            json!({
                "arena_bytes": m.arena, "uordblks_bytes": m.uordblks,
                "fordblks_bytes": m.fordblks, "fsmblks_bytes": m.fsmblks,
                "hblkhd_bytes": m.hblkhd, "hblks": m.hblks,
                "ordblks": m.ordblks, "smblks": m.smblks,
                "keepcost_bytes": m.keepcost,
                "allocated_total_bytes": m.uordblks.saturating_add(m.hblkhd),
            })
        });
        json!({
            "supported": true,
            "units": { "proc": "KiB", "mallinfo2": "bytes", "counts": "count" },
            "fd_count_includes_dir_fd": fd_count.is_some(),
            "mallinfo2_supported": mallinfo2.is_some(),
            "status": status, "smaps_rollup": smaps,
            "task_count": task_count, "fd_count": fd_count, "mallinfo2": mallinfo2,
        })
    }

    pub(super) fn trim_for_diagnostics() -> bool {
        // SAFETY: glibc releases eligible free pages only. This diagnostic
        // runs after all timed iterations, never in an installed application.
        unsafe { malloc_trim(0) != 0 }
    }
}

/// Captures a read-only memory snapshot without trimming allocator state.
pub fn sample() -> Value {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    return linux_gnu::sample();
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    json!({
        "supported": false,
        "reason": "requires linux-gnu (glibc >= 2.33 for mallinfo2)",
        "status": null,
        "smaps_rollup": null,
        "task_count": null,
        "fd_count": null,
        "mallinfo2": null,
    })
}

/// Opt-in glibc `malloc_trim(0)` for A/B diagnostics; returns `true` if pages were released.
pub fn trim_for_diagnostics() -> bool {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    return linux_gnu::trim_for_diagnostics();
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    return false;
}
