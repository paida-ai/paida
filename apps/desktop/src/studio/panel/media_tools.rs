//! The same measured actions drive toolbar placement and hit areas at any canvas zoom.
use super::*;
use paida_ui::controls::{self as kit, Style};
use tone::{font, metrics, radius, space};

#[derive(Clone, Copy)]
enum Item {
    Edit,
    Scene,
    Draft,
    Image(bool),
    Takes(usize),
    Import(Kind, bool),
    Rule,
    Attach,
    Preview,
    Download,
    More,
}

const GAP: f32 = space::XXS / 2.;

pub(super) struct MediaBar {
    id: Id,
    items: Vec<Item>,
}

pub(super) fn more_menu_anchor(x: f32, y: f32, width: f32) -> [f32; 2] {
    [x + width - metrics::HIT, y + metrics::COMMAND + space::XXS]
}

impl MediaBar {
    pub fn for_node(n: &Node, open: bool, pending: usize, recovered: usize) -> Self {
        use Item::*;
        let image = n.image.is_some();
        let have_media = image || n.roll.main().is_some();
        let mut items = Vec::with_capacity(9);
        if image {
            items.extend([Edit, Scene]);
        }
        if n.kind == Kind::Video && (!n.roll.is_empty() || pending > 0 || recovered > 0) {
            items.push(Takes(n.roll.len()));
        }
        if !open {
            items.push(Draft);
        } else if image {
            items.push(Image(pending > 0));
        }
        items.extend([Import(n.kind, image), Rule, Attach]);
        if have_media {
            items.extend([Preview, Download]);
        }
        items.push(More);
        Self { id: n.id, items }
    }

    pub fn width(&self, compact: bool) -> f32 {
        space::XS
            + (self.items.len() - 1) as f32 * GAP
            + self
                .items
                .iter()
                .map(|item| item.width(compact))
                .sum::<f32>()
    }

    pub fn build(&self, compact: bool, x: f32, y: f32) -> El {
        let width = self.width(compact);
        let menu = more_menu_anchor(x, y, width);
        let mut bar = row()
            .key("shot-tools")
            // During import the source controls replace the empty-card row.
            // Old hit targets must not overlap the new buttons for one frame.
            .instant_changes()
            .role("toolbar")
            .label("节点工具")
            .size(width, metrics::COMMAND)
            .items_center()
            .gap(GAP)
            .padding(space::XXS)
            .radius(radius::MENU)
            .fill(c(tone::SURF))
            .border(space::HAIR, c(tone::EDGE_SOFT))
            .elevation(tone::BUTTON_SHADOW)
            .absolute(x, y);
        for &item in &self.items {
            bar = bar.child(item.build(self.id, compact, menu));
        }
        bar
    }
}

impl Item {
    fn width(self, compact: bool) -> f32 {
        use Item::*;
        match self {
            Rule => space::SM,
            _ if compact => metrics::HIT,
            Draft => 100.,
            Takes(count) => 72. + count.to_string().len() as f32 * 8.,
            Scene => 80.,
            Edit | Image(_) | Import(_, false) => 88.,
            _ => metrics::HIT,
        }
    }

    fn run(self, s: &mut Studio, id: Id, menu: [f32; 2], tx: &mut Tx) {
        if s.session.selected.as_slice() != [id] || s.board.get(id).is_none() {
            return;
        }
        match self {
            Self::Edit => s.open_sheet(id, lab::Entry::Edit, true),
            Self::Scene => s.open_sheet(id, lab::Entry::Scene, true),
            Self::Draft => s.inspect_prompt(id, tx),
            Self::Image(cancelling) => {
                // Never turn an action painted as "stop" into a generation request.
                if cancelling == s.session.jobs.generating(id).is_some() {
                    s.canvas_generation_action(id, cancelling);
                }
            }
            Self::Takes(_) => {
                s.sync_text();
                s.start_comparison(id, 0);
            }
            Self::Import(_, _) => s.pick(Some(id), tx),
            Self::Attach => {
                s.show_director(Some(id));
                tx.focus("director-input", false);
            }
            Self::Preview => s.preview_media(id, tx),
            Self::Download => s.export_media(id, tx),
            Self::More => s.show_selection_actions(id, menu),
            Self::Rule => {}
        }
    }

