//! The same actions are available on the production canvas and the media probe.
use super::*;
pub(super) use paida_ui::glyph::icon as glyph;
use paida_ui::{
    appearance::Elevation,
    controls::{self as kit, Style},
    paint::mark,
    tokens::{font, metrics, radius, space},
};
use rune::{col, row};

pub(super) fn shell() -> El {
    el().fill(c(tone::SURF))
        .border(space::HAIR, c(tone::EDGE))
        .radius(radius::TILE)
        .elevation(tone::BUTTON_SHADOW)
}

pub(super) fn icon(
    key: &str,
    name: &str,
    tip: &str,
    selected: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    kit::tool(
        key,
        name,
        tip,
        34.,
        34.,
        if selected {
            Style::Selected
        } else {
            Style::Plain
        },
        act,
    )
}

impl Studio {
    pub(super) fn add_node(&mut self, kind: Kind) {
        let [w, h] = self.editor.viewport.get();
        let p = self
            .session
            .board
            .view
            .world([(w + self.shell.left(w)) * 0.5, h / 2.]);
        let (position, title) = self.session.centered_placement(
            kind,
            p,
            match kind {
                Kind::Image => "参考图",
                Kind::Text => "灵感",
                Kind::Video => "视频",
            },
        );
        self.create_node(kind, position, title);
    }
    pub(super) fn create_node(
        &mut self,
        kind: Kind,
        position: crate::canvas::Point,
        title: String,
    ) {
        use paida_service::operations::{Create, Type};
        let kind = match kind {
            Kind::Image => Type::Image,
            Kind::Text => Type::Text,
            Kind::Video => Type::Video,
        };
        self.edit(paida_service::Operation::Create(Create {
            kind,
            position,
            title: Some(title),
            prompt: None,
            inputs: vec![],
        }));
    }
    pub(super) fn zoom(&mut self, factor: f32) {
        let [w, h] = self.editor.viewport.get();
        self.session.board.view.zoom_at([w * 0.5, h * 0.5], factor);
        self.release_outside_view();
        self.session.changed();
    }
    pub(super) fn update_viewport(&mut self) {
        let [w, h] = self.editor.viewport.get();
        let frame = if self.shell.enabled {
            let side = self.shell.left(w) + metrics::CANVAS_TOOLS + space::XXL + space::XS;
            let editing = self.session.selected.len() == 1;
            let top = if editing { 186. } else { 140. };
            let bottom = if editing && h >= 680. {
                192.
            } else if editing {
                144.
            } else {
                72.
            };
            crate::canvas::Frame {
                origin: [side, top],
                size: [(w - side - 40.).max(1.), (h - top - bottom).max(1.)],
            }
        } else {
            crate::canvas::Frame {
                origin: [126., 86.],
                size: [w - 220., h - 266.],
            }
        };
        self.session.viewport = frame;
    }
    pub(super) fn fit(&mut self) {
        self.edit(paida_service::Operation::View(
            paida_service::operations::Viewport {
                fit: true,
                offset: None,
                zoom: None,
            },
        ));
    }
}

const ACTIONS: [(&str, &str, &str); 8] = [
    ("add-text", "text", "文本"),
    ("add-image", "image", "图片"),
    ("add-video", "video", "视频"),
    ("open-templates", "template", "工作流模板"),
    ("import", "import", "导入素材"),
    ("select", "pointer", "框选"),
    ("hand", "hand", "平移"),
    ("delete", "trash", "删除选中节点"),
];

