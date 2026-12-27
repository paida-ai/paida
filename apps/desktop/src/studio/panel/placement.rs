//! Canvas inspectors and the director share screen coordinates. The viewport,
//! scene data and the user's saved floating preference never depend on this layout.
use super::*;
use paida_kernel::Rect;
use tone::{metrics, space};

#[derive(Clone, Copy, Debug)]
pub(super) struct Lane {
    pub left: f32,
    pub right: f32,
}

// A header blocks an interval of toolbar origins. Select the nearest free
// interval at the current height. Only inspect the labels already rendered.
fn best_free_x(
    by: f32,
    bar_w: f32,
    prefer_x: f32,
    (lo, hi): (f32, f32),
    headers: &[[f32; 4]],
) -> Option<f32> {
    if lo > hi {
        return None;
    }
    let mut blocked = Vec::new();
    for &[x, y, w, h] in headers {
        if y < by + metrics::COMMAND && y + h > by {
            let limits = (x - bar_w - space::XS, x + w + space::XS);
            if limits.0 < hi && limits.1 > lo {
                blocked.push(limits);
            }
        }
    }
    if blocked.is_empty() {
        return Some(prefer_x.clamp(lo, hi));
    }
    blocked.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut cursor = lo;
    let mut best: Option<(f32, f32)> = None;
    let mut consider = |seg_lo: f32, seg_hi: f32| {
        if seg_lo > seg_hi {
            return;
        }
        let cand = prefer_x.clamp(seg_lo, seg_hi);
        let dist = (cand - prefer_x).abs();
        if best.is_none_or(|(best_d, best_x)| {
            dist < best_d - 1e-3 || ((dist - best_d).abs() <= 1e-3 && cand < best_x)
        }) {
            best = Some((dist, cand));
        }
    };

    for (b_lo, b_hi) in blocked {
        if b_lo >= cursor {
            consider(cursor, b_lo.min(hi));
        }
        cursor = cursor.max(b_hi);
        if cursor > hi {
            break;
        }
    }
    if cursor <= hi {
        consider(cursor, hi);
    }
    best.map(|(_, x)| x)
}

impl Lane {
    /// A long formatting bar can cover a neighbour's drag handle. Include
    /// the title strips above and below candidate toolbar positions in the
    /// same collision test as group labels. The query stays spatially bounded.
    pub fn clear_drama_titles(
        self,
        s: &Studio,
        id: Id,
        origin: [f32; 2],
        width: f32,
        card: [f32; 4],
        headers: &[[f32; 4]],
    ) -> [f32; 2] {
        let eye = s.board.view;
        let mut occupied = headers.to_vec();
        let visible = eye.zoom.clamp(0.48, 1.18);
        let line = (space::LG * visible).max(tone::font::DETAIL);
        let top = origin[1] - metrics::COMMAND * 2.;
        let bottom = origin[1] + metrics::COMMAND + line + space::XS * visible;
        for other in s
            .board
            .in_rect(eye.world([self.left, top]), eye.world([self.right, bottom]))
        {
            if other == id {
                continue;
            }
            let [x, y] = s.location(other);
            let w = s.board.nodes[&other].size[0] * eye.zoom;
            if w >= 42. {
                occupied.push([x, y - line - space::XS * visible, w, line]);
            }
        }
        let placed = self.clear_titles(origin, width, card, &occupied);
        // Last chance on short screens, still within the queried strip.
        // A more distant toolbar is too far from the selected card.
        let min_top = metrics::TITLE_BAR + metrics::ROW + space::MD;
        if placed == origin
            && top <= min_top
            && origin[1] > min_top
            && best_free_x(
                origin[1],
                width,
                origin[0],
                (origin[0], origin[0]),
                &occupied,
            )
            .is_none()
            && let Some(left) = best_free_x(
                min_top,
                width,
                origin[0],
                (self.left, self.right - width),
                &occupied,
            )
        {
            return [left, min_top];
        }
        placed
    }

