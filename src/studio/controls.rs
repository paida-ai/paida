//! Small, accessible controls shared by floating canvas and video tools.
use super::surface::MINT;
use super::*;
use rune::{LineCap, Shape, canvas, col, row};

pub(super) fn glyph(name: &str, size: f32, colour: u32) -> El {
    let d = match name {
        "pano" => "M2 6Q12 10 22 6V18Q12 14 2 18ZM8 8Q6 12 8 16M16 8Q18 12 16 16M2 12H22",
        "camera" => "M3 7H7L9 4H15L17 7H21V20H3ZM12 9A4 4 0 1 0 12.01 9",
        "grid" => "M3 3H21V21H3ZM9 3V21M15 3V21M3 9H21M3 15H21",
        "brush" => {
            "M8 14L17 3Q19 1 21 3Q23 5 21 7L10 16M10 16Q10 21 3 21L2 21Q4 19 4 16Q5 12 8 14Z"
        }
        "erase" => "M3 14L13 4Q14 3 16 5L21 10L11 20H8L3 15ZM7 10L15 18M11 20H22",
        "hand" => {
            "M6 12V6Q6 3 9 5V3Q10 1 12 3V5Q14 2 15 5V7Q18 4 18 8V14Q18 20 15 21H9Q6 19 4 15L2 12Q2 9 5 11L6 12ZM9 5V11M12 4V10M15 5V11"
        }
        "pointer" => "M5 3L20 13L13 14L10 21Z",
        "move" => "M12 3V21M3 12H21M8 7L12 3L16 7M8 17L12 21L16 17M7 8L3 12L7 16M17 8L21 12L17 16",
        "text" => "M4 7V4H20V7M12 4V20M8 20H16",
        "image" => {
            "M5 4H19Q21 4 21 6V18Q21 20 19 20H5Q3 20 3 18V6Q3 4 5 4ZM3 16L9 10L18 20M14 15L17 12L21 16M16 7H17V8H16Z"
        }
        "video" => "M4 5H20Q21 5 21 6V18Q21 19 20 19H4Q3 19 3 18V6Q3 5 4 5ZM10 9L15 12L10 15Z",
        "folder" => "M3 7V5Q3 4 5 4H9L12 7H19Q21 7 21 9V18Q21 20 19 20H5Q3 20 3 18ZM3 10H21",
        "import" => "M3 15V19Q3 21 5 21H19Q21 21 21 19V15M12 16V3M7 8L12 3L17 8",
        "export" => "M3 15V19Q3 21 5 21H19Q21 21 21 19V15M12 3V16M7 11L12 16L17 11",
        "close" => "M5 5L19 19M19 5L5 19",
        "plus" => "M4 12H20M12 4V20",
        "minus" => "M4 12H20",
        "fit" => "M4 9V4H9M15 4H20V9M20 15V20H15M9 20H4V15M8 9H16V15H8Z",
        "undo" => "M9 4L4 9L9 14M5 9H13Q19 9 19 15Q19 20 12 20H10",
        "redo" => "M15 4L20 9L15 14M19 9H11Q5 9 5 15Q5 20 12 20H14",
        "left" => "M15 5L8 12L15 19",
        "right" => "M9 5L16 12L9 19",
        "down" => "M5 9L12 16L19 9",
        "send" => "M12 20V4M5 11L12 4L19 11",
        "expand" => "M14 4H20V10M20 4L14 10M4 14V20H10M4 20L10 14",
        "collapse" => "M20 4L14 10H20M14 4V10M4 20L10 14H4M10 14V20",
        "speaker" => "M3 9H7L12 5V19L7 15H3ZM16 8Q20 12 16 16M19 5Q25 12 19 19",
        "mute" => "M3 9H7L12 5V19L7 15H3ZM16 9L22 15M22 9L16 15",
        "pause" => "M8 5V19M16 5V19",
        "play" => "M7 4L20 12L7 20Z",
        "star" => {
            "M11 3C10 10 9 11 2 12C9 13 10 14 11 21C12 14 13 13 20 12C13 11 12 10 11 3ZM18 3V7M16 5H20"
        }
        "copy" => {
            "M10 7H19Q21 7 21 9V19Q21 21 19 21H10Q8 21 8 19V9Q8 7 10 7ZM16 4Q16 3 14 3H5Q3 3 3 5V14Q3 16 5 16"
        }
        "trash" => "M4 7H20M9 4H15M6 7L7 20H17L18 7M10 10V17M14 10V17",
        "check" => "M4 12L10 18L20 6",
        "compare" => "M10 5H3V19H10ZM14 5H21V19H14Z",
        "link" => "M9 15L15 9M7 11L5 13C0 18 6 24 11 19L14 16M10 8L13 5C18 0 24 6 19 11L17 13",
        "at" => {
            "M15 10Q12 6 9 10Q7 14 10 15Q13 16 15 12V8V14Q16 17 19 14Q23 6 15 4Q4 0 3 12Q3 22 16 20"
        }
        "help" => {
            "M12 3A9 9 0 1 0 12.01 3M9.5 9C10 5.8 16 6.5 15 10Q14.9 11 13 12Q12 13 12 14M12 17V17.2"
        }
        _ => "M6 12H6.1M12 12H12.1M18 12H18.1",
    };
    let shape = if name == "play" {
        Shape::new().fill_svg(d, c(colour))
    } else {
        Shape::new().stroke_svg(
            d,
            if name == "pause" { 3.4 } else { 1.72 },
            LineCap::Round,
            c(colour),
        )
    };
    canvas(shape.view_box(24., 24.)).size(size, size)
}
pub(super) fn shell() -> El {
    el().fill(c(0x202225))
        .border(1., c(0x383b3f))
        .radius(14.)
        .shadow(4., 18., Color::BLACK.alpha(0.25))
}
pub(super) fn icon(
    key: &str,
    name: &str,
    tip: &str,
    selected: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(tip.to_owned())
        .size(34., 34.)
        .radius(9.)
        .center()
        .cursor(Cursor::Pointer)
        .hover(c(0x393d42))
        .fill(if selected {
            c(0x324b46)
        } else {
            Color::BLACK.alpha(0.)
        })
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            tx.instant();
            act(s, tx);
        })
        .child(glyph(name, 18., if selected { MINT } else { 0xe3e7eb }))
}
impl Studio {
    pub(super) fn add_node(&mut self, kind: Kind) {
        let [w, h] = self.editor.viewport.get();
        let p = self.session.board.view.world([w / 2., h / 2.]);
        let name = match kind {
            Kind::Image => "参考图",
            Kind::Text => "灵感",
            Kind::Video => "视频",
        };
        if let Ok(id) = self.session.create_centered(kind, p, name) {
            self.session.selected = vec![id];
        }
        self.sync_text();
    }
    pub(super) fn zoom(&mut self, factor: f32) {
        let [w, h] = self.editor.viewport.get();
        self.session.board.view.zoom_at([w * 0.5, h * 0.5], factor);
        self.release_outside_view();
        self.session.changed();
    }
    pub(super) fn fit(&mut self) {
        self.session.board.fit(self.editor.viewport.get());
        self.release_outside_view();
        self.session.changed();
    }
}

