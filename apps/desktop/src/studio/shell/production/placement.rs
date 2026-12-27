//! Keep new cards close to what is already on screen. Fitting each new card
//! independently should not lay out an entire episode along a diagonal.
use super::*;
use paida_service::operations::Viewport;

const MARGIN: [f32; 2] = [48., 76.];
const MAX_NEIGHBOURS: usize = 28;

#[derive(Clone, Copy)]
struct Bounds {
    low: Point,
    high: Point,
}

impl Bounds {
    fn at(pos: Point, size: Point) -> Self {
        Self {
            low: pos,
            high: [pos[0] + size[0], pos[1] + size[1]],
        }
    }
    fn distance_to(&self, [x, y]: Point) -> f32 {
        let a = (self.high[0] + self.low[0]) * 0.5 - x;
        let b = (self.high[1] + self.low[1]) * 0.5 - y;
        a.hypot(b)
    }
    fn clear_of(&self, n: &Node) -> bool {
        (0..2).any(|i| {
            self.high[i] + MARGIN[i] <= n.pos[i] + 0.01
                || n.pos[i] + n.size[i] + MARGIN[i] <= self.low[i] + 0.01
        })
    }
    fn include(mut self, other: Bounds) -> Self {
        for i in 0..2 {
            self.low[i] = self.low[i].min(other.low[i]);
            self.high[i] = self.high[i].max(other.high[i]);
        }
        self
    }
    fn cost(self, aspect: f32) -> f32 {
        let width = self.high[0] - self.low[0];
        let height = self.high[1] - self.low[1];
        // Minimise the longer edge in screen coordinates, breaking ties with
        // the other edge. A square window and an ultrawide screen differ.
        (width / aspect).max(height) + 0.38 * (width / aspect).min(height)
    }
}

impl Studio {
    pub(super) fn drama_position(&self, size: Point, center: Point) -> Point {
        let [w, h] = self.editor.viewport.get();
        let [width, height] = size;
        let ideal = [center[0] - width * 0.5, center[1] - height * 0.5];
        let box_at = Bounds::at(ideal, size);
        if self.board.nodes.values().all(|n| box_at.clear_of(n)) {
            return ideal;
        }
        let mut visible: Vec<Bounds> = self
            .board
            .nodes
            .values()
            .map(|n| Bounds::at(n.pos, n.size))
            .collect();
        visible.sort_by(|a, b| a.distance_to(center).total_cmp(&b.distance_to(center)));
        visible.truncate(MAX_NEIGHBOURS);
        let Some(region) = visible.iter().copied().reduce(Bounds::include) else {
            return ideal;
        };
        let aspect = ((w - self.shell.left(w)) / (h - 140.).max(320.)).clamp(1., 2.25);
        let mut best = None;
        for b in visible {
            // Top/start and centre alignment both matter for differently
            // sized cards; never move other nodes or rewire existing media.
            let row = b.low[1];
            let column = b.low[0];
            let x0 = column - width - MARGIN[0];
            let x1 = b.high[0] + MARGIN[0];
            let y0 = row - height - MARGIN[1];
            let y1 = b.high[1] + MARGIN[1];
            let cy = (b.low[1] + b.high[1] - height) * 0.5;
            let cx = (b.low[0] + b.high[0] - width) * 0.5;
            for point in [
                [x1, row],
                [column, y1],
                [x0, row],
                [column, y0],
                [x1, cy],
                [cx, y1],
                [x0, cy],
                [cx, y0],
            ] {
                let rect = Bounds::at(point, size);
                let score = region.include(rect).cost(aspect) + rect.distance_to(center) * 0.12;
                if best.is_some_and(|(cost, _)| score >= cost) {
                    continue;
                }
                if self.board.nodes.values().all(|n| rect.clear_of(n)) {
                    best = Some((score, point));
                }
            }
        }
        best.map(|(_, p)| p)
            .unwrap_or_else(|| self.session.centered_slot(size, center))
    }

