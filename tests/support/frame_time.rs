//! Optional per-sample diagnostics for the existing soak workload. Wall time
//! includes waits. On macOS, sample the calling thread's CPU time, process
//! rusage (context switches and page faults), and Mach `THREAD_BASIC_INFO`
//! separately. This module is only part of the test binary. Never record user
//! content.
use serde_json::{Value, json};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

pub const TIMER_LATE_THRESHOLD_MS: u64 = 10;

// A separate thread only waits on a 20 ms timer. Correlated late timer
// wakes distinguish application-wide stalls from UI-thread-only samples.
// Do not subtract them from the original elapsed times.
struct Timer {
    shutdown: Option<mpsc::Sender<()>>,
    late: mpsc::Receiver<(u128, u128)>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Timer {
    fn start(origin: Instant) -> Self {
        let (shutdown, stop) = mpsc::channel();
        let (writer, late) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let tick = Duration::from_millis(20);
            let late_threshold = Duration::from_millis(TIMER_LATE_THRESHOLD_MS);
            loop {
                let expected = Instant::now() + tick;
                match stop.recv_timeout(tick) {
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        let end = Instant::now();
                        let delay = end.saturating_duration_since(expected);
                        if delay > late_threshold {
                            let _ = writer.send((
                                expected.duration_since(origin).as_micros(),
                                delay.as_micros(),
                            ));
                        }
                    }
                    _ => break,
                }
            }
        });
        Self {
            shutdown: Some(shutdown),
            late,
            worker: Some(worker),
        }
    }
}
impl Drop for Timer {
    fn drop(&mut self) {
        self.shutdown.take();
        if let Some(thread) = self.worker.take() {
            thread.join().unwrap();
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OsCounters {
    pub voluntary_csw: u64,
    pub involuntary_csw: u64,
    pub minor_faults: u64,
    pub major_faults: u64,
    pub thread_user_us: u64,
    pub thread_sys_us: u64,
    pub suspend_count: i32,
    pub flags: i32,
}

#[derive(Clone, Copy, Debug)]
struct OsDelta {
    voluntary_csw: u64,
    involuntary_csw: u64,
    minor_faults: u64,
    major_faults: u64,
    thread_user_us: u64,
    thread_sys_us: u64,
    suspend_count: i32,
    flags: i32,
}

impl OsCounters {
    fn delta_since(self, before: Self) -> OsDelta {
        OsDelta {
            voluntary_csw: self.voluntary_csw.saturating_sub(before.voluntary_csw),
            involuntary_csw: self.involuntary_csw.saturating_sub(before.involuntary_csw),
            minor_faults: self.minor_faults.saturating_sub(before.minor_faults),
            major_faults: self.major_faults.saturating_sub(before.major_faults),
            thread_user_us: self.thread_user_us.saturating_sub(before.thread_user_us),
            thread_sys_us: self.thread_sys_us.saturating_sub(before.thread_sys_us),
            suspend_count: self.suspend_count,
            flags: self.flags,
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::OsCounters;
    use core::ffi::{c_int, c_long, c_void};

    const CLOCK_THREAD_CPUTIME_ID: u32 = 16;
    const RUSAGE_SELF: c_int = 0;
    const THREAD_BASIC_INFO: u32 = 3;
    const THREAD_BASIC_INFO_COUNT: u32 = 10;
    const KERN_SUCCESS: c_int = 0;

    #[repr(C)]
    #[derive(Default)]
    struct TimeVal {
        tv_sec: c_long,
        tv_usec: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Rusage {
        ru_utime: TimeVal,
        ru_stime: TimeVal,
        ru_maxrss: c_long,
        ru_ixrss: c_long,
        ru_idrss: c_long,
        ru_isrss: c_long,
        ru_minflt: c_long,
        ru_majflt: c_long,
        ru_nswap: c_long,
        ru_inblock: c_long,
        ru_oublock: c_long,
        ru_msgsnd: c_long,
        ru_msgrcv: c_long,
        ru_nsignals: c_long,
        ru_nvcsw: c_long,
        ru_nivcsw: c_long,
    }

    #[repr(C)]
    #[derive(Default)]
    struct TimeValue {
        seconds: i32,
        microseconds: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct ThreadBasicInfo {
        user_time: TimeValue,
        system_time: TimeValue,
        cpu_usage: i32,
        policy: i32,
        run_state: i32,
        flags: i32,
        suspend_count: i32,
        sleep_time: i32,
    }

    const _: () = {
        assert!(core::mem::size_of::<Rusage>() == 144);
        assert!(core::mem::offset_of!(Rusage, ru_minflt) == 64);
        assert!(core::mem::offset_of!(Rusage, ru_majflt) == 72);
        assert!(core::mem::offset_of!(Rusage, ru_nvcsw) == 128);
        assert!(core::mem::offset_of!(Rusage, ru_nivcsw) == 136);
        assert!(core::mem::size_of::<ThreadBasicInfo>() == 40);
    };

    unsafe extern "C" {
        fn clock_gettime_nsec_np(id: u32) -> u64;
        fn getrusage(who: c_int, usage: *mut Rusage) -> c_int;
        fn pthread_self() -> *mut c_void;
        fn pthread_mach_thread_np(thread: *mut c_void) -> u32;
        fn thread_info(
            target_act: u32,
            flavor: u32,
            thread_info_out: *mut i32,
            thread_info_out_cnt: *mut u32,
        ) -> c_int;
    }

    pub(super) fn thread_us() -> Option<u64> {
        // SAFETY: known Darwin clock ID, no pointers or lifetime requirements.
        Some(unsafe { clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) } / 1000)
    }

    pub(super) fn os_counters() -> Option<OsCounters> {
        let mut ru = Rusage::default();
        // SAFETY: `ru` is a properly sized, aligned `struct rusage` for macOS LP64.
        if unsafe { getrusage(RUSAGE_SELF, &mut ru) } != 0 {
            return None;
        }
        let mut info = ThreadBasicInfo::default();
        let mut count = THREAD_BASIC_INFO_COUNT;
        // SAFETY: `pthread_mach_thread_np(pthread_self())` borrows the current
        // thread's Mach port without incrementing a send right, and `info` has
        // exact size `THREAD_BASIC_INFO_COUNT * sizeof(integer_t)` (40 bytes).
        let kr = unsafe {
            let port = pthread_mach_thread_np(pthread_self());
            thread_info(
                port,
                THREAD_BASIC_INFO,
                (&mut info as *mut ThreadBasicInfo).cast::<i32>(),
                &mut count,
            )
        };
        if kr != KERN_SUCCESS {
            return None;
        }
        let to_us = |t: &TimeValue| -> u64 {
            (t.seconds.max(0) as u64)
                .saturating_mul(1_000_000)
                .saturating_add(t.microseconds.max(0) as u64)
        };
        Some(OsCounters {
            voluntary_csw: ru.ru_nvcsw.max(0) as u64,
            involuntary_csw: ru.ru_nivcsw.max(0) as u64,
            minor_faults: ru.ru_minflt.max(0) as u64,
            major_faults: ru.ru_majflt.max(0) as u64,
            thread_user_us: to_us(&info.user_time),
            thread_sys_us: to_us(&info.system_time),
            suspend_count: info.suspend_count,
            flags: info.flags,
        })
    }
}

#[cfg(target_os = "macos")]
fn thread_us() -> Option<u64> {
    macos::thread_us()
}
#[cfg(not(target_os = "macos"))]
fn thread_us() -> Option<u64> {
    None
}

#[cfg(target_os = "macos")]
pub fn os_counters() -> Option<OsCounters> {
    macos::os_counters()
}
#[cfg(not(target_os = "macos"))]
pub fn os_counters() -> Option<OsCounters> {
    None
}

#[derive(Clone, Copy)]
pub struct Mark {
    wall: Instant,
    cpu: Option<u64>,
    os: Option<OsCounters>,
}
impl Mark {
    fn capture(with_os: bool) -> Self {
        Self {
            wall: Instant::now(),
            cpu: thread_us(),
            os: with_os.then(os_counters).flatten(),
        }
    }
    fn cpu_since(self, before: Self) -> Option<u64> {
        self.cpu?.checked_sub(before.cpu?)
    }
}
#[derive(Default)]
pub struct Trace {
    timer: Option<Timer>,
    elapsed: Vec<u128>,
    cpu: Vec<u128>,
    slow: Vec<Value>,
}
impl Trace {
    pub fn from_environment(origin: Instant) -> Self {
        Self {
            timer: std::env::var_os("PAIDA_SOAK_TRACE").map(|_| Timer::start(origin)),
            ..Default::default()
        }
    }
    /// Captures wall time, thread CPU time, and OS rusage/thread counters at
    /// the beginning of a timed operation (outside the measured frame window).
    pub fn stamp(&self) -> Option<Mark> {
        self.timer.is_some().then(|| Mark::capture(true))
    }
    /// Captures a lightweight mid-operation mark (between input dispatch and
    /// `rt.frame`) without extra rusage/Mach syscalls.
    pub fn point(&self) -> Option<Mark> {
        self.timer.is_some().then(|| Mark::capture(false))
    }
    pub fn end(
        &mut self,
        kind: &str,
        base: Option<Mark>,
        after_input: Option<Mark>,
        origin: Instant,
    ) {
        let (Some(start), Some(mid)) = (base, after_input) else {
            return;
        };
        let end = Mark::capture(false);
        let wall = end.wall.duration_since(start.wall).as_micros();
        let thread = end.cpu_since(start);
        self.elapsed.push(wall);
        if let Some(us) = thread {
            self.cpu.push(us.into());
        }
        if wall > 50_000 {
            let os = start
                .os
                .zip(os_counters())
                .map(|(before, after)| after.delta_since(before));
            self.slow.push(json!({
                "operation": kind,
                "at_us": start.wall.duration_since(origin).as_micros(),
                "wall_us": wall,
                "elapsed_us": wall,
                "thread_cpu_us": thread,
                "event_us": mid.wall.duration_since(start.wall).as_micros(),
                "event_thread_us": mid.cpu_since(start),
                "frame_us": end.wall.duration_since(mid.wall).as_micros(),
                "frame_thread_us": end.cpu_since(mid),
                "voluntary_csw": os.map(|d| d.voluntary_csw),
                "involuntary_csw": os.map(|d| d.involuntary_csw),
                "minor_faults": os.map(|d| d.minor_faults),
                "major_faults": os.map(|d| d.major_faults),
                "thread_user_us": os.map(|d| d.thread_user_us),
                "thread_sys_us": os.map(|d| d.thread_sys_us),
                "thread_suspend_count": os.map(|d| d.suspend_count),
                "thread_flags": os.map(|d| d.flags),
            }));
        }
    }
    pub fn report(&mut self, row: &mut Value) {
        if self.elapsed.is_empty() {
            return;
        }
        let wall = super::measure(&mut self.elapsed);
        let clock = (!self.cpu.is_empty()).then(|| super::measure(&mut self.cpu));
        row["timing"] = json!({
            "wall_us": wall,
            "elapsed_us": wall,
            "thread_cpu_us": clock,
            "over_50_ms": self.slow,
        });
        if let Some(timer) = &self.timer {
            let late = timer.late.try_iter().collect::<Vec<_>>();
            row["timing"]["timer_late_threshold_ms"] = json!(TIMER_LATE_THRESHOLD_MS);
            row["timing"]["timer_due_and_delay_us"] = json!(late);
        }
        self.elapsed.clear();
        self.cpu.clear();
        self.slow.clear();
    }
}

#[cfg(test)]
impl Trace {
    pub fn active_for_test(origin: Instant) -> Self {
        Self {
            timer: Some(Timer::start(origin)),
            ..Default::default()
        }
    }
}