fn rail(s: &Studio, left: f32, h: f32, mut page: El) -> El {
    let start = if s.shell.enabled {
        metrics::TITLE_BAR
    } else {
        0.
    };
    let side = if h < 650. { 32. } else { 40. };
    let rh = side * ACTIONS.len() as f32 + 40.;
    let y = start + (h - start - rh - if h < 650. { 38. } else { 0. }) * 0.5;
    let reveal = s.shell.palette.at();
    let mut labels = if reveal > 0.001 {
        paida_ui::palette([left + space::SM, y, metrics::CANVAS_TOOLS, rh], reveal)
    } else {
        el()
    };
    let mut tools = col()
        .key("canvas-tools")
        .size(metrics::CANVAS_TOOLS, rh)
        .items_center()
        .gap(2.)
        .padding(space::XXS)
        .radius(radius::MENU)
        .border(space::HAIR, c(tone::EDGE_SOFT))
        .fill(c(tone::SURF))
        .elevation(tone::BUTTON_SHADOW)
        .absolute(left + space::SM, y);
    if s.shell.enabled {
        tools = tools.on_hover_change(|s: &mut Studio, over, tx| {
            if over {
                if s.shell.tool.is_none() {
                    s.shell.tool = Some(0);
                }
            } else {
                s.shell.tool = None;
            }
            tx.instant();
        });
    }
    for (i, (key, drawing, name)) in ACTIONS.into_iter().enumerate() {
        if i == 3 || i == 5 {
            tools = tools.child(
                el().size(22., 6.)
                    .center()
                    .child(el().size(22., 1.).fill(c(tone::EDGE))),
            );
        }
        let disabled = i == 7 && s.session.selected.is_empty();
        let active = i == 5 && s.editor.select_tool || i == 6 && !s.editor.select_tool;
        let style = if disabled {
            Style::Disabled
        } else if active {
            Style::Selected
        } else {
            Style::Plain
        };
        let item = kit::tool(
            key,
            drawing,
            name,
            side,
            side,
            style,
            move |s: &mut Studio, tx| match i {
                0 => s.add_node(Kind::Text),
                1 => s.add_node(Kind::Image),
                2 => s.add_node(Kind::Video),
                3 => s.open_templates(),
                4 => s.pick(None, tx),
                5 => s.editor.select_tool = true,
                6 => s.editor.select_tool = false,
                _ => s.delete_selection(),
            },
        );
        let item = if s.shell.enabled {
            item.on_hover_change(move |s: &mut Studio, over, tx| {
                if over {
                    s.shell.tool = Some(i);
                    tx.instant();
                }
            })
        } else {
            item
        };
        if reveal > 0.001 {
            let tint = if disabled {
                tone::DISABLED
            } else if s.shell.tool == Some(i) {
                tone::INK
            } else {
                tone::MUTED
            };
            let skip = if i >= 5 {
                16.
            } else if i >= 3 {
                8.
            } else {
                0.
            };
            let top = 19. + i as f32 * (side + 2.) + skip + (side - 17.) / 2.;
            labels = labels.child(
                label(name, font::CAPTION, tint)
                    .key(format!("palette-label-{i}"))
                    .absolute(21. - 6. * (1. - reveal), top),
            );
        }
        tools = tools.child(item);
    }
    if reveal > 0.001 {
        page = page.child(labels);
    }
    page.child(tools)
}

/// The prompt and view controls share the same exclusion area, including
/// during drawer transitions. Coordinates are in logical window points.
pub(super) fn view_controls_rect(left: f32, w: f32, h: f32) -> [f32; 4] {
    let [width, height] = if w - left < metrics::VIEW_CONTROLS_BREAKPOINT {
        metrics::VIEW_CONTROLS_COMPACT
    } else {
        metrics::VIEW_CONTROLS
    };
    [left + space::SM, h - height - 14., width, height]
}