    pub(super) fn drama_title(&self, base: &str, always_number: bool) -> String {
        let names: std::collections::HashSet<_> = self
            .board
            .nodes
            .values()
            .map(|n| n.title.as_str())
            .collect();
        if !always_number && !names.contains(base) {
            return base.into();
        }
        let start = if always_number { 1 } else { 2 };
        for i in start.. {
            let title = format!("{base} {i}");
            if !names.contains(title.as_str()) {
                return title;
            }
        }
        unreachable!()
    }

    pub(in crate::studio::shell) fn add_drama_media(&mut self, kind: Kind) {
        if !self.drama_canvas() {
            self.add_node(kind);
            return;
        }
        let [w, h] = self.editor.viewport.get();
        let center = self
            .board
            .view
            .world([(w + self.shell.left(w)) * 0.5, h * 0.5]);
        let size = self.session.creative_size(kind, None);
        let position = self.drama_position(size, center);
        let (name, _) = match kind {
            Kind::Image => Category::Image,
            Kind::Audio => Category::Audio,
            Kind::Stage3D => Category::Stage3D,
            Kind::Text => Category::Text,
            Kind::Timeline => Category::Timeline,
            Kind::Video => Category::Video,
        }
        .spec();
        let title = self.drama_title(name, kind == Kind::Stage3D);
        let before = self.board.nodes.len();
        self.create_node(kind, position, title);
        if let [id] = self.session.selected.as_slice()
            && self.board.nodes.len() > before
        {
            self.reveal_drama_card(*id, None);
        }
    }

    pub(in crate::studio::shell) fn reveal_drama_card(&mut self, id: Id, paired: Option<Id>) {
        let [w, h] = self.editor.viewport.get();
        if !self.drama_canvas() || w < 320. || h < 320. {
            return;
        }
        let Some(node) = self.board.get(id) else {
            return;
        };
        let top = if node.role() == AssetRole::Script {
            128.
        } else {
            199.
        };
        let bottom: f32 = match (node.role(), node.kind) {
            (AssetRole::Script | AssetRole::Storyboard, _) | (_, Kind::Timeline) => 89.,
            (_, Kind::Text | Kind::Audio) => 232.,
            _ => 321.,
        };
        let top = if h < 700. { f32::min(top, 184.) } else { top };
        let lower_limit = crate::studio::panel::drama_composer_reserve(node.kind) + space::SM;
        let bottom = bottom.min((h - 358.).max(lower_limit));
        let pad = space::XL + space::SM;
        let left = self.shell.left(w) + pad;
        let mut min = node.pos;
        let mut max = [min[0] + node.size[0], min[1] + node.size[1]];
        if let Some(part) = paired.and_then(|v| self.board.get(v)) {
            for i in 0..2 {
                min[i] = min[i].min(part.pos[i]);
                max[i] = max[i].max(part.pos[i] + part.size[i]);
            }
        }
        let width = (w - left - pad).max(180.);
        let height = (h - bottom - top).max(120.);
        let z = self
            .board
            .view
            .zoom
            .clamp(0.46, 1.)
            .min(width / (max[0] - min[0]))
            .min(height / (max[1] - min[1]))
            .max(0.15);
        // If an old link is far outside this camera, keep its destination usable.
        let z = if z < 0.27 {
            0.46_f32
                .min(width / node.size[0])
                .min(height / node.size[1])
                .max(0.15)
        } else {
            z
        };
        if (max[0] - min[0]) * z > width + 1. || (max[1] - min[1]) * z > height + 1. {
            min = node.pos;
            max = [min[0] + node.size[0], min[1] + node.size[1]];
        }
        let offset = [
            left + (width - (min[0] + max[0]) * z) * 0.5,
            top + (height - (min[1] + max[1]) * z) * 0.5,
        ];
        self.edit(Operation::View(Viewport {
            fit: false,
            zoom: Some(z),
            offset: Some(offset),
        }));
    }
}
