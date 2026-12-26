//! One marker identifies an action in the source and its desired time in the cut.
//! An optional gap after it can remove a repeated action and bridge the cut.
//! The opening, closing frame and running time are shared by both candidates.
use paida_core::video::RecutSpan;

const MAX_MARKS: usize = 31; // one last span always runs to the closing frame

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    Source,
    Output,
    Skip,
    Bridge,
}

impl Field {
    pub fn key(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Output => "output",
            Self::Skip => "skip",
            Self::Bridge => "bridge",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Source => "原片时点",
            Self::Output => "重剪时点",
            Self::Skip => "跳过原片",
            Self::Bridge => "过渡补帧",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Mark {
    pub source: u32,
    pub output: u32,
    pub skip: u32,
    pub bridge: u32,
}

impl Mark {
    pub fn value(self, field: Field) -> u32 {
        match field {
            Field::Source => self.source,
            Field::Output => self.output,
            Field::Skip => self.skip,
            Field::Bridge => self.bridge,
        }
    }

    fn after(self) -> (u32, u32) {
        (self.source + 1 + self.skip, self.output + 1 + self.bridge)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Timing {
    pub frames: u32,
    pub fps: u32,
    pub marks: Vec<Mark>,
    pub selected: usize,
}

impl Timing {
    pub fn new(frames: u32, fps: u32) -> Self {
        debug_assert!((2..=900).contains(&frames));
        let mut draft = Self {
            frames,
            fps,
            marks: Vec::new(),
            selected: 0,
        };
        // A movable initial handle. Until an edit is made this is an exact 1:1 map.
        if frames >= 4 {
            draft.add((frames / 2).min(frames - 3));
        }
        draft
    }

    pub fn current(&self) -> Option<Mark> {
        self.marks.get(self.selected).copied()
    }

    /// Caller binds the recipe to a freshly probed source first. Use the
    /// actual frame deltas, including the omitted and interpolated ranges.
    pub fn restore(&mut self, record: &paida_core::video::RecutRecord) {
        self.marks = record
            .spans
            .windows(2)
            .map(|pair| Mark {
                source: pair[0].source_end,
                output: pair[0].output_end,
                skip: pair[1].source_start - pair[0].source_end - 1,
                bridge: pair[1].output_start - pair[0].output_end - 1,
            })
            .collect();
        self.selected = 0;
    }

    pub fn changed(&self) -> bool {
        self.marks
            .iter()
            .any(|m| m.source != m.output || m.skip > 0 || m.bridge > 0)
    }

    pub fn seconds(&self, frame: u32) -> f64 {
        f64::from(frame) / f64::from(self.fps)
    }

    pub fn nearest_frame(&self, seconds: f64) -> u32 {
        ((seconds * f64::from(self.fps)).round() as u32).min(self.frames - 1)
    }

    fn start(&self, index: usize) -> (u32, u32) {
        index
            .checked_sub(1)
            .map_or((0, 0), |i| self.marks[i].after())
    }

    fn end(&self, index: usize) -> (u32, u32) {
        self.marks
            .get(index)
            .map_or((self.frames - 1, self.frames - 1), |m| (m.source, m.output))
    }

    fn insertion(&self, source: u32) -> Option<(usize, Mark)> {
        if self.marks.len() >= MAX_MARKS {
            return None;
        }
        let i = self.marks.partition_point(|m| m.source < source);
        let (a, x) = self.start(i);
        let (b, y) = self.end(i);
        // A marker is the last frame of the left interval, inclusive. Both
        // children must retain at least two frames on both clocks.
        if source <= a || source > b.saturating_sub(2) || y - x < 3 {
            return None;
        }
        let output = x + ((source - a) * (y - x) + (b - a) / 2) / (b - a);
        Some((
            i,
            Mark {
                source,
                output: output.clamp(x + 1, y - 2),
                skip: 0,
                bridge: 0,
            },
        ))
    }

    pub fn can_add(&self, source: u32) -> bool {
        self.insertion(source).is_some()
    }

    pub fn add(&mut self, source: u32) {
        if let Some((index, mark)) = self.insertion(source) {
            self.marks.insert(index, mark);
            self.selected = index;
        }
    }

    pub fn remove(&mut self) {
        if self.current().is_some() {
            self.marks.remove(self.selected);
            self.selected = self.selected.min(self.marks.len().saturating_sub(1));
        }
    }

    pub fn limits(&self, field: Field) -> Option<(u32, u32)> {
        let m = self.current()?;
        let (a, x) = self.start(self.selected);
        let (b, y) = self.end(self.selected + 1);
        Some(match field {
            Field::Source => (a + 1, b - 2 - m.skip),
            Field::Output => (x + 1, y - 2 - m.bridge),
            Field::Skip => (0, b - m.source - 2),
            Field::Bridge => (0, self.fps.min(y - m.output - 2)),
        })
    }

    pub fn set(&mut self, field: Field, value: u32) {
        if let Some((min, max)) = self.limits(field) {
            let mark = &mut self.marks[self.selected];
            let value = value.clamp(min, max);
            match field {
                Field::Source => mark.source = value,
                Field::Output => mark.output = value,
                Field::Skip => mark.skip = value,
                Field::Bridge => mark.bridge = value,
            }
        }
    }

    pub fn spans(&self) -> Vec<RecutSpan> {
        (0..=self.marks.len())
            .map(|i| {
                let (source_start, output_start) = self.start(i);
                let (source_end, output_end) = self.end(i);
                RecutSpan {
                    source_start,
                    source_end,
                    output_start,
                    output_end,
                }
            })
            .collect()
    }
}
