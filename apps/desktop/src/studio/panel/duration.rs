//! The handle snaps to the selected model's legal durations. A sparse set
//! (for example 5, 10) never implies support for the seconds in between.
use super::{NodePopover, composer::resolve_media, panel_backing, params_popover::pop_y};
use crate::canvas::{Id, Node};
use crate::studio::services::MediaConstraints;
use crate::studio::*;
use paida_ui::{
    appearance::Elevation,
    controls::action,
    paint::{box_at, caption},
    tokens::{font, metrics, radius, space},
};
use rune::Cursor;

const TRACK: &str = "node-duration-slider";
const INSET: f32 = space::SM;

fn choices(s: &Studio, n: &Node) -> (Vec<u32>, usize) {
    let media = resolve_media(s, n);
    let mut options = media
        .constraints
        .as_ref()
        .map(MediaConstraints::legal_durations)
        .unwrap_or_default();
    options.sort_unstable();
    options.dedup();
    let index = media
        .tuple
        .seconds
        .and_then(|sec| options.binary_search(&sec).ok())
        .unwrap_or(0);
    (options, index)
}

fn position(index: usize, count: usize, width: f32) -> f32 {
    let span = (width - 2. * INSET).max(1.);
    INSET + span * index as f32 / count.saturating_sub(1).max(1) as f32
}

fn nearest(x: f32, width: f32, count: usize) -> usize {
    let span = (width - 2. * INSET).max(1.);
    (((x - INSET) / span).clamp(0., 1.) * count.saturating_sub(1) as f32).round() as usize
}

pub(in crate::studio) fn key(s: &mut Studio, e: &KeyEvent, tx: &mut Tx) -> bool {
    if super::drama::duration_key(s, e, tx) {
        return true;
    }
    if s.draft.popover != Some(NodePopover::Duration) || tx.focused() != Some(TRACK) {
        return false;
    }
    let Some(node) = s.draft.owner.and_then(|id| s.board.get(id)) else {
        return false;
    };
    let id = node.id;
    let (options, index) = choices(s, node);
    match e.key {
        Key::Left | Key::Down => {
            if let Some(sec) = options.get(index.saturating_sub(1)) {
                s.draft.prefs_mut(id).seconds = Some(*sec);
            }
        }
        Key::Right | Key::Up => {
            if let Some(sec) = options.get(index + 1) {
                s.draft.prefs_mut(id).seconds = Some(*sec);
            }
        }
        Key::Enter => {
            s.draft.close_popover();
            tx.focus("node-duration-trigger", false);
        }
        _ => return false,
    }
    tx.instant();
    true
}

fn rail(id: Id, options: Vec<u32>, index: usize, width: f32) -> El {
    let x = position(index, options.len(), width);
    let current = options[index];
    let span = width - INSET * 2.;
    let mut track = el()
        .key(TRACK)
        .role("slider")
        .label(format!("视频时长 {current} 秒，用左右方向键调整"))
        .focusable(true)
        .keyboard_focus_only()
        .focus_ring(1.5, 1., c(tone::TOOL.focus))
        .size(width, 24.)
        .radius(radius::SMALL)
        .cursor(Cursor::Pointer)
        .child(
            box_at(INSET, 8., span, 8.)
                .radius(radius::CHIP)
                .fill(c(tone::SLOT)),
        )
        .child(
            box_at(INSET, 8., x - INSET, 8.)
                .radius(radius::CHIP)
                .fill(c(tone::MUTED)),
        );
    // Limit tick labels only. All choices remain reachable by dragging or keyboard.
    let step = options
        .len()
        .saturating_sub(1)
        .div_ceil(((width - 2. * INSET) / 34.).floor().max(1.) as usize)
        .max(1);
    for i in (0..options.len()).step_by(step) {
        let px = position(i, options.len(), width);
        track = track.child(box_at(px - 1., 11., 2., 2.).radius(1.).fill(c(tone::INK)));
    }
    track
        .child(
            box_at(x - 2., 4., 4., 16.)
                .radius(radius::CHIP)
                .fill(c(tone::INK)),
        )
        .on_drag(move |s: &mut Studio, d, tx| {
            if s.draft.owner != Some(id) || s.draft.popover != Some(NodePopover::Duration) {
                return;
            }
            if d.phase == Phase::Down {
                tx.focus(TRACK, false);
                d.data = s
                    .draft
                    .prefs_for(id)
                    .and_then(|p| p.seconds)
                    .map_or(-1., |v| v as f32);
            }
            s.draft.prefs_mut(id).seconds = if d.cancelled() {
                (d.data >= 0.).then_some(d.data as u32)
            } else {
                Some(options[nearest(d.x, d.w, options.len())])
            };
            tx.instant();
        })
}