    pub fn clear_titles(
        self,
        base: [f32; 2],
        width: f32,
        [card_left, card_top, card_w, _]: [f32; 4],
        headers: &[[f32; 4]],
    ) -> [f32; 2] {
        let [x, y] = base;
        if y + metrics::COMMAND > card_top - space::XL
            || !headers.iter().any(|&[l, t, w, h]| {
                l < x + width && l + w > x && t < y + metrics::COMMAND && t + h > y
            })
        {
            return base;
        }
        // When the card is smaller than its commands, keep it beneath them.
        // A forced side placement already avoids playback and should not move.
        let (a, b) = (card_left, card_left + card_w - width);
        let range = (
            self.left.max(a.min(b).min(x)),
            (self.right - width).min(a.max(b).max(x)),
        );
        let min_top = metrics::TITLE_BAR + metrics::ROW + space::MD;
        for lift in [
            0.,
            space::XL,
            metrics::COMMAND + space::XS,
            metrics::COMMAND * 2.,
        ] {
            let top = y - lift;
            if top < min_top {
                break;
            }
            if let Some(left) = best_free_x(top, width, x, range, headers) {
                return [left, top];
            }
        }
        base
    }

    fn canvas(s: &Studio, w: f32) -> Self {
        let gutter = if s.shell.work.stage == shell::Stage::Assets {
            space::MD
        } else {
            metrics::CANVAS_TOOLS + space::XL
        };
        Self {
            left: s.shell.left(w) + gutter,
            right: w - space::SM,
        }
    }

    pub fn width(self) -> f32 {
        (self.right - self.left).max(1.)
    }

    fn sides(self, panel: Rect) -> [Self; 2] {
        [
            Self {
                right: self.right.min(panel.x - space::SM),
                ..self
            },
            Self {
                left: self.left.max(panel.right() + space::SM),
                ..self
            },
        ]
    }

    /// The title and card are both hit targets. Keep a command bar clear
    /// of them and the side ports while the card approaches the window top.
    pub fn above_or_beside(
        self,
        [x, y, width, height]: [f32; 4],
        left: f32,
        bar_w: f32,
    ) -> Option<[f32; 2]> {
        let top = metrics::TITLE_BAR + metrics::ROW + space::MD;
        let command = metrics::COMMAND;
        let above = y - command - space::XXL;
        if above >= top {
            return Some([left, above]);
        }
        let gutter = space::XXL;
        let beside = (y + ((height - command) / 2.).clamp(0., space::XXL)).max(top);
        let room_right = self.right - (x + width + gutter);
        let room_left = x - gutter - self.left;
        if room_right.max(room_left) >= bar_w {
            let x = if room_right >= room_left {
                x + width + gutter
            } else {
                x - bar_w - gutter
            };
            return Some([x.clamp(self.left, self.right - bar_w), beside]);
        }
        None
    }

    /// Usually above the title. Near the window top, keep small cards
    /// readable by moving the controls alongside or below the thumbnail.
    /// A tall card can share the top strip with the candidate selector.
    pub fn media_tools(
        self,
        [x, y, width, height]: [f32; 4],
        left: f32,
        bar_w: f32,
        (badge, transport_h): (Option<[f32; 4]>, f32),
    ) -> [f32; 2] {
        if let Some(pos) = self.above_or_beside([x, y, width, height], left, bar_w) {
            return pos;
        }
        let top = metrics::TITLE_BAR + metrics::ROW + space::MD;
        let command = metrics::COMMAND;
        let bottom = y + height;
        let mut anchor = [left, (y + space::XS).max(top)];
        if let Some([dx, dy, bw, bh]) = badge {
            let right = x + dx + bw;
            let bottom_badge = y + dy + bh;
            if anchor[1] < bottom_badge + space::XXS
                && anchor[1] + command > y + dy
                && left < right + space::XS
                && left + bar_w > x + dx - space::XS
            {
                let before = x + dx - space::XS - bar_w;
                if before >= self.left {
                    anchor[0] = before;
                } else if right + space::XS + bar_w <= self.right {
                    anchor[0] = right + space::XS;
                } else {
                    anchor[1] = bottom_badge + space::XS;
                }
            }
        }
        if anchor[1] + command + space::XS > bottom - transport_h {
            [left, (bottom + space::SM).max(top)]
        } else {
            anchor
        }
    }

    /// Keep editor, tools and their menus in the same free column. Prefer the
    /// side nearest the node if both accommodate a normal-size prompt.
    pub fn for_node(s: &Studio, w: f32, h: f32, cx: f32) -> Self {
        let full = Self::canvas(s, w);
        let Some(panel) = s.director_obstacle(w, h) else {
            return full;
        };
        let [before, after] = full.sides(panel);
        let ideal = metrics::NODE_PROMPT[0];
        if before.width() >= ideal && after.width() >= ideal {
            if cx <= panel.x + panel.width * 0.5 {
                before
            } else {
                after
            }
        } else if before.width() >= after.width() {
            before
        } else {
            after
        }
    }
}

