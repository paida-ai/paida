//! Record real window frames without serializing the trace tree. The default
//! watches gesture input. A separate opt-in camera path isolates painting.
use super::Studio;
use rune::{App, FrameOutcome, Tx};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    fs::File,
    io::Write,
    time::{Duration, Instant},
};

struct Meter {
    output: File,
    origin: Instant,
    motion_start: Option<Instant>,
    duration: Duration,
    camera_only: bool,
}

impl Meter {
    fn ms(&self, at: Instant) -> f64 {
        at.saturating_duration_since(self.origin).as_secs_f64() * 1000.
    }
    fn line(&mut self, value: Value) {
        let mut data = serde_json::to_vec(&value).unwrap();
        data.push(b'\n');
        self.output.write_all(&data).unwrap();
    }
}
thread_local! {static LOG:RefCell<Option<Meter>>=const {RefCell::new(None)};}

pub(super) fn attach(app: App<Studio>) -> App<Studio> {
    let Some(path) = std::env::var_os("PAIDA_FRAME_EVIDENCE") else {
        return app;
    };
    let duration = std::env::var("PAIDA_FRAME_SECONDS")
        .ok()
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(7)
        .clamp(3, 120);
    LOG.with(|log| {
        *log.borrow_mut() = Some(Meter {
            output: File::create_new(path).expect("new QA frame log"),
            origin: Instant::now(),
            motion_start: None,
            duration: Duration::from_secs(duration),
            camera_only: std::env::var_os("PAIDA_CAMERA_BENCH").is_some(),
        })
    });
    app.on_frame_encoded(|f|{
        if f.outcome()!=FrameOutcome::Drawn {return;}
        LOG.with(|log|{
            let mut g=log.borrow_mut();
            let m=g.as_mut().unwrap();
            m.line(json!({"seq":f.seq(),"submitted_ms":m.ms(f.at()),"hz":f.refresh_hz(),"update_ms":f.update_ms(),"encode_ms":f.encode_ms()}));
        })
    }).on_frame_presented(|f|{
        LOG.with(|log|{
            let mut g=log.borrow_mut();
            let m=g.as_mut().unwrap();
            m.line(json!({"seq":f.seq(),"presented_ms":f.presented_at().map(|t|m.ms(t))}));
        })
    }).on_frame_drawn(|rt|{
        LOG.with(|log|{
            let mut g=log.borrow_mut();
            let m=g.as_mut().unwrap();
            let panel=&rt.state;
            m.line(json!({"at":m.ms(Instant::now()),"viewport":panel.editor.viewport.get(),
                "nodes":panel.board.nodes.len(),"pan":panel.board.view.offset,
                "anchor":panel.board.get(2).map(|_|panel.location(2))}));
        })
    })
}

/// Exercise the same board in CPU and GPU modes independently of Rune's
/// GPU-only window script hook. The clock, bounds and samples are synthetic
/// input and are labelled separately. No move, edit or save is committed.
pub(super) fn pan(s: &mut Studio, tx: &mut Tx) -> bool {
    LOG.with(|log| {
        let mut guard = log.borrow_mut();
        let Some(m) = guard.as_mut().filter(|m| m.camera_only) else {
            return false;
        };
        let now = Instant::now();
        tx.wake_after(Duration::from_millis(8));
        if now.saturating_duration_since(m.origin) < Duration::from_millis(700) {
            return false;
        }
        if m.motion_start.is_none() {
            m.motion_start = Some(now);
            m.line(json!({"gesture":"camera","at":m.ms(now)}));
        }
        let cycle = now
            .saturating_duration_since(m.motion_start.unwrap())
            .as_secs_f32()
            / 2.5;
        let u = (1. - (cycle * std::f32::consts::TAU).cos()) * 0.5;
        s.session.board.view.offset = [48. * u, 17. * u];
        tx.instant();
        true
    })
}

pub(super) fn gesture(name: &'static str, release: bool, tx: &mut Tx) {
    LOG.with(|log|{
        let mut guard=log.borrow_mut();
        let Some(m)=guard.as_mut() else {return};
        // A software renderer can spend several seconds presenting its first
        // frame. Script timestamps may already be old on delivery. Time the
        // full observation period from delivery, while retaining input latency.
        let delivered=Instant::now();
        let at=tx.input_time().unwrap_or(delivered);
        if m.motion_start.is_none() {
            m.motion_start=Some(delivered);
            tx.wake_after(m.duration);
        }
        m.line(json!({"gesture":name,"release":release,"at":m.ms(at),"delivered_ms":m.ms(delivered)}));
        tx.after_presented(move |_:&mut Studio,outcome,tx|{
            tx.live_only();
            LOG.with(|log|{
                if let Some(m)=log.borrow_mut().as_mut(){
                    m.line(json!({"feedback":name,"release":release,"delay_ms":outcome.presented_at().map(|t|t.saturating_duration_since(at).as_secs_f64()*1000.)}));
                }
            })
        });
    })
}
pub(super) fn complete(tx: &mut Tx) -> bool {
    LOG.with(|log| {
        let guard = log.borrow();
        let Some(m) = guard.as_ref() else {
            return false;
        };
        if m.motion_start
            .map_or(m.origin.elapsed() > Duration::from_secs(30), |t| {
                t.elapsed() >= m.duration
            })
        {
            tx.quit();
            return true;
        }
        false
    })
}
