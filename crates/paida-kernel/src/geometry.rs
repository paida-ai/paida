//! Logical window geometry types decoupled from any rendering toolkit.

/// Two-dimensional size in logical points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }

    pub const fn from_array(values: [f32; 2]) -> Self {
        Self::new(values[0], values[1])
    }

    pub const fn to_array(self) -> [f32; 2] {
        [self.width, self.height]
    }
}

/// Axis-aligned rectangle defined by origin and extent in logical points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn from_array(values: [f32; 4]) -> Self {
        Self::new(values[0], values[1], values[2], values[3])
    }

    pub const fn to_array(self) -> [f32; 4] {
        [self.x, self.y, self.width, self.height]
    }

    pub const fn size(self) -> Size {
        Size::new(self.width, self.height)
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// Shrinks and shifts the rectangle so it fits within `bounds`.
    pub fn clamp_within(self, bounds: Bounds) -> Self {
        let width = self.width.min(bounds.width().max(1.));
        let height = self.height.min(bounds.height().max(1.));
        Self {
            x: self
                .x
                .clamp(bounds.left, (bounds.right - width).max(bounds.left)),
            y: self
                .y
                .clamp(bounds.top, (bounds.bottom - height).max(bounds.top)),
            width,
            height,
        }
    }
}

/// Axis-aligned inset bounds defined by left/top/right/bottom coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Bounds {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn width(self) -> f32 {
        self.right - self.left
    }

    pub fn height(self) -> f32 {
        self.bottom - self.top
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_within_shrinks_and_keeps_inside_narrow_bounds() {
        let bounds = Bounds::new(8., 108., 208., 258.);
        let rect = Rect::new(500., -20., 400., 640.).clamp_within(bounds);
        assert_eq!(rect, Rect::new(8., 108., 200., 150.));
    }

    #[test]
    fn clamp_within_handles_collapsed_bounds() {
        let bounds = Bounds::new(8., 108., 4., 100.);
        let rect = Rect::new(0., 0., 40., 40.).clamp_within(bounds);
        assert_eq!(rect, Rect::new(8., 108., 1., 1.));
    }
}
