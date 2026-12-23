//! Deterministic alignment, distribution and grid tidying calculations.
use super::{Id, Node, Point};
use serde::{Deserialize, Serialize};

pub const DEFAULT_GAP: f32 = 32.;
pub const MIN_GAP: f32 = 8.;
pub const MAX_GAP: f32 = 240.;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArrangeMode {
    AlignLeft,
    AlignCenterX,
    AlignRight,
    AlignTop,
    AlignCenterY,
    AlignBottom,
    DistributeHorizontal,
    DistributeVertical,
    TidyGrid,
}

fn valid_point(p: Point) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() <= 10_000_000.)
}

pub fn compute_arrangement(
    nodes: &[&Node],
    mode: ArrangeMode,
    gap: Option<f32>,
    columns: Option<usize>,
) -> Result<Vec<(Id, Point)>, String> {
    let min_count = match mode {
        ArrangeMode::DistributeHorizontal | ArrangeMode::DistributeVertical => 3,
        _ => 2,
    };
    if nodes.len() < min_count {
        return Err(if min_count == 3 {
            "分布操作至少需要选中 3 个节点".into()
        } else {
            "整理操作至少需要选中 2 个节点".into()
        });
    }
    let gap = gap.unwrap_or(DEFAULT_GAP);
    if !gap.is_finite() || !(MIN_GAP..=MAX_GAP).contains(&gap) {
        return Err("间距需在 8 至 240 之间".into());
    }
    if columns.is_some_and(|c| !(1..=64).contains(&c)) {
        return Err("列数需在 1 至 64 之间".into());
    }

    let min_x = nodes.iter().map(|n| n.pos[0]).fold(f32::MAX, f32::min);
    let max_r = nodes
        .iter()
        .map(|n| n.pos[0] + n.size[0])
        .fold(f32::MIN, f32::max);
    let min_y = nodes.iter().map(|n| n.pos[1]).fold(f32::MAX, f32::min);
    let max_b = nodes
        .iter()
        .map(|n| n.pos[1] + n.size[1])
        .fold(f32::MIN, f32::max);

    let mut target: Vec<(Id, Point)> = match mode {
        ArrangeMode::AlignLeft => nodes.iter().map(|n| (n.id, [min_x, n.pos[1]])).collect(),
        ArrangeMode::AlignCenterX => {
            let cx = (min_x + max_r) * 0.5;
            nodes
                .iter()
                .map(|n| (n.id, [cx - n.size[0] * 0.5, n.pos[1]]))
                .collect()
        }
        ArrangeMode::AlignRight => nodes
            .iter()
            .map(|n| (n.id, [max_r - n.size[0], n.pos[1]]))
            .collect(),
        ArrangeMode::AlignTop => nodes.iter().map(|n| (n.id, [n.pos[0], min_y])).collect(),
        ArrangeMode::AlignCenterY => {
            let cy = (min_y + max_b) * 0.5;
            nodes
                .iter()
                .map(|n| (n.id, [n.pos[0], cy - n.size[1] * 0.5]))
                .collect()
        }
        ArrangeMode::AlignBottom => nodes
            .iter()
            .map(|n| (n.id, [n.pos[0], max_b - n.size[1]]))
            .collect(),
        ArrangeMode::DistributeHorizontal => distribute_axis(nodes, 0),
        ArrangeMode::DistributeVertical => distribute_axis(nodes, 1),
        ArrangeMode::TidyGrid => tidy_grid(nodes, min_x, min_y, gap, columns),
    };

    for &(_, p) in &target {
        if !valid_point(p) {
            return Err("整理后的节点位置超出画布范围".into());
        }
    }
    target.retain(|&(id, new_pos)| {
        nodes.iter().find(|n| n.id == id).is_some_and(|n| {
            (n.pos[0] - new_pos[0]).abs() > 0.01 || (n.pos[1] - new_pos[1]).abs() > 0.01
        })
    });
    Ok(target)
}

fn distribute_axis(nodes: &[&Node], axis: usize) -> Vec<(Id, Point)> {
    let mut sorted = nodes.to_vec();
    sorted.sort_by(|a, b| {
        let ca = a.pos[axis] + a.size[axis] * 0.5;
        let cb = b.pos[axis] + b.size[axis] * 0.5;
        ca.total_cmp(&cb).then_with(|| a.id.cmp(&b.id))
    });
    let start = sorted.first().unwrap().pos[axis];
    let last = sorted.last().unwrap();
    let end = last.pos[axis] + last.size[axis];
    let total_size: f32 = sorted.iter().map(|n| n.size[axis]).sum();
    let spacing = (end - start - total_size) / (sorted.len() - 1) as f32;
    let mut cursor = start;
    sorted
        .into_iter()
        .map(|n| {
            let mut pos = n.pos;
            pos[axis] = cursor;
            cursor += n.size[axis] + spacing;
            (n.id, pos)
        })
        .collect()
}

fn tidy_grid(
    nodes: &[&Node],
    origin_x: f32,
    origin_y: f32,
    gap: f32,
    columns: Option<usize>,
) -> Vec<(Id, Point)> {
    let count = nodes.len();
    let cols = columns
        .unwrap_or_else(|| (count as f32).sqrt().ceil() as usize)
        .clamp(1, count);
    let rows = count.div_ceil(cols);
    let mut ordered = nodes.to_vec();
    let min_h = ordered
        .iter()
        .map(|n| n.size[1])
        .fold(f32::MAX, f32::min)
        .max(1.);
    let row_band = (min_h * 0.5).max(40.);
    ordered.sort_by(|a, b| {
        let ra = (a.pos[1] / row_band).round() as i64;
        let rb = (b.pos[1] / row_band).round() as i64;
        ra.cmp(&rb)
            .then_with(|| a.pos[0].total_cmp(&b.pos[0]))
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut col_w = vec![0f32; cols];
    let mut row_h = vec![0f32; rows];
    for (idx, n) in ordered.iter().enumerate() {
        let r = idx / cols;
        let c = idx % cols;
        col_w[c] = col_w[c].max(n.size[0]);
        row_h[r] = row_h[r].max(n.size[1]);
    }
    let mut col_x = vec![origin_x; cols];
    for c in 1..cols {
        col_x[c] = col_x[c - 1] + col_w[c - 1] + gap;
    }
    let mut row_y = vec![origin_y; rows];
    for r in 1..rows {
        row_y[r] = row_y[r - 1] + row_h[r - 1] + gap;
    }
    ordered
        .into_iter()
        .enumerate()
        .map(|(idx, n)| (n.id, [col_x[idx % cols], row_y[idx / cols]]))
        .collect()
}