    fn build(self, id: Id, compact: bool, menu: [f32; 2]) -> El {
        let w = self.width(compact);
        let takes_key;
        let takes_label;
        let (key, name, glyph) = match self {
            Self::Edit => ("image-edit", "局部修改", "brush"),
            Self::Scene => ("node-image-scene", "3D 场景", "pano"),
            Self::Draft => ("edit-generation", "编辑提示词", "pencil"),
            Self::Image(false) => ("image-generate", "生成新图", "picture-spark"),
            Self::Image(true) => ("image-generate", "停止生成", "close"),
            Self::Takes(count) => {
                takes_key = format!("video-takes-{id}");
                takes_label = if count == 1 {
                    "重剪对比".to_string()
                } else {
                    format!("候选 ({count})")
                };
                (takes_key.as_str(), takes_label.as_str(), "compare")
            }
            Self::Import(Kind::Video, _) => ("replace", "导入候选", "import"),
            Self::Import(_, true) => ("replace", "替换图片", "swap"),
            Self::Import(_, false) => ("replace", "导入图片", "import"),
            Self::Rule => {
                return el()
                    .size(w, metrics::HIT)
                    .center()
                    .child(el().size(space::HAIR, space::MD).fill(c(tone::OUTLINE)));
            }
            Self::Attach => ("media-mention", "添加到对话", "at"),
            Self::Preview => ("media-preview", "放大预览", "expand"),
            Self::Download => ("download", "导出素材", "download"),
            Self::More => ("media-more", "更多操作", "more"),
        };
        let run = move |s: &mut Studio, tx: &mut Tx| self.run(s, id, menu, tx);
        if w == metrics::HIT {
            return kit::scaled_tool(
                key,
                glyph,
                name,
                [w; 2],
                metrics::TOOL_ICON,
                Style::Plain,
                run,
            );
        }
        row()
            .key(key.to_owned())
            .button_role()
            .label(name.to_owned())
            .size(w, metrics::HIT)
            .center()
            .gap(space::XXS)
            .radius(radius::ELEMENT)
            .cursor(Cursor::Pointer)
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
            .child(paida_ui::glyph::scaled(glyph, font::SECTION, tone::INK))
            .child(label(name.to_owned(), font::BODY, tone::INK).single_line())
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                s.shell.clear_hints();
                tx.instant();
                run(s, tx);
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_bar_width_and_more_menu_anchor_track_shifted_placement() {
        let mut board = Board::default();
        let id = board.add(Kind::Video, [0., 0.], "镜头");
        assert!(board.receive(id, Clip::new(1, "samples/a.mp4".into(), [426, 248], 2.)));
        let node = board.get(id).unwrap();
        let bar = MediaBar::for_node(node, false, 0, 0);
        let full_w = bar.width(false);
        let compact_w = bar.width(true);
        assert!((full_w - 430.).abs() < 0.01, "full_w={full_w}");
        assert!(compact_w < full_w);

        let shifted = more_menu_anchor(532.42, 354.2, full_w);
        assert!((shifted[0] - (532.42 + full_w - metrics::HIT)).abs() < 0.01);
        assert!((shifted[1] - (354.2 + metrics::COMMAND + space::XXS)).abs() < 0.01);

        let compact_anchor = more_menu_anchor(210., 306.5, compact_w);
        assert!(compact_anchor[0] >= 210. && compact_anchor[0] <= 210. + compact_w);
        assert!((compact_anchor[1] - (306.5 + metrics::COMMAND + space::XXS)).abs() < 0.01);
    }
}