pub(super) fn popover(
    s: &Studio,
    n: &Node,
    px: f32,
    anchor_y: f32,
    w: f32,
    h: f32,
    left_safe: f32,
    top_safe: f32,
) -> El {
    let id = n.id;
    let (options, index) = choices(s, n);
    let Some(current) = options.get(index).copied() else {
        return el();
    };
    let width = metrics::DURATION_WIDTH.min(w - left_safe - space::SM);
    let height = 92.;
    let x = (px + 180.).clamp(left_safe, (w - width - space::SM).max(left_safe));
    let y = pop_y(anchor_y, height, h, top_safe);
    let rail_w = (width - 2. * space::SM - 78.).max(96.);
    let mut panel = box_at(x, y, width, height)
        .key("node-duration-popover")
        .role("dialog")
        .label("选择视频生成时长")
        .radius(radius::TILE)
        .fill(c(tone::MENU))
        .border(space::HAIR, c(tone::EDGE_SOFT))
        .elevation(tone::POPOVER_SHADOW)
        .child(panel_backing(width, height))
        .child(
            caption("选择视频生成时长", font::CAPTION, font::NORMAL, tone::MUTED)
                .absolute(space::MD, space::SM),
        )
        .child(
            box_at(width - 80., 36., 64., 36.)
                .radius(radius::ELEMENT)
                .key("node-duration-value")
                .fill(c(tone::INPUT))
                .center()
                .child(caption(
                    format!("{current} s"),
                    font::BODY,
                    font::MEDIUM,
                    tone::INK,
                )),
        );
    let steps = ((rail_w - 2. * INSET) / 34.).floor().max(1.) as usize;
    let last = options.len().saturating_sub(1);
    let shown = last.min(steps);
    for tick in 0..=shown {
        let i = (tick * last + shown / 2) / shown.max(1);
        let sec = options[i];
        let x = position(i, options.len(), rail_w);
        panel = panel.child(
            action(
                format!("node-dur-{sec}"),
                format!("{sec} 秒"),
                30.,
                24.,
                move |s: &mut Studio, tx| {
                    s.draft.prefs_mut(id).seconds = Some(sec);
                    s.draft.close_popover();
                    tx.focus("node-duration-trigger", false);
                },
            )
            .center()
            .a11y_selected(index == i)
            .radius(radius::SMALL)
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
            .child(caption(
                sec.to_string(),
                font::MICRO,
                font::MEDIUM,
                if i == index { tone::INK } else { tone::LESS },
            ))
            .absolute(space::SM + x - 15., 56.),
        );
    }
    panel.child(rail(id, options, index, rail_w).absolute(space::SM, 32.))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discrete_positions_round_trip_and_clamp() {
        for count in [2, 3, 5, 8, 14, 26] {
            for width in [212., 268., 310.] {
                for index in 0..count {
                    assert_eq!(nearest(position(index, count, width), width, count), index);
                }
                assert_eq!(nearest(-20., width, count), 0);
                assert_eq!(nearest(width + 11., width, count), count - 1);
            }
        }
    }
}