pub(super) fn chrome(s: &Studio, w: f32, h: f32, mut root: El) -> El {
    let header = row()
        .items_center()
        .gap(10.)
        .absolute(20., 16.)
        .h(44.)
        .px(12.)
        .radius(14.)
        .fill(Color::srgba(0x191c20f8))
        .border(1., c(0x31353c))
        .hit()
        .child(
            el().size(28., 28.)
                .fill(c(MINT))
                .radius(9.)
                .center()
                .child(glyph("play", 18., 0x122b24)),
        )
        .child(label("拍嗒", 18., 0xf3f6f6))
        .child(el().size(1., 16.).fill(c(0x34373c)))
        .child(
            label(
                if s.session.storage.project.is_some() {
                    s.root
                        .file_name()
                        .and_then(|v| v.to_str())
                        .unwrap_or("本机项目")
                } else {
                    "雨夜来电"
                },
                14.,
                0xe4e7e8,
            )
            .w(93.)
            .truncate(),
        )
        .child(label("/", 13., 0x62676e))
        .child(icon(
            "open-project",
            "folder",
            "打开项目文件夹",
            false,
            |s, tx| s.choose_folder(tx),
        ));
    root = root.child(header);
    let tools = col()
        .padding(6.)
        .gap(5.)
        .items_center()
        .radius(15.)
        .border(1., c(0x35383d))
        .fill(c(0x1e2023))
        .shadow(5., 18., Color::BLACK.alpha(0.18))
        .child(icon(
            "select",
            "pointer",
            "框选 · V",
            s.editor.select_tool,
            |s, _| s.editor.select_tool = true,
        ))
        .child(icon(
            "hand",
            "move",
            "平移 · H",
            !s.editor.select_tool,
            |s, _| s.editor.select_tool = false,
        ))
        .child(el().size(22., 1.).fill(c(0x414348)))
        .child(icon(
            "add-text",
            "text",
            "添加文字 · T",
            false,
            |s, _| s.add_node(Kind::Text),
        ))
        .child(icon(
            "add-image",
            "image",
            "添加图片节点 · I",
            false,
            |s, _| s.add_node(Kind::Image),
        ))
        .child(icon(
            "add-video",
            "video",
            "添加视频节点 · N",
            false,
            |s, _| s.add_node(Kind::Video),
        ))
        .child(el().size(22., 1.).fill(c(0x414348)))
        .child(icon(
            "import",
            "import",
            "导入图片或视频",
            false,
            |s, tx| s.pick(None, tx),
        ))
        .child(icon(
            "delete",
            "trash",
            "删除选中节点",
            false,
            |s, _| s.delete_selection(),
        ));
    root = root.child(tools.absolute(20., h / 2. - 130.));
    let zoom = row()
        .padding(5.)
        .items_center()
        .gap(3.)
        .fill(c(0x1a1c1f))
        .border(1., c(0x34363b))
        .radius(13.)
        .child(icon("undo", "undo", "撤销", false, |s, _| s.undo()))
        .child(icon("redo", "redo", "重做", false, |s, _| s.redo()))
        .child(el().size(1., 16.).fill(c(0x383c42)))
        .child(icon("zoom-out", "minus", "缩小", false, |s, _| {
            s.zoom(1. / 1.18)
        }))
        .child(
            el().size(52., 34.)
                .center()
                .radius(8.)
                .hover(c(0x33363a))
                .cursor(Cursor::Pointer)
                .role("button")
                .label("恢复 100%")
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    tx.instant();
                    s.zoom(1. / s.session.board.view.zoom);
                })
                .child(label(
                    format!("{}%", (s.session.board.view.zoom * 100.).round()),
                    13.,
                    0xe2e4eb,
                )),
        )
        .child(icon("zoom-in", "plus", "放大", false, |s, _| {
            s.zoom(1.18)
        }))
        .child(icon("fit", "fit", "适应全部 · F", false, |s, _| {
            s.fit()
        }));
    root = root.child(zoom.absolute(22., h - 65.));
    root.child(
        row()
            .absolute(w - 141., 22.)
            .px(12.)
            .radius(16.)
            .fill(Color::srgba(0x191c20f8))
            .border(1., c(0x32373a))
            .items_center()
            .gap(9.)
            .h(31.)
            .child(el().size(6., 6.).radius(3.).fill(c(MINT)))
            .child(label(
                format!("{} 个节点", s.session.board.nodes.len()),
                13.,
                0xaeb4bc,
            )),
    )
}