/// In very small windows a manually centred or extra-wide panel can leave
/// neither side usable. Limit only the presented bounds, and restore the
/// original position as soon as the inspector closes. Never move the camera.
pub(in crate::studio) fn room_for_editor(s: &Studio, w: f32, h: f32, mut panel: Rect) -> Rect {
    if !s.shell.work.stage.on_canvas() || s.editor.selected_link.is_some() {
        return panel;
    }
    if s.session.selected.is_empty() {
        return panel;
    }
    if let Some(id) = s.current() {
        let Some(node) = s.session.board.get(id) else {
            return panel;
        };
        let [x, y] = s.location(id);
        let z = s.session.board.view.zoom;
        if x + node.size[0] * z <= s.shell.left(w)
            || x >= w
            || y + node.size[1] * z < metrics::TITLE_BAR + metrics::ROW + space::SM
            || y > h
            || node.size[0] * z < 14.
        {
            return panel;
        }
    }
    let lane = Lane::canvas(s, w);
    let [before, after] = lane.sides(panel);
    let minimum = metrics::PROMPT_MIN_WIDTH.min(lane.width());
    if before.width().max(after.width()) >= minimum {
        return panel;
    }
    let right_start = lane.left + minimum + space::SM;
    let left_end = lane.right - minimum - space::SM;
    // Prefer the smallest translation. If an open library occupies most of
    // the window, the floating panel can sit over the library on the left.
    let right_room = w - space::SM - right_start;
    let left_room = left_end - space::SM;
    if right_room >= metrics::DIRECTOR_MIN[0] && right_start - panel.x <= panel.right() - left_end {
        panel.width = panel.width.min(right_room);
        panel.x = right_start;
    } else {
        panel.width = panel.width.min(left_room.max(metrics::DIRECTOR_MIN[0]));
        panel.x = (left_end - panel.width).max(space::SM);
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjacent_group_at_twenty_six_percent_leaves_room_for_video_tools() {
        let lane = Lane {
            left: 72.,
            right: 1358.,
        };
        let rect = [629.6, 426.2, 110.8, 64.6];
        let base = [470., 354.2];
        let headers = [[442.42, 354.52, 82., 22.]];
        let pos = lane.clear_titles(base, 430., rect, &headers);
        assert!((pos[0] - 532.42).abs() < 0.01 && pos[1] == base[1]);
        assert_eq!(lane.clear_titles(pos, 430., rect, &headers), pos);
        let narrow = Lane {
            left: 470.,
            right: 900.,
        };
        let lifted = narrow.clear_titles(base, 430., rect, &headers);
        assert!(lifted[1] + metrics::COMMAND <= headers[0][1]);
        assert_eq!(lifted[0], base[0]);
        let impossible = [[440., 200., 500., 200.]];
        assert_eq!(narrow.clear_titles(base, 430., rect, &impossible), base);
    }

    #[test]
    fn anchored_media_commands_leave_the_title_takes_and_transport_reachable() {
        // The title is above the card. Badge and transport are inside it.
        for lane_width in [320., 344., 756., 1286.] {
            let lane = Lane {
                left: 72.,
                right: 72. + lane_width,
            };
            for bar_width in [224., 292., 328., 430.]
                .into_iter()
                .filter(|&v| v <= lane_width)
            {
                for center in [96., lane.left + lane_width / 2., lane.right - 24.] {
                    let left = (center - bar_width / 2.).clamp(lane.left, lane.right - bar_width);
                    for z in [0.14, 0.18, 0.26, 0.39, 0.5, 0.735, 1., 1.5, 2.] {
                        let width = 426. * z;
                        let height = 252. * z;
                        let x = center - width / 2.;
                        let (badge, strip) = crate::studio::movie::card_overlays(width, height, 2);
                        for y in [94., 103., 123., 144., 159., 164., 168., 184., 254.] {
                            let [bx, by] = lane.media_tools(
                                [x, y, width, height],
                                left,
                                bar_width,
                                (badge, strip),
                            );
                            let clear = |l, t, w, h| {
                                bx + bar_width <= l
                                    || l + w <= bx
                                    || by + metrics::COMMAND <= t
                                    || t + h <= by
                            };
                            assert!(bx >= lane.left && bx + bar_width <= lane.right + 0.1);
                            assert!(by >= 96.);
                            assert!(clear(x, y - 29., width, 29.));
                            if strip > 0. {
                                assert!(clear(x, y + height - strip, width, strip));
                            }
                            if let Some([a, b, w, h]) = badge {
                                assert!(clear(x + a, y + b, w, h));
                            }
                        }
                    }
                }
            }
        }
    }
}
