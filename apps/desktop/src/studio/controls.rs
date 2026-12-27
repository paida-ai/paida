//! The same actions are available on the production canvas and the media probe.
use super::*;
pub(super) mod view;
pub(super) use paida_ui::glyph::icon as glyph;
use paida_ui::{
    appearance::Elevation,
    controls::{self as kit, Style},
    paint::{icon_label, mark},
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
    /// Keep live corner motion local. Commit one atomic geometry change on release.
    pub(super) fn commit_node_resize(
        &mut self,
        node_id: crate::canvas::Id,
        position: crate::canvas::Point,
        size: crate::canvas::Point,
    ) -> bool {
        let ok = self.edit(paida_service::Operation::Resize(
            paida_service::operations::Resize {
                node_id,
                position: Some(position),
                size,
            },
        ));
        if ok {
            self.session.save_soon();
        }
        ok
    }
    pub(super) fn add_node(&mut self, kind: Kind) {
        let [w, h] = self.editor.viewport.get();
        // On the first blank writing card, leave room for the two fixed-size
        // toolbars on small windows. Never refit an existing composition.
        if self.shell.enabled && self.board.nodes.is_empty() && kind == Kind::Text {
            let height = kind.blank_size()[1];
            let limit = ((h - 328.) / height).max(0.4);
            if self.board.view.zoom > limit && self.board.view == crate::canvas::Viewport::default()
            {
                self.zoom(limit);
            }
        }
        let p = self
            .session
            .board
            .view
            .world([(w + self.shell.left(w)) * 0.5, h / 2.]);
        let (position, title) = self.session.blank_placement(
            kind,
            p,
            match kind {
                Kind::Image => "参考图",
                Kind::Text => "文本",
                Kind::Video => "视频",
                Kind::Audio => "音频",
                Kind::Stage3D => "3D 导演台",
                Kind::Timeline => "多轨剪辑器",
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
        self.create_node_with_input(kind, position, title, None);
    }
    pub(super) fn create_node_with_input(
        &mut self,
        kind: Kind,
        position: crate::canvas::Point,
        title: String,
        source: Option<crate::canvas::Id>,
    ) {
        use paida_service::operations::{Create, Type};
        let kind = match kind {
            Kind::Image => Type::Image,
            Kind::Text => Type::Text,
            Kind::Video => Type::Video,
            Kind::Audio => Type::Audio,
            Kind::Stage3D => Type::Stage3d,
            Kind::Timeline => Type::Timeline,
        };
        self.edit(paida_service::Operation::Create(Create {
            square_text: matches!(kind, Type::Text),
            asset_role: None,
            kind,
            position,
            title: Some(title),
            prompt: None,
            inputs: source.into_iter().collect(),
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

const MEDIA_ACTIONS: &[(&str, &str, &str)] = &[
    ("add-text", "text", "文本"),
    ("add-image", "image", "图片"),
    ("add-video", "video", "视频"),
    ("add-audio", "wave", "音频"),
    ("add-stage3d", "stage3d", "3D 导演台"),
    ("open-templates", "template", "工作流模板"),
    ("import", "import", "导入素材"),
    ("select", "pointer", "框选"),
    ("hand", "hand", "平移"),
    ("delete", "trash", "删除选中节点"),
];

const STUDIO_ACTIONS: &[(&str, &str, &str)] = &[
    ("add-text", "text", "文本"),
    ("add-image", "image", "图片"),
    ("add-video", "video", "视频"),
    ("add-audio", "wave", "音频"),
    ("add-stage3d", "stage3d", "3D 导演台"),
    ("add-sound", "microphone", "对白与声音"),
    ("timeline", "filmstrip", "时间线"),
    ("subject", "person", "主体"),
    ("image-scene", "cube", "图片转场景"),
    ("more-tools", "toolkit", "更多"),
    ("open-templates", "template", "工作流模板"),
    ("tool-library", "folder", "资产库"),
    ("import", "import", "上传"),
];

fn toggle_tool(key: &str, s: &mut Studio, tx: &mut Tx) {
    use super::shell::{
        Stage,
        hub::{Dialog, Tool},
    };
    match key {
        "add-text" => s.add_node(Kind::Text),
        "add-image" => s.add_node(Kind::Image),
        "add-video" => s.add_node(Kind::Video),
        "add-audio" => s.add_node(Kind::Audio),
        "add-stage3d" => s.add_node(Kind::Stage3D),
        "add-sound" => s.choose_tool(Tool::Sound, tx),
        "timeline" => s.enter_stage(Stage::Edit),
        "subject" => s.show_dialog(Dialog::Subject),
        "image-scene" => s.choose_tool(Tool::Scene, tx),
        "more-tools" => s.show_dialog(Dialog::More),
        "tool-library" => {
            if s.shell.shelf.open {
                s.close_assets();
            } else {
                s.shell.open_assets();
            }
        }
        "open-templates" => s.open_templates(),
        "import" => s.pick(None, tx),
        "select" => s.editor.select_tool = true,
        "hand" => s.editor.select_tool = false,
        "delete" => s.delete_selection(),
        _ => unreachable!("unknown canvas action"),
    }
}
fn tool_style(s: &Studio, key: &str) -> Style {
    match key {
        "delete" if s.session.selected.is_empty() => Style::Disabled,
        "select" if s.editor.select_tool => Style::Selected,
        "hand" if !s.editor.select_tool => Style::Selected,
        "tool-library" if s.shell.shelf.open => Style::Selected,
        _ => Style::Plain,
    }
}
fn rail(s: &Studio, left: f32, h: f32, mut page: El) -> El {
    let start = if s.shell.enabled {
        metrics::TITLE_BAR
    } else {
        0.
    };
    let full = s.shell.enabled;
    let actions = if full { STUDIO_ACTIONS } else { MEDIA_ACTIONS };
    let count = actions.len() as f32;
    let spacing = space::HAIR * 2.;
    let separator = if full { space::MD } else { space::XS };
    let chrome = space::XXS * 2. + spacing * (count - 1.)
        + separator * if full { 1. } else { 2. };
    let (side, rh, y) = if full {
        let top = start + 58.;
        let bottom = h - metrics::VIEW_CONTROLS[1] - 2. * space::SM;
        let side = ((bottom - top - chrome) / count)
            .clamp(space::XL, metrics::CANVAS_TOOLS - 2. * space::XXS);
        let rh = count * side + chrome;
        (side, rh, top + ((bottom - top - rh) / 2.).max(0.))
    } else {
        let side = if h < 650. { 32. } else { 40. };
        let rh = side * count + chrome;
        (side, rh, (h - rh - if h < 650. { 38. } else { 0. }) * 0.5)
    };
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
        .gap(spacing)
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
    let mut gap = 0.;
    for (i, &(key, drawing, name)) in actions.iter().enumerate() {
        if (full && key == "more-tools")
            || (!full && matches!(key, "open-templates" | "select"))
        {
            let skip = separator - spacing;
            gap += separator;
            tools = tools.child(
                el().size(22., skip)
                    .center()
                    .child(el().size(22., 1.).fill(c(tone::EDGE))),
            );
        }
        let style = tool_style(s, key);
        let disabled = matches!(style, Style::Disabled);
        let mut item = kit::tool(
            key,
            drawing,
            name,
            side,
            side,
            style,
            move |s: &mut Studio, tx| toggle_tool(key, s, tx),
        );
        if matches!(key, "subject" | "more-tools") {
            item = item
                .child(glyph("arrowtip", 8., tone::MUTED).absolute(side - 7., (side - 8.) / 2.));
        }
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
            let top = 19. + i as f32 * (side + spacing) + gap + (side - 17.) / 2.;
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
pub(super) fn view_controls_rect(left: f32, h: f32) -> [f32; 4] {
    let [width, height] = metrics::VIEW_CONTROLS;
    [left + space::SM, h - height - space::SM, width, height]
}

fn zoom_bar(s: &Studio, left: f32, w: f32, h: f32) -> El {
    if s.shell.enabled {
        return view::bar(s, left, w, h);
    }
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
    let [x, _, _, _] = view_controls_rect(left, h);
    let undo = history("undo", "撤销", s.can_undo(), false);
    let redo = history("redo", "重做", s.can_redo(), true);
    let zoom = row()
        .key("zoom-actions")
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
    let compact = w - left < 780.;
    let tools = if compact {
        let actions = row()
            .key("history-actions")
            .gap(12.)
            .child(undo)
            .child(redo)
            .child(fit);
        col().gap(2.).items_center().child(actions).child(zoom)
    } else {
        row()
            .items_center()
            .gap(2.)
            .child(
                el().key("history-divider")
                    .size(1., 14.)
                    .fill(c(tone::EDGE)),
            )
            .child(undo)
            .child(redo)
            .child(el().key("zoom-divider").size(1., 14.).fill(c(tone::EDGE)))
            .child(zoom)
            .child(fit)
    };
    let (width, height) = if compact { (122., 72.) } else { (226., 38.) };
    let y = h - height - 14.;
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
    if s.shell.work.stage == super::shell::Stage::Assets {
        return root;
    }
    let y = if s.shell.enabled {
        metrics::TITLE_BAR + space::SM
    } else {
        18.
    };
    let left = s.shell.left(w);
    let root = if s.shell.enabled {
        root.child(
            el().key("canvas-header-shade")
                .absolute(0., metrics::TITLE_BAR)
                .size(w, metrics::STUDIO_HEAD)
                .gradient(c(tone::CANVAS), c(tone::CANVAS).alpha(0.04)),
        )
    } else {
        root
    };
    let mut page = rail(s, left, h, root).child(zoom_bar(s, left, w, h));
    if left <= 0. {
        page = page.child(heading(s, w).absolute(space::LG, y));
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

fn heading(s: &Studio, w: f32) -> El {
    let name = if s.session.storage.project.is_some() {
        s.project_title()
    } else {
        "雨夜来电".into()
    };
    let compact = s.shell.enabled && w < metrics::CANVAS_HEADER_COMPACT;
    let room = if !s.shell.enabled {
        w - 421.
    } else if compact {
        w - metrics::CANVAS_ACTIONS_COMPACT - space::SM
    } else {
        w - metrics::TASKS_RIGHT - metrics::TASKS_MAX_WIDTH - space::SM
    };
    let title_w = (room - 246.).clamp(44., 242.);
    let mut header = row()
        .key("canvas-heading")
        .items_center()
        .gap(space::XS)
        .h(metrics::ROW)
        .radius(radius::CONTROL)
        .fill(c(tone::CANVAS_GLASS).alpha(0.95))
        .hit()
        .child(mark(space::XL));
    if !s.shell.enabled {
        return header
            .child(
                kit::action(
                    "project-actions",
                    "打开项目",
                    title_w,
                    metrics::ROW,
                    |s: &mut Studio, tx| s.choose_folder(tx),
                )
                .child(
                    row()
                        .size(title_w, metrics::ROW)
                        .items_center()
                        .gap(space::XS)
                        .child(
                            label(name, font::BODY, tone::INK)
                                .single_line()
                                .max_w(title_w - space::XL)
                                .truncate_fade(),
                        )
                        .child(glyph("drop", font::LEAD, tone::LESS)),
                ),
            )
            .child(open_folder(None));
    }
    let asset_width = 96.;
    let assets = kit::action(
        "open-assets",
        "资产管理",
        asset_width,
        metrics::ROW,
        |s: &mut Studio, _| s.shell.open_assets(),
    )
    .radius(radius::ELEMENT)
    .hover_fill(c(tone::ROW.hover))
    .press_fill(c(tone::ROW.pressed))
    .child(icon_label(
        "list",
        "资产管理",
        metrics::LABEL_ICON,
        font::BODY,
        tone::INK,
        asset_width,
        metrics::ROW,
    ));
    let divider = || el().size(space::HAIR, space::XS).fill(c(tone::EDGE));
    header = header
        .child(s.canvas_heading(title_w))
        .child(divider())
        .child(assets);
    // Keep the button targets intact at small sizes. Metadata yields before
    // the project title and asset manager need to compete with the right rail.
    let (state, ink) = if s.session.storage.error.is_some() {
        ("保存失败", tone::DANGER)
    } else if s.session.storage.project.is_none() {
        ("未保存", tone::MUTED)
    } else if s.session.is_saving() {
        ("保存中", tone::MUTED)
    } else {
        ("已保存", tone::MUTED)
    };
    let count = format!("节点 {}", s.session.board.nodes.len());
    let title_width = s.canvas_title_width(&name, title_w);
    let status_width = 80.
        + 6.5 * (count.chars().count() - 4) as f32
        + if state.chars().count() > 3 {
            font::DETAIL
        } else {
            0.
        };
    let occupied =
        space::LG + space::XL + title_width + 26. + space::HAIR + asset_width + 6. * space::XS;
    let free = room - occupied - status_width;
    if free < metrics::HIT {
        return header.child(open_folder(None));
    }
    let status = row()
        .key("canvas-status")
        .role("status")
        .label(format!("{count}，{state}"))
        .size(status_width, metrics::ROW)
        .items_center()
        .gap(space::XS)
        .child(label(count, font::DETAIL, tone::MUTED).single_line())
        .child(divider())
        .child(label(state, font::DETAIL, ink).single_line());
    let folder = (free >= 72.).then(|| {
        let width = (paida_ui::tabs::measure(&name) + space::LG).clamp(72., free.min(208.));
        (name, width)
    });
    header.child(status).child(open_folder(folder))
}

fn open_folder(folder: Option<(String, f32)>) -> El {
    let key = "open-project";
    let title = "打开项目文件夹";
    let Some((name, width)) = folder else {
        return kit::tool(
            key,
            "folder",
            title,
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            |s: &mut Studio, tx| s.choose_folder(tx),
        );
    };
    let btn = kit::action(key, title, width, metrics::ROW, |s: &mut Studio, tx| {
        s.choose_folder(tx)
    })
    .radius(radius::ELEMENT)
    .hover_fill(c(tone::ROW.hover))
    .press_fill(c(tone::ROW.pressed))
    .child(
        row()
            .size(width, metrics::ROW)
            .gap(space::XXS)
            .items_center()
            .child(paida_ui::glyph::scaled(
                "folder",
                metrics::LABEL_ICON,
                tone::MUTED,
            ))
            .child(
                label(name, font::DETAIL, tone::MUTED)
                    .max_w(width - space::LG)
                    .single_line()
                    .truncate_fade(),
            ),
    );
    paida_ui::hint::<Studio>(btn, key, title)
}
