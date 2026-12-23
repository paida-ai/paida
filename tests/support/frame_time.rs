//! Optional per-sample diagnostics for the existing soak workload. Wall time
//! includes waits. On macOS, sample the calling thread's CPU time separately.
//! This module is only part of the test binary. Never record user content.
use serde_json::{Value, json};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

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
            loop {
                let expected = Instant::now() + tick;
                match stop.recv_timeout(tick) {
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        let end = Instant::now();
                        let delay = end.saturating_duration_since(expected);
                        if delay > Duration::from_millis(25) {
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

#[cfg(target_os = "macos")]
fn thread_us() -> Option<u64> {
    // Darwin's SDK declares clock_gettime_nsec_np(clockid_t) in _time.h.
    const CLOCK_THREAD_CPUTIME_ID: u32 = 16;
    unsafe extern "C" {
        fn clock_gettime_nsec_np(id: u32) -> u64;
    }
    // SAFETY: known input clock ID, no pointers or lifetime requirements.
    Some(unsafe { clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) } / 1000)
}
#[cfg(not(target_os = "macos"))]
fn thread_us() -> Option<u64> {
    None
}

#[derive(Clone, Copy)]
pub struct Mark {
    wall: Instant,
    cpu: Option<u64>,
}
impl Mark {
    fn capture() -> Self {
        Self {
            wall: Instant::now(),
            cpu: thread_us(),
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
    pub fn stamp(&self) -> Option<Mark> {
        self.timer.is_some().then(Mark::capture)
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
        let end = Mark::capture();
        let wall = end.wall.duration_since(start.wall).as_micros();
        let thread = end.cpu_since(start);
        self.elapsed.push(wall);
        if let Some(us) = thread {
            self.cpu.push(us.into());
        }
        if wall > 50_000 {
            self.slow.push(json!({
                "operation":kind,"at_us":start.wall.duration_since(origin).as_micros(),
                "elapsed_us":wall,"thread_cpu_us":thread,
                "event_us":mid.wall.duration_since(start.wall).as_micros(),
                "event_thread_us":mid.cpu_since(start),
                "frame_us":end.wall.duration_since(mid.wall).as_micros(),
                "frame_thread_us":end.cpu_since(mid)
            }));
        }
    }
    pub fn report(&mut self, row: &mut Value) {
        if self.elapsed.is_empty() {
            return;
        }
        let clock = (!self.cpu.is_empty()).then(|| super::measure(&mut self.cpu));
        row["timing"] = json!({"elapsed_us":super::measure(&mut self.elapsed),"thread_cpu_us":clock,
            "over_50_ms":self.slow});
        if let Some(timer) = &self.timer {
            let late = timer.late.try_iter().collect::<Vec<_>>();
            row["timing"]["timer_due_and_delay_us"] = json!(late);
        }
        self.elapsed.clear();
        self.cpu.clear();
        self.slow.clear();
    }
}
