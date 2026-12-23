//! Optional wall-clock probe for a real native window. The test harness creates and
//! owns the report path. Never count a codec error, a poster or a timer as playback.
use super::*;
use serde_json::{Value, json};
use std::io::Write;

mod audition;
mod color;

pub(super) struct Probe {
    file: std::fs::File,
    began: Instant,
    shots: Vec<Value>,
    frames: usize,
    first: Option<f64>,
    furthest: f64,
    last: f64,
    expanded: bool,
    source: Option<Target>,
    inspection: Value,
    phase: PhaseCheck,
    phase_since: Instant,
    last_progress: Instant,
    start_count: usize,
    finished: bool,
    color: Option<color::Transition>,
    audition: Option<audition::Audition>,
}
#[derive(Default)]
enum PhaseCheck {
    #[default]
    Initial,
    Seeking,
    Still(Instant),
    Stepping,
    Resumed,
}

impl Probe {
    pub(super) fn start() -> Option<Self> {
        let report = std::env::var_os("PAIDA_SMOKE_REPORT")?;
        crate::crash_diag::install_if_requested();
        let file = std::fs::File::create_new(report).ok()?;
        Some(Self {
            file,
            began: Instant::now(),
            shots: vec![],
            frames: 0,
            first: None,
            furthest: 0.,
            last: -1.,
            expanded: false,
            source: None,
            inspection: Value::Null,
            phase: PhaseCheck::Initial,
            phase_since: Instant::now(),
            last_progress: Instant::now(),
            start_count: 0,
            finished: false,
            color: std::env::var_os("PAIDA_COLOR_CHECK").map(|_| color::Transition::default()),
            audition: std::env::var_os("PAIDA_COLOR_CHECK")
                .is_some_and(|check| check == "audition")
                .then(audition::Audition::default),
        })
    }
    // A hidden native window has no presentable surface. Exclude only
    // explicitly signalled periods and retain the original timing thresholds.
    pub(super) fn uncovered(&mut self, d: Duration) {
        self.began += d;
        self.phase_since += d;
        self.last_progress += d;
        if let PhaseCheck::Still(t) = &mut self.phase {
            *t += d;
        }
    }
    fn finish(&mut self, tx: &mut Tx, error: Option<String>) {
        self.finished = true;
        let report = json!({"platform":std::env::consts::OS,"backend":std::env::var("RUNE_UNIX_BACKEND").ok(),"arch":std::env::consts::ARCH,"shots":self.shots,"inspection":self.inspection,"error":error,
            "last_progress_s":self.last_progress.elapsed().as_secs_f64(),"last_pts":self.last,"phase":self.phase.name()});
        let _ = writeln!(self.file, "{report}");
        let _ = self.file.sync_all();
        tx.quit();
    }
    pub(super) fn tick(&mut self, s: &mut Studio, tx: &mut Tx) -> bool {
        // A last display callback can arrive before an asynchronous quit.
        // Leave the original success or failure report intact.
        if self.finished {
            tx.quit();
            return false;
        }
        let elapsed = self.began.elapsed().as_secs_f64();
        tx.wake_after(Duration::from_millis(12));
        if self.audition.is_some() {
            return self.check_audition(s, tx);
        }
        if self.color.is_some() {
            return self.check_color(s, tx);
        }
        if self.source.is_none() {
            if elapsed < 0.55 {
                return false;
            }
            let t = Target {
                node: 3,
                take: 1 + self.shots.len() as u64,
            };
            if t.take == 2 {
                s.compare = Some((3, 0));
            }
            s.play(t);
            self.start_count = s.software_presentations().unwrap_or(0);
            self.source = Some(t);
            self.began = Instant::now();
            self.last_progress = self.began;
            self.phase_since = self.began;
            tx.instant();
            return true;
        }
        let target = self.source.unwrap();
        let Some(p) = s.player_for(target).cloned() else {
            self.finish(tx, Some("missing video player".into()));
            return false;
        };
        if let PlayerState::Failed(e) = p.state() {
            self.finish(tx, Some(e));
            return false;
        }
        let audio = p.has_sound();
        let duration = p.duration();
        let hd = target.take == 1 && std::env::var_os("PAIDA_HD_TEST").is_some();
        if let Some(pts) = p.presented_time()
            && pts > self.last + 0.00001
        {
            self.first.get_or_insert(elapsed);
            self.frames += 1;
            self.furthest = self.furthest.max(pts);
            self.last = pts;
            self.last_progress = Instant::now();
        }
        if self.last_progress.elapsed() > Duration::from_secs(32)
            || (hd
                && matches!(self.phase, PhaseCheck::Seeking | PhaseCheck::Stepping)
                && self.phase_since.elapsed() > Duration::from_secs(18))
        {
            self.finish(
                tx,
                Some(format!(
                    "{} stalled, state={:?}, pts={:?}, seeking={}, playing={}",
                    self.phase.name(),
                    p.state(),
                    p.presented_time(),
                    p.is_seeking(),
                    p.is_playing()
                )),
            );
            return false;
        }
        if hd && self.furthest > 0.25 {
            // Inspect the actual source PTS. Waiting for the current frame
            // matters because Media Foundation and AVPlayer seek asynchronously.
            let index = p
                .presented_time()
                .map(|at| ((at * 24. + 1e-5).floor()) as i64);
            match self.phase {
                PhaseCheck::Initial => {
                    s.deck.pause(target);
                    s.deck.silence(target);
                    s.reconcile();
                    self.inspection = json!({"source":p.natural_size(),"muted":p.muted()});
                    s.seek_media(target, 3. + 0.2 / 24., false);
                    self.phase = PhaseCheck::Seeking;
                    self.phase_since = Instant::now();
                    return true;
                }
                PhaseCheck::Seeking => {
                    if !p.is_seeking() && index.is_some_and(|i| i >= 71) {
                        self.inspection["seek_frame"] = json!(index);
                        self.inspection["seek_pts"] = json!(p.presented_time());
                        self.inspection["seek_ms"] = json!(self.phase_since.elapsed().as_millis());
                        self.phase = PhaseCheck::Still(Instant::now());
                        s.deck.enlarge(target);
                        self.expanded = true;
                        return true;
                    }
                    return false;
                }
                PhaseCheck::Still(start) => {
                    let ms = start.elapsed().as_secs_f64() * 1000.;
                    if ms < 140. {
                        return false;
                    }
                    self.inspection["paused_ms"] = json!(ms);
                    if json!(index) != self.inspection["seek_frame"] || p.is_playing() {
                        self.finish(tx, Some("paused frame drifted".into()));
                        return false;
                    }
                    s.single_step(target, 1);
                    self.phase = PhaseCheck::Stepping;
                    self.phase_since = Instant::now();
                    return true;
                }
                PhaseCheck::Stepping => {
                    if p.is_seeking()
                        || index.is_none()
                        || json!(index) == self.inspection["seek_frame"]
                    {
                        return false;
                    }
                    self.inspection["next_frame"] = json!(index);
                    self.inspection["next_pts"] = json!(p.presented_time());
                    self.inspection["step_ms"] = json!(self.phase_since.elapsed().as_millis());
                    s.deck.collapse();
                    s.deck.silence(target);
                    s.play(target);
                    self.inspection["unmuted"] = json!(!p.muted());
                    self.phase = PhaseCheck::Resumed;
                    self.last = p.presented_time().unwrap_or(0.);
                    self.furthest = self.last;
                    return true;
                }
                PhaseCheck::Resumed => (),
            }
        }
        if self.furthest > 0.45 && !self.expanded {
            self.expanded = true;
            s.deck.enlarge(target);
            tx.instant();
            return true;
        }
        if self.furthest > 1.03 && s.deck.expanded() {
            s.deck.collapse();
            tx.instant();
            return true;
        }
        let goal = if hd { 4.5 } else { 1.7 };
        if self.furthest >= goal || matches!(p.state(), PlayerState::Ended) {
            self.shots.push(json!({"take":target.take,"audio":audio,"duration_s":duration,"frames":self.frames,
                "cpu_pictures":s.software_presentations().map(|n|n.saturating_sub(self.start_count)),
                "first_s":self.first,"furthest_s":self.furthest,"observed_s":elapsed,"expanded":self.expanded}));
            s.deck.stop();
            s.reconcile();
            if self.shots.len() == 2 {
                self.finish(tx, None);
                return false;
            }
            self.began = Instant::now();
            self.last = -1.;
            self.furthest = 0.;
            self.source = None;
            self.phase = PhaseCheck::Initial;
            self.frames = 0;
            self.first = None;
            self.expanded = false;
            tx.instant();
            return true;
        }
        false
    }
}

impl PhaseCheck {
    fn name(&self) -> &'static str {
        match self {
            Self::Initial => "start",
            Self::Seeking => "seek",
            Self::Still(_) => "pause",
            Self::Stepping => "step",
            Self::Resumed => "resume",
        }
    }
}
