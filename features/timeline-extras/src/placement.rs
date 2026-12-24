//! Pure geometry helpers for centering and fitting canvas nodes inside the
//! unobstructed viewport away from a floating right-side (or dragged) overlay.
use paida_kernel::{Bounds, Rect, Size};

/// Computes the largest unobstructed canvas rectangle inside `work_bounds`
/// after carving out `overlay` (plus `gap` breathing room).
pub fn safe_canvas_bounds(
    viewport: Size,
    work_bounds: Bounds,
    overlay: Option<Rect>,
    gap: f32,
) -> Bounds {
    let clamped = Bounds::new(
        work_bounds.left.clamp(0., viewport.width),
        work_bounds.top.clamp(0., viewport.height),
        work_bounds.right.clamp(0., viewport.width),
        work_bounds.bottom.clamp(0., viewport.height),
    );
    let Some(ov) = overlay else {
        return clamped;
    };
    if ov.width <= 0. || ov.height <= 0. || !rects_overlap(clamped, ov, gap) {
        return clamped;
    }

    let safe_gap = gap.max(0.);
    let left_band = Bounds::new(
        clamped.left,
        clamped.top,
        (ov.x - safe_gap).min(clamped.right),
        clamped.bottom,
    );
    let right_band = Bounds::new(
        (ov.right() + safe_gap).max(clamped.left),
        clamped.top,
        clamped.right,
        clamped.bottom,
    );
    let top_band = Bounds::new(
        clamped.left,
        clamped.top,
        clamped.right,
        (ov.y - safe_gap).min(clamped.bottom),
    );
    let bottom_band = Bounds::new(
        clamped.left,
        (ov.bottom() + safe_gap).max(clamped.top),
        clamped.right,
        clamped.bottom,
    );

    // Prefer left/right horizontal splits when comfortably wide so right-side
    // (or left-dragged) panels always keep full vertical framing.
    let horiz = if left_band.width() >= right_band.width() {
        left_band
    } else {
        right_band
    };
    if horiz.width() >= 220. && horiz.height() >= 140. {
        return horiz;
    }

    let candidates = [left_band, right_band, top_band, bottom_band];
    candidates
        .into_iter()
        .filter(|b| b.width() > 40. && b.height() > 40.)
        .max_by(|a, b| (a.width() * a.height()).total_cmp(&(b.width() * b.height())))
        .unwrap_or(clamped)
}

/// Computes `(offset, zoom)` centering and fitting all `rects` inside `safe`.
pub fn fit_viewport_for_rects(
    rects: &[Rect],
    safe: Bounds,
    current_zoom: f32,
    pad: f32,
    min_zoom: f32,
    max_zoom: f32,
) -> Option<([f32; 2], f32)> {
    if rects.is_empty() || safe.width() <= 1. || safe.height() <= 1. {
        return None;
    }
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for r in rects {
        if !r.x.is_finite()
            || !r.y.is_finite()
            || !r.width.is_finite()
            || !r.height.is_finite()
            || r.width <= 0.
            || r.height <= 0.
        {
            return None;
        }
        min_x = min_x.min(r.x);
        min_y = min_y.min(r.y);
        max_x = max_x.max(r.right());
        max_y = max_y.max(r.bottom());
    }
    let span_w = (max_x - min_x).max(1.);
    let span_h = (max_y - min_y).max(1.);
    let safe_w = safe.width();
    let safe_h = safe.height();
    let margin = pad.max(0.).min(safe_w * 0.12).min(safe_h * 0.12);
    let avail_w = (safe_w - margin * 2.).max(1.);
    let avail_h = (safe_h - margin * 2.).max(1.);

    let lo = min_zoom.max(0.0001);
    let hi = max_zoom.max(lo);
    let fit_zoom = (avail_w / span_w).min(avail_h / span_h);
    let base_zoom = if current_zoom.is_finite() {
        current_zoom.clamp(0.25_f32.max(lo).min(hi), hi)
    } else {
        1.0_f32.clamp(lo, hi)
    };
    let zoom = base_zoom.min(fit_zoom).clamp(lo, hi);
    if !zoom.is_finite() {
        return None;
    }

    let safe_cx = (safe.left + safe.right) * 0.5;
    let safe_cy = (safe.top + safe.bottom) * 0.5;
    let world_cx = (min_x + max_x) * 0.5;
    let world_cy = (min_y + max_y) * 0.5;
    let offset = [safe_cx - world_cx * zoom, safe_cy - world_cy * zoom];
    if !offset[0].is_finite() || !offset[1].is_finite() {
        return None;
    }
    Some((offset, zoom))
}

/// Projects `node` into screen space and checks it stays fully within `bounds`.
pub fn node_fits_within(node: Rect, offset: [f32; 2], zoom: f32, bounds: Bounds) -> bool {
    let sx = node.x * zoom + offset[0];
    let sy = node.y * zoom + offset[1];
    let sr = node.right() * zoom + offset[0];
    let sb = node.bottom() * zoom + offset[1];
    sx >= bounds.left - 0.5
        && sy >= bounds.top - 0.5
        && sr <= bounds.right + 0.5
        && sb <= bounds.bottom + 0.5
}

fn rects_overlap(bounds: Bounds, rect: Rect, gap: f32) -> bool {
    let g = gap.max(0.);
    rect.x - g < bounds.right
        && rect.right() + g > bounds.left
        && rect.y - g < bounds.bottom
        && rect.bottom() + g > bounds.top
}