fn zoom_bar(s: &Studio, left: f32, w: f32, h: f32) -> El {
    let history = |key, name, allowed: bool, redo| {
        kit::tool(
            key,
            key,
            name,
            30.,
            30.,
            if allowed {
                Style::Plain
            } else {
                Style::Disabled
            },
            move |s: &mut Studio, _| if redo { s.redo() } else { s.undo() },
        )
    };
    let [x, y, width, height] = view_controls_rect(left, w, h);
    let undo = history("undo", "撤销", s.can_undo(), false);
    let redo = history("redo", "重做", s.can_redo(), true);
    let zoom = row()
        .gap(2.)
        .items_center()
        .child(kit::tool(
            "zoom-out",
            "minus",
            "缩小",
            30.,
            30.,
            Style::Plain,
            |s: &mut Studio, _| s.zoom(1. / 1.18),
        ))
        .child(
            kit::action(
                "zoom-reset",
                "恢复 100%",
                50.,
                30.,
                |s: &mut Studio, _| s.zoom(1. / s.session.board.view.zoom),
            )
            .center()
            .radius(radius::ELEMENT)
            .hover(c(tone::TOOL.hover))
            .child(label(
                format!("{}%", (s.board.view.zoom * 100.).round()),
                font::CAPTION,
                tone::LESS,
            )),
        )
        .child(kit::tool(
            "zoom-in",
            "add",
            "放大",
            30.,
            30.,
            Style::Plain,
            |s: &mut Studio, _| s.zoom(1.18),
        ));
    let fit = kit::tool(
        "fit",
        "fit",
        "适应全部 · F / ⇧1",
        30.,
        30.,
        Style::Plain,
        |s: &mut Studio, _| s.fit(),
    );
    let tools = if w - left < metrics::VIEW_CONTROLS_BREAKPOINT {
        let actions = row().gap(12.).child(undo).child(redo).child(fit);
        col().gap(2.).child(actions).child(zoom)
    } else {
        row()
            .items_center()
            .gap(2.)
            .child(undo)
            .child(redo)
            .child(el().size(1., 14.).fill(c(tone::EDGE)))
            .child(zoom)
            .child(fit)
    };
    tools
        .key("view-controls")
        .size(width, height)
        .padding(space::XXS)
        .fill(c(tone::CANVAS_GLASS).alpha(0.94))
        .border(1., c(tone::EDGE_SOFT))
        .radius(radius::CONTROL)
        .absolute(x, y)
}

pub(super) fn chrome(s: &Studio, w: f32, h: f32, root: El) -> El {
    let y = if s.shell.enabled {
        metrics::TITLE_BAR + space::SM
    } else {
        18.
    };
    let name = if s.session.storage.project.is_some() {
        s.project_title()
    } else {
        "雨夜来电".into()
    };
    let tw = (w - 640.).clamp(100., 242.);
    let header = row()
        .items_center()
        .gap(space::XS)
        .absolute(space::LG, y)
        .h(metrics::ROW)
        .radius(radius::CONTROL)
        .fill(c(tone::CANVAS_GLASS).alpha(0.95))
        .hit()
        .child(mark(24.))
        .child(if s.shell.enabled {
            s.canvas_heading(tw)
        } else {
            kit::action(
                "project-actions",
                "打开项目",
                tw,
                metrics::ROW,
                |s: &mut Studio, tx| s.choose_folder(tx),
            )
            .child(
                label(name, font::BODY, tone::INK)
                    .absolute(7., 8.)
                    .max_w(tw - 18.)
                    .single_line()
                    .truncate_fade(),
            )
            .child(glyph("drop", 15., tone::LESS).absolute(tw - 16., 10.))
        })
        .child(el().size(1., 14.).fill(c(tone::EDGE)))
        .child(kit::tool(
            "open-project",
            "folder",
            "打开项目文件夹",
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            |s: &mut Studio, tx| s.choose_folder(tx),
        ));
    let left = s.shell.left(w);
    let mut page = rail(s, left, h, root).child(zoom_bar(s, left, w, h));
    if left <= 0. {
        if s.shell.enabled {
            let open = kit::action(
                "open-assets",
                "资产管理",
                105.,
                metrics::HIT,
                |s: &mut Studio, _| s.shell.open_assets(),
            )
            .radius(radius::ELEMENT)
            .hover_fill(c(tone::ROW.hover))
            .press_fill(c(tone::ROW.pressed))
            .child(glyph("list", 17., tone::INK).absolute(9., 7.5))
            .child(label("资产管理", font::BODY, tone::INK).absolute(31., 6.));
            page = page.child(header.child(open));
        } else {
            page = page.child(header)
        }
    }
    if s.shell.enabled {
        page = page.child(
            kit::tool(
                "preferences",
                "settings",
                "设置",
                metrics::ROW,
                metrics::ROW,
                Style::Plain,
                |s: &mut Studio, _| s.shell.preferences = true,
            )
            .fill(c(tone::CANVAS_GLASS))
            .absolute(w - 50., y),
        );
    }
    page
}
