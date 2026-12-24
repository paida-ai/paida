//! Deterministic, bounded vertical-stack placement for Director draft proposals.
//! Groups drafts by anchor while preserving original proposal order, clears
//! node bodies, title headers, and port handles on every side, and rejects
//! out-of-bounds or saturated layouts before mutating the canvas.
use crate::canvas::{Board, Id, Point};

/// Horizontal margin per node (matches `Session::beside` port/handle clearance).
pub(crate) const PAD_X: f32 = 26.;
/// Top clearance per node (clears the 33px header handle plus margin).
pub(crate) const PAD_TOP: f32 = 52.;
/// Bottom clearance per node (matches `Session::beside` bottom margin).
pub(crate) const PAD_BOTTOM: f32 = 20.;
/// Minimum vertical gap between two nodes so neither body nor header overlaps.
pub(crate) const STACK_GAP: f32 = PAD_TOP + PAD_BOTTOM;

const ANCHOR_GAP_X: f32 = 88.;
const COL_GAP: f32 = 86.;
const CANVAS_LIMIT: f32 = 10_000_000.;
const MAX_SEARCH_COLS: usize = 64;
const ROW_ORDER: [i32; 5] = [0, 1, -1, 2, -2];

#[derive(Clone, Copy, Debug)]
struct Rect {
    min: Point,
    max: Point,
}

fn rect_from(x: f32, y: f32, size: Point) -> Rect {
    Rect {
        min: [x, y],
        max: [x + size[0], y + size[1]],
    }
}

fn in_bounds(rect: Rect) -> bool {
    rect.min
        .iter()
        .chain(rect.max.iter())
        .all(|v| v.is_finite() && v.abs() <= CANVAS_LIMIT)
}

fn conflicts(a: Rect, b: Rect) -> bool {
    a.min[0] < b.max[0] + 2. * PAD_X
        && a.max[0] > b.min[0] - 2. * PAD_X
        && a.min[1] < b.max[1] + STACK_GAP
        && a.max[1] > b.min[1] - STACK_GAP
}

fn slot_is_clear(board: &Board, candidate: Rect, occupied: &[Rect]) -> bool {
    if !in_bounds(candidate) {
        return false;
    }
    if occupied.iter().any(|&other| conflicts(candidate, other)) {
        return false;
    }
    let pad_min = [candidate.min[0] - 2. * PAD_X, candidate.min[1] - STACK_GAP];
    let pad_max = [candidate.max[0] + 2. * PAD_X, candidate.max[1] + STACK_GAP];
    board.in_rect(pad_min, pad_max).is_empty()
}

fn search_columns(existing_nodes: usize, planned_groups: usize) -> usize {
    existing_nodes
        .saturating_add(planned_groups)
        .min(MAX_SEARCH_COLS)
        + 2
}

fn group_by_anchor(items: &[(Option<Id>, Point)]) -> Vec<(Option<Id>, Vec<usize>)> {
    let mut groups: Vec<(Option<Id>, Vec<usize>)> = Vec::new();
    for (idx, &(anchor, _)) in items.iter().enumerate() {
        if let Some((_, indices)) = groups.iter_mut().find(|(a, _)| *a == anchor) {
            indices.push(idx);
        } else {
            groups.push((anchor, vec![idx]));
        }
    }
    groups
}

fn place_beside_anchor(
    board: &Board,
    anchor_id: Id,
    stack_size: Point,
    occupied: &[Rect],
) -> Result<Point, String> {
    let anchor = board
        .get(anchor_id)
        .ok_or_else(|| format!("找不到节点 {anchor_id}"))?;
    let x0 = anchor.pos[0] + anchor.size[0] + ANCHOR_GAP_X;
    let y0 = anchor.pos[1] + (anchor.size[1] - stack_size[1]) * 0.5;
    if !x0.is_finite() || !y0.is_finite() {
        return Err("右侧画布空间不足，请先移动原节点".into());
    }
    let col_step = stack_size[0] + COL_GAP;
    let row_step = stack_size[1] + STACK_GAP;
    let max_cols = search_columns(board.nodes.len(), occupied.len());
    for col in 0..max_cols {
        let x = x0 + col as f32 * col_step;
        if !x.is_finite() || x + stack_size[0] > CANVAS_LIMIT {
            break;
        }
        if x < -CANVAS_LIMIT {
            continue;
        }
        for row in ROW_ORDER {
            let y = y0 + row as f32 * row_step;
            let candidate = rect_from(x, y, stack_size);
            if slot_is_clear(board, candidate, occupied) {
                return Ok(candidate.min);
            }
        }
    }
    Err("右侧画布空间不足，请先移动原节点".into())
}

