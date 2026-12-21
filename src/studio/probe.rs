//! Optional wall-clock probe for a real native window. The test harness creates and
//! owns the report path. Never count a codec error, a poster or a timer as playback.
use super::*;
use serde_json::{Value, json};
use std::io::Write;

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
}

impl Probe {
    pub(super) fn start() -> Option<Self> {
        let file = std::fs::File::create_new(std::env::var_os("PAIDA_SMOKE_REPORT")?).ok()?;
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
        })
    }
    fn finish(&mut self, tx: &mut Tx, error: Option<String>) {
        let report = json!({"platform":std::env::consts::OS,"backend":std::env::var("RUNE_UNIX_BACKEND").ok(),"arch":std::env::consts::ARCH,"shots":self.shots,"error":error});
        let _ = writeln!(self.file, "{report}");
        let _ = self.file.sync_all();
        tx.quit();
    }
    pub(super) fn tick(&mut self, s: &mut Studio, tx: &mut Tx) -> bool {
        let elapsed = self.began.elapsed().as_secs_f64();
        tx.wake_after(Duration::from_millis(12));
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
            self.source = Some(t);
            self.began = Instant::now();
            tx.instant();
            return true;
        }
        let target = self.source.unwrap();
        let Some(p) = s.player_for(target) else {
            self.finish(tx, Some("missing video player".into()));
            return false;
        };
        if let PlayerState::Failed(e) = p.state() {
            self.finish(tx, Some(e));
            return false;
        }
        let audio = p.has_sound();
        let duration = p.duration();
        if let Some(pts) = p.presented_time()
            && pts > self.last + 0.00001
        {
            self.first.get_or_insert(elapsed);
            self.frames += 1;
            self.furthest = self.furthest.max(pts);
            self.last = pts;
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
        if self.furthest >= 1.7
            || self
                .first
                .map_or(elapsed > 35., |start| elapsed - start > 18.)
            || matches!(p.state(), PlayerState::Ended)
        {
            self.shots.push(json!({"take":target.take,"audio":audio,"duration_s":duration,"frames":self.frames,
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
            self.frames = 0;
            self.first = None;
            self.expanded = false;
            tx.instant();
            return true;
        }
        false
    }
}
