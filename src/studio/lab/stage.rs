use super::*;
use std::sync::mpsc::{self, Receiver, Sender};

#[derive(Clone, Copy)]
struct Frame {
    lens: Lens,
    aspect: Aspect,
    fast: bool,
    placement: bool,
    direct: bool,
}
/// One worker for the active picture only. Collapse queued pointer updates
/// before spending any time rendering a new perspective.
pub(super) struct Projector {
    input: Sender<Frame>,
    output: Receiver<RgbaImage>,
    pub pixels: Pixels,
    pub lens: Lens,
    pub original: Lens,
    pub aspect: Aspect,
    pub method: Option<Method>,
    pub dragging: bool,
    pub finish_at: Option<Instant>,
}
impl Projector {
    pub fn open(src: RgbaImage, lens: Lens, method: Option<Method>, wake: Option<Waker>) -> Self {
        let (input, requests) = mpsc::channel::<Frame>();
        let (deliver, output) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            while let Ok(first) = requests.recv() {
                let request = requests.try_iter().last().unwrap_or(first);
                let image = if request.direct {
                    imagery::small(&src, 1152)
                } else if request.placement {
                    panorama::place(
                        &src,
                        request.lens,
                        if request.fast { 528 } else { 1056 },
                        true,
                    )
                    .0
                } else {
                    let [tw, th] = request.aspect.size();
                    let m = if request.fast { 480 } else { 1152 };
                    let w = tw * m / tw.max(th);
                    let h = th * m / tw.max(th);
                    panorama::project(&src, request.lens, w, h)
                };
                if deliver.send(image).is_err() {
                    return;
                }
                if let Some(ref wake) = wake {
                    wake()
                }
            }
        });
        let obj = Self {
            input,
            output,
            pixels: Pixels::new(),
            lens,
            original: lens,
            aspect: Aspect::Wide,
            method,
            dragging: false,
            finish_at: None,
        };
        obj.send(false);
        obj
    }
    pub fn poll(&mut self) -> bool {
        if let Some(current) = self.output.try_iter().last() {
            self.pixels = rgba(current);
            true
        } else {
            false
        }
    }
    pub fn send(&self, fast: bool) {
        let _ = self.input.send(Frame {
            lens: self.lens,
            aspect: self.aspect,
            fast,
            placement: self.method.is_some(),
            direct: self.method == Some(Method::Existing),
        });
    }
    pub fn navigate(&mut self, d: &mut Drag) {
        if self.method == Some(Method::Existing) {
            return;
        }
        if d.phase == Phase::Down {
            self.dragging = true;
            d.data_xy = [self.lens.yaw, self.lens.pitch];
        }
        let base = Lens {
            yaw: d.data_xy[0],
            pitch: d.data_xy[1],
            ..self.lens
        };
        self.lens = if d.cancelled() {
            base
        } else if self.method.is_some() {
            Lens {
                yaw: (base.yaw + 360. * d.dx / d.w.max(1.) + 180.).rem_euclid(360.) - 180.,
                pitch: (base.pitch - 180. * d.dy / d.h.max(1.)).clamp(-68., 68.),
                ..base
            }
        } else {
            base.turn([d.dx, d.dy], d.w)
        };
        if d.phase == Phase::Up {
            self.dragging = false;
            self.finish_at = None;
        }
        if d.phase != Phase::Down {
            self.send(self.dragging);
        }
    }
    pub fn zoom(&mut self, factor: f32) {
        if self.method == Some(Method::Existing) {
            return;
        }
        if self.method.is_some() {
            self.lens.fov = (self.lens.fov * factor.clamp(0.33, 3.)).clamp(45., 134.);
        } else {
            self.lens = self.lens.zoom(factor);
        }
        self.finish_at = Some(Instant::now() + Duration::from_millis(145));
        self.send(true);
    }
    pub fn origin(&mut self) {
        self.lens = self.original;
        self.finish_at = None;
        self.send(false);
    }
}