fn place_centered(
    board: &Board,
    center: Point,
    stack_size: Point,
    occupied: &[Rect],
) -> Result<Point, String> {
    let x0 = center[0] - stack_size[0] * 0.5;
    let y0 = center[1] - stack_size[1] * 0.5;
    if !x0.is_finite() || !y0.is_finite() {
        return Err("画布中心空间不足，请先调整视图或移动现有节点".into());
    }
    let col_step = stack_size[0] + COL_GAP;
    let row_step = stack_size[1] + STACK_GAP;
    let max_half = board
        .nodes
        .len()
        .saturating_add(occupied.len())
        .min(MAX_SEARCH_COLS / 2)
        + 1;
    let mut cols = Vec::with_capacity(max_half * 2 + 1);
    cols.push(0);
    for offset in 1..=max_half as i32 {
        cols.push(offset);
        cols.push(-offset);
    }
    for col in cols {
        let x = x0 + col as f32 * col_step;
        for row in ROW_ORDER {
            let y = y0 + row as f32 * row_step;
            let candidate = rect_from(x, y, stack_size);
            if slot_is_clear(board, candidate, occupied) {
                return Ok(candidate.min);
            }
        }
    }
    Err("画布中心空间不足，请先调整视图或移动现有节点".into())
}

/// Plan positions for all draft items before mutating the board.
/// Returns one top-left coordinate per item in the original input order.
pub(super) fn plan_draft_positions(
    board: &Board,
    center: Point,
    items: &[(Option<Id>, Point)],
) -> Result<Vec<Point>, String> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    for &(_, size) in items {
        if !size.iter().all(|v| v.is_finite() && *v > 0.) {
            return Err("节点尺寸无效".into());
        }
    }

    let mut positions = vec![[0.; 2]; items.len()];
    let mut occupied: Vec<Rect> = Vec::new();
    for (anchor, indices) in group_by_anchor(items) {
        let stack_w = indices
            .iter()
            .map(|&idx| items[idx].1[0])
            .fold(0f32, f32::max);
        let stack_h = indices.iter().map(|&idx| items[idx].1[1]).sum::<f32>()
            + (indices.len().saturating_sub(1) as f32) * STACK_GAP;
        if !stack_w.is_finite() || !stack_h.is_finite() {
            return Err("节点位置或尺寸超出范围".into());
        }
        let stack_size = [stack_w, stack_h];
        let origin = match anchor {
            Some(aid) => place_beside_anchor(board, aid, stack_size, &occupied)?,
            None => place_centered(board, center, stack_size, &occupied)?,
        };
        let mut y = origin[1];
        for &idx in &indices {
            positions[idx] = [origin[0], y];
            y += items[idx].1[1] + STACK_GAP;
        }
        occupied.push(rect_from(origin[0], origin[1], stack_size));
    }
    Ok(positions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Kind;

    #[test]
    fn saturated_column_near_world_edge_fails_and_search_stays_bounded() {
        let mut board = Board::default();
        let text = Kind::Text.default_size();
        let anchor = board.add(Kind::Text, [CANVAS_LIMIT - 600., 0.], "锚点");
        let stack_h = text[1] * 2. + STACK_GAP;
        let x0 = CANVAS_LIMIT - 600. + text[0] + ANCHOR_GAP_X;
        let y0 = (text[1] - stack_h) * 0.5;
        let row_step = stack_h + STACK_GAP;
        for row in ROW_ORDER {
            board.add(Kind::Text, [x0, y0 + row as f32 * row_step], "占用");
        }
        let items = vec![(Some(anchor), text), (Some(anchor), text)];
        assert!(plan_draft_positions(&board, [0., 0.], &items).is_err());

        // Center search with non-finite viewport center fails without panicking.
        assert!(plan_draft_positions(&board, [f32::NAN, 0.], &[(None, text)]).is_err());

        // Even when the board contains many nodes blocking the right side, search is capped.
        let mut crowded = Board::default();
        let start = crowded.add(Kind::Text, [0., 0.], "起点");
        let cx0 = text[0] + ANCHOR_GAP_X;
        let col_step = text[0] + COL_GAP;
        for col in 0..(MAX_SEARCH_COLS + 4) {
            for row in ROW_ORDER {
                crowded.add(
                    Kind::Text,
                    [
                        cx0 + col as f32 * col_step,
                        row as f32 * (text[1] + STACK_GAP),
                    ],
                    "墙",
                );
            }
        }
        let err = plan_draft_positions(&crowded, [0., 0.], &[(Some(start), text)]).unwrap_err();
        assert!(err.contains("空间不足"));
    }

    #[test]
    fn missing_anchor_and_near_right_edge_center_cluster_behave_safely() {
        let board = Board::default();
        let text = Kind::Text.default_size();
        assert!(plan_draft_positions(&board, [0., 0.], &[(Some(999), text)]).is_err());

        // Viewport centered at right edge shifts the centered cluster safely into bounds.
        let placed =
            plan_draft_positions(&board, [CANVAS_LIMIT, 0.], &[(None, text), (None, text)])
                .unwrap();
        assert_eq!(placed.len(), 2);
        assert_eq!(placed[0][0], placed[1][0]);
        assert!(placed[0][1] < placed[1][1]);
        assert!(placed[0][0] + text[0] <= CANVAS_LIMIT);
        assert!(placed[1][1] + text[1] <= CANVAS_LIMIT);
    }
}
