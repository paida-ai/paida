//! Window-local transitions. A reversal starts at the value currently on screen.
//! The Rune clock also drives the interaction replays, independent of refresh rate.

#[derive(Clone, Copy, Debug, Default)]
pub struct Slide {
    from: f32,
    value: f32,
    to: f32,
    began: f64,
    initialized: bool,
}
impl Slide {
    pub fn read(self, target: bool) -> f32 {
        if self.initialized {
            self.value
        } else {
            f32::from(target)
        }
    }
    pub fn at(&self) -> f32 {
        self.value
    }
    pub fn snap(&mut self, to: f32) {
        self.value = to;
        self.from = to;
        self.to = to;
        self.initialized = true;
    }
    pub fn step(&mut self, t: f64, target: bool, duration: f32, reduce: bool) -> bool {
        let want = f32::from(target);
        if !self.initialized || reduce || duration <= 0. {
            let dirty = self.value != want;
            self.snap(want);
            return dirty;
        }
        if self.to != want {
            self.from = self.value;
            self.began = t;
            self.to = want;
        }
        if self.value == want {
            return false;
        }
        let travel = (self.from - want).abs();
        let x = (((t - self.began) as f32) / (duration * travel.max(0.48))).clamp(0., 1.);
        let factor = 1. - (1. - x).powi(3) * (1. + 1.75 * x);
        self.value = if x >= 1. {
            want
        } else {
            self.from + (want - self.from) * factor
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reverse_without_jumping_and_settle() {
        let mut tween = Slide::default();
        tween.snap(0.);
        tween.step(6., true, 0.25, false);
        tween.step(6.12, true, 0.25, false);
        let x = tween.value;
        assert!(x > 0.4 && x < 1.);
        tween.step(6.12, false, 0.25, false);
        assert_eq!(x, tween.value);
        tween.step(6.5, false, 0.25, false);
        assert_eq!(tween.value, 0.);
        assert!(!tween.step(7., false, 0.25, false));
        tween.step(7., true, 0.25, true);
        assert_eq!(tween.value, 1.);
    }
}
