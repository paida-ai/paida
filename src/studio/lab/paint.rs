use super::*;
use paida_core::imagery::{GrayImage, Stroke, mask};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tool {
    Brush,
    Erase,
    Hand,
}

pub(super) struct Paint {
    pub input: Pixels,
    pub mask: GrayImage,
    pub layer: Pixels,
    pub diameter: f32,
    pub tool: Tool,
    pub edit: Edit,
    pub amount: f32,
    pub colour: [u8; 3],
    pub zoom: f32,
    pub offset: Point,
    pub cursor: Option<Point>,
    pub strokes: Vec<Stroke>,
    pub future: Vec<Stroke>,
    pub preview: bool,
    pub painting: bool,
    pub source_size: [u32; 2],
    blur: Option<RgbaImage>,
    source: RgbaImage,
}
impl Paint {
    pub fn new(image: RgbaImage, size: [u32; 2]) -> Self {
        let (w, h) = image.dimensions();
        Self {
            input: rgba(image.clone()),
            mask: GrayImage::new(w, h),
            layer: Pixels::new(),
            diameter: 0.095,
            tool: Tool::Brush,
            edit: Edit::Tint,
            colour: [219, 82, 72],
            amount: 0.82,
            zoom: 1.,
            offset: [0., 0.],
            cursor: None,
            strokes: vec![],
            future: vec![],
            preview: false,
            painting: false,
            source_size: size,
            blur: None,
            source: image,
        }
    }
    pub fn bounds(&self, [w, h]: Point) -> [f32; 4] {
        let iw = self.mask.width() as f32;
        let ih = self.mask.height() as f32;
        let z = ((w - 40.) / iw).min((h - 36.) / ih) * self.zoom;
        [
            (w - iw * z) * 0.5 + self.offset[0],
            (h - ih * z) * 0.5 + self.offset[1],
            iw * z,
            ih * z,
        ]
    }
    pub fn reset(&mut self) {
        self.zoom = 1.;
        self.offset = [0., 0.];
    }
    fn clamp(&mut self, size: Point) {
        let [_, _, w, h] = self.bounds(size);
        for (i, d) in [w, h].into_iter().enumerate() {
            let edge = ((size[i] + d) * 0.5 - 40.).max(0.);
            self.offset[i] = self.offset[i].clamp(-edge, edge);
        }
    }
    pub fn magnify(&mut self, point: Point, size: Point, factor: f32) {
        let old = self.zoom;
        self.zoom = (self.zoom * factor).clamp(0.4, 10.);
        for i in 0..2 {
            self.offset[i] += (point[i] - size[i] * 0.5 - self.offset[i]) * (1. - self.zoom / old);
        }
        self.clamp(size);
    }
    pub fn change_size(&mut self, r: f32) {
        self.diameter = r.clamp(0.003, 0.5);
    }
    pub fn adjust(&mut self, mode: Edit) {
        self.edit = mode;
        if mode == Edit::Inpaint {
            self.preview = false;
        }
        self.refresh()
    }
    // Empty local marks delimit a clear. They are never sent to a worker.
    pub fn active(&self) -> &[Stroke] {
        let offset = self
            .strokes
            .iter()
            .rposition(|s| s.points.is_empty())
            .map_or(0, |i| i + 1);
        &self.strokes[offset..]
    }
    pub fn refresh(&mut self) {
        if self.active().is_empty() {
            self.layer = Pixels::new();
            return;
        }
        let mut rgba_bytes = vec![0; self.mask.len() * 4];
        if self.preview && self.edit == Edit::Blur && self.blur.is_none() {
            self.blur = Some(imagery::blur_preview(&self.source));
        }
        for (i, px) in rgba_bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if self.mask.as_raw()[i] == 0 {
                continue;
            }
            if self.preview {
                let original = &self.source.as_raw()[4 * i..4 * i + 4];
                let col = if let Some(b) = &self.blur
                    && self.edit == Edit::Blur
                {
                    let blur = &b.as_raw()[4 * i..4 * i + 4];
                    std::array::from_fn(|c| {
                        (original[c] as f32 * (1. - self.amount) + blur[c] as f32 * self.amount)
                            .round() as u8
                    })
                } else {
                    mask::tint(
                        [original[0], original[1], original[2]],
                        self.colour,
                        self.amount,
                    )
                };
                px.copy_from_slice(&[col[0], col[1], col[2], original[3]]);
            } else {
                px.copy_from_slice(&[98, 246, 197, 145]);
            }
        }
        self.layer = Pixels::from_rgba(self.mask.width(), self.mask.height(), rgba_bytes);
    }
    fn rebuild(&mut self) {
        self.mask.as_mut().fill(0);
        let count = self.active().len();
        for s in &self.strokes[self.strokes.len() - count..] {
            mask::paint(&mut self.mask, s);
        }
        self.refresh()
    }
    pub fn back(&mut self, redo: bool) {
        if self.painting {
            return;
        }
        if redo {
            if let Some(s) = self.future.pop() {
                self.strokes.push(s);
            }
        } else if let Some(s) = self.strokes.pop() {
            self.future.push(s);
        }
        self.rebuild();
    }
    pub fn clear(&mut self) {
        if self.active().is_empty() {
            return;
        }
        self.strokes.push(Stroke {
            points: Vec::new(),
            diameter: 1.,
            erase: true,
        });
        self.future.clear();
        self.mask.as_mut().fill(0);
        self.refresh();
    }
    pub fn drag(&mut self, d: &mut Drag, tx: &mut Tx, space: bool) {
        let size = [d.w, d.h];
        self.cursor = Some([d.x, d.y]);
        if d.phase == Phase::Down {
            d.data = if tx.mods().alt {
                2.
            } else if self.tool == Tool::Hand || space || tx.button() == PointerButton::Middle {
                1.
            } else {
                0.
            };
            d.data_xy = if d.data == 2. {
                [self.diameter, 0.]
            } else {
                self.offset
            };
        }
        if d.data == 2. {
            self.change_size(d.data_xy[0] + d.dx * 0.001);
        } else if d.data == 1. {
            self.offset = [d.data_xy[0] + d.dx, d.data_xy[1] + d.dy];
            self.clamp(size);
        } else {
            let [x, y, w, h] = self.bounds(size);
            let px = (d.x - x) / w;
            let py = (d.y - y) / h;
            let point = [px.clamp(0., 1.), py.clamp(0., 1.)];
            if d.phase == Phase::Down {
                if !(0.0..=1.).contains(&px) || !(0.0..=1.).contains(&py) {
                    return;
                }
                self.painting = true;
                self.strokes.push(Stroke {
                    points: vec![point],
                    diameter: self.diameter,
                    erase: self.tool == Tool::Erase || tx.button() == PointerButton::Secondary,
                });
            }
            if !self.painting {
                return;
            }
            if let Some(line) = self.strokes.last_mut() {
                let last = *line.points.last().unwrap();
                if last != point {
                    line.points.push(point);
                }
                mask::line(&mut self.mask, last, point, line.diameter, line.erase);
            }
            if d.phase == Phase::Up {
                self.painting = false;
                if d.cancelled() {
                    self.strokes.pop();
                    self.rebuild();
                    return;
                }
                self.future.clear();
            }
            self.refresh();
        }
        tx.instant();
    }
}
