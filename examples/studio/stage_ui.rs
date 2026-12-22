//! Desktop canvas controls are screen-space overlays; they never participate in the zoom transform.
use super::*;
use graph::{Eye, Kind};
use popover::Panel;

pub fn header(s: &Desk, w: f32) -> El {
    let b = s.board();
    let blank = b.is_empty();
    let fg = INK;
    let hover = PAPER;
    let title_text = trim(&b.title, if w > 760. { 14 } else { 8 });
    let width = (title_text
        .chars()
        .map(|c| if c.is_ascii() { 8. } else { 13. })
        .sum::<f32>()
        + 13.)
        .max(61.);
    let next = width + 87.;
    let mut bar = el()
        .size(w, 60.)
        .child(
            hit("back-home", "返回首页", 42., 42., |s| {
                s.visit(Page::Home)
            })
            .center()
            .child(mark(26.))
            .absolute(10., 9.),
        )
        .child(
            action("header-title", &b.title, width, 34., |s, tx| {
                s.rename_board();
                tx.focus("board-name", false)
            })
            .help("重命名项目")
            .radius(radius::ELEMENT)
            .hover(c(hover))
            .child(caption(title_text, 13.5, 530., fg).absolute(6., 7.))
            .absolute(54., 13.),
        )
        .child(
            hit("header-menu", "项目", 23., 30., |s| {
                s.popup(Panel::Project, [55., 50.])
            })
            .radius(7.)
            .hover(c(hover))
            .center()
            .child(icon("drop", 14., fg))
            .absolute(53. + width, 15.),
        )
        .child(border(next, 25., 1., 10.))
        .child(
            hit("open-assets", "资产管理", 91., 34., |s| {
                s.toggle_library();
            })
            .radius(radius::ELEMENT)
            .hover(c(hover))
            .child(icon("list", 17., fg).absolute(8., 8.))
            .child(txt("资产管理", font::BODY, fg, 30., 7.))
            .absolute(next + 10., 13.),
        );
    let mut pos = next + 116.;
    if s.state().library.open {
        bar = el().size(w, 60.);
        pos = 18.;
    }
    let join = !blank && w > 780.;
    let edge = w - if join { 221. } else { 111. };
    if !blank && edge - pos > 234. {
        bar = bar.child(txt(
            format!("节点 {}   |   本次会话", b.count()),
            11.,
            MUTED,
            pos,
            22.,
        ));
        pos += 123.;
    }
    if edge - pos > 83. {
        let folder = b
            .folder
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "暂无本地文件夹".into());
        let room = (edge - pos - 7.).min(185.);
        bar = bar.child(
            action(
                "linked-folder",
                "画布本地文件夹",
                room,
                30.,
                |s, tx| {
                    if s.linked_folder().is_some() {
                        s.dialog = Dialog::Folder
                    } else {
                        s.connect_folder(tx)
                    }
                },
            )
            .radius(7.)
            .hover(c(hover))
            .child(icon("folder", 13., LESS).absolute(6., 9.))
            .child(txt(
                trim(&folder, ((room - 28.) / 11.) as usize),
                11.,
                LESS,
                23.,
                7.,
            ))
            .absolute(pos, 15.),
        );
    }
    if join {
        bar = bar.child(
            hit("join-screen", "进入短剧工作室", 108., 35., |s| {
                s.join_drama()
            })
            .radius(radius::ELEMENT)
            .border(1., c(EDGE))
            .fill(c(SURF))
            .hover(c(HOVER_SOFT))
            .center()
            .child(label("短剧工作室  ↗", font::BODY, INK))
            .absolute(w - 223., 12.),
        );
    }
    bar.child(lobby::utility_bar(s).absolute(w - 108., 12.))
}
fn create(s: &mut Desk, tx: &mut Tx, k: usize, at: [f32; 2]) {
    s.cancel_board_action();
    match k {
        0 => s.make_node(Kind::Text, tx),
        1 => s.make_node(Kind::Image, tx),
        2 => s.make_node(Kind::Video, tx),
        3 => s.make_node(Kind::Audio, tx),
        4 => s.change_stage(Stage::Cut),
        5 => s.popup(Panel::Subject, at),
        6 => s.popup(Panel::Scene, at),
        7 => s.popup(Panel::More, at),
        8 => s.dialog = Dialog::Templates,
        9 => s.dialog = Dialog::Reference,
        10 => local::choose(tx, s.linked_folder().cloned()),
        11 => s.popup(Panel::Create, at),
        12 => s.dialog = Dialog::Help,
        _ => s.popup(Panel::Pointer, at),
    }
}
pub fn tools(s: &Desk, mut frame: El, eye: Eye, direct: bool) -> El {
    let [w, h] = eye.size;
    let ui = s.stage_ui();
    let blank = s.board().is_empty();
    let shade = SURF;
    let edge = EDGE;
    let fg = INK;
    let tools = [
        ("text", "文本  T"),
        ("image", "图片  I"),
        ("video", "视频  N"),
        ("sound", "音频"),
        ("filmstrip", "时间线"),
        ("person", "主体"),
        ("cube", "3D"),
        ("toolkit", "更多"),
        ("canvas", "工作流模板"),
        ("folder", "资产库"),
        ("export", "上传"),
        ("add", "新建节点"),
        ("keyboard", "快捷键"),
        ("select", "指针工具"),
    ];
    let n = if direct { 11 } else { 5 };
    let step = if direct {
        ((h - 158.) / 11.).clamp(30., 42.)
    } else {
        40.
    };
    let extent = step * n as f32 + if direct { 24. } else { 8. };
    let (tw, th, x, y) = if direct {
        (metrics::CANVAS_TOOLS, extent, space::SM, (h - extent) / 2.)
    } else {
        (extent, 44., ((w - extent) / 2.).max(190.), h - 56.)
    };
    let mut tray = rect(x, y, tw, th, 12., shade)
        .key("node-palette")
        .border(1., c(edge))
        .elevation(BUTTON_SHADOW);
    if direct {
        tray = tray.child(border(14., step * 8. + 10., 20., 1.));
    }
    let reveal = if direct && !ui.drag && ui.ghost.is_none() && ui.menu.is_none() {
        s.motion.palette.at()
    } else {
        0.
    };
    let mut hints = if reveal > 0.001 {
        let tint = GLASS_TINT;
        box_at(x + tw - 5., y - 15., 155., th + 30.)
            .key("palette-hints")
            .child(
                box_at(0., 0., 118., th + 30.)
                    .backdrop_blur(11. * reveal)
                    .radius(21.),
            )
            .linear_gradient(
                std::f32::consts::FRAC_PI_2,
                [
                    (0., c(tint).alpha(0.96)),
                    (0.41, c(tint).alpha(0.85)),
                    (0.68, c(tint).alpha(0.68)),
                    (1., c(tint).alpha(0.)),
                ],
            )
            .layer_opacity(reveal)
    } else {
        el()
    };
    for j in 0..n {
        let k = if direct { j } else { [11, 7, 8, 12, 13][j] };
        let (ic, name) = tools[k];
        let length = if direct { (step - 2.).min(40.) } else { 36. };
        let at = if direct {
            (step - length) / 2. + step * j as f32 + if j >= 8 { 17. } else { 3. }
        } else {
            6. + step * j as f32
        };
        let anchor = if direct {
            [x + tw + 8., y + at - 6.]
        } else {
            [x + at, y - 8.]
        };
        let mut button = if direct && k < 4 {
            let kind = [Kind::Text, Kind::Image, Kind::Video, Kind::Audio][k];
            el().key(format!("canvas-{k}"))
                .role("button")
                .label(name)
                .size(length, length)
                .cursor(Cursor::Pointer)
                .on_drag(move |s: &mut Desk, d, tx| s.drag_tool(kind, eye, d, tx))
        } else {
            action(format!("canvas-{k}"), name, length, length, move |s, tx| {
                create(s, tx, k, anchor)
            })
        }
        .fill(if k == 11 { c(INK) } else { Color::TRANSPARENT })
        .radius(radius::ELEMENT)
        .hover(c(HOVER))
        .press_scale(0.95)
        .center()
        .child(icon(
            ic,
            if direct { 19. } else { 18. },
            if k == 11 { ON_PRIMARY } else { fg },
        ));
        if (5..=7).contains(&k) {
            button =
                button.child(icon("arrowtip", 7., DIM).absolute(length - 8., length / 2. - 3.5));
        }
        if direct {
            button = button.on_hover_change(move |s: &mut Desk, on, tx| {
                if on {
                    s.motion.tool = Some(k)
                } else if s.motion.tool == Some(k) {
                    s.motion.tool = None;
                }
                tx.instant();
            });
            if s.motion.tool == Some(k) {
                button = button.fill(c(GLASS_HOVER));
            }
            if reveal > 0.001 {
                let label = name.split_whitespace().next().unwrap_or(name);
                let tone = if s.motion.tool == Some(k) { fg } else { MUTED };
                let top = at + 15. + (length - 17.) / 2.;
                hints = hints.child(
                    txt(label, font::CAPTION, tone, 21. - 6. * (1. - reveal), top)
                        .key(format!("palette-label-{k}")),
                );
            }
        } else {
            button = motion::hint(button, &format!("canvas-{k}"), name);
        }
        tray = tray.child(button.absolute(
            if direct { (tw - length) / 2. } else { at },
            if direct { at } else { (th - length) / 2. },
        ));
    }
    if reveal > 0.001 {
        frame = frame.child(hints);
    }
    frame = frame.child(tray);
    let mut bar = rect(12., h - 48., 158., 36., 9., shade)
        .key("zoom-palette")
        .fill(c(CANVAS_GLASS).alpha(0.90))
        .border(space::HAIR, c(EDGE_SOFT));
    for (k, (ic, name, on)) in [
        (if ui.hand { "hand" } else { "select" }, "指针工具", true),
        ("map", "画布小地图", ui.map),
        (
            "connections",
            if ui.hide_edges {
                "显示连线"
            } else {
                "隐藏连线"
            },
            !ui.hide_edges,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let button = hit(format!("view-{k}"), name, 27., 28., move |s| match k {
            0 => s.popup(Panel::Pointer, [14., h - 54.]),
            1 => s.edit_ui().map = !s.stage_ui().map,
            _ => s.edit_ui().hide_edges = !s.stage_ui().hide_edges,
        })
        .center()
        .radius(7.)
        .fill(if on { c(LAYER) } else { Color::TRANSPARENT })
        .hover(c(MUTED).alpha(0.28))
        .child(icon(ic, 15., if on { fg } else { LESS }));
        bar = bar.child(
            if blank && k < 2 {
                button
                    .inert()
                    .layer_opacity(if k == 1 { 0.3 } else { 0.94 })
            } else {
                button
            }
            .absolute(4. + k as f32 * 30., 4.),
        );
    }
    let zoom = hit("zoom-options", "缩放", 51., 28., move |s| {
        s.popup(Panel::Zoom, [88., h - 54.])
    })
    .center()
    .radius(radius::SMALL)
    .hover(c(MUTED).alpha(0.2))
    .child(label(format!("{:.0}%", eye.z * 100.), 11., LESS));
    bar = bar.child(border(99., 13., 1., 10.)).child(
        if blank {
            zoom.inert().layer_opacity(0.54)
        } else {
            zoom
        }
        .absolute(104., 4.),
    );
    frame = frame.child(bar);
    if !direct && blank {
        frame = frame.child(
            btn("short-library", "资产库", 73., 29., false, |s| {
                s.dialog = Dialog::Reference
            })
            .absolute(15., 71.),
        )
    }
    if ui.map && !blank {
        frame = frame.child(minimap(s, eye).absolute(12., h - 183.));
    }
    if ui.source.is_some() && ui.menu.is_none() && ui.wire.is_none() {
        frame = frame.child(
            btn(
                "cancel-link",
                "点目标节点或空白处，Esc 取消",
                232.,
                32.,
                false,
                |s| s.cancel_board_action(),
            )
            .absolute(w / 2. - 116., 67.),
        )
    }
    frame
}
fn minimap(s: &Desk, eye: Eye) -> El {
    let [x, y, w, h] = s.board().bounds(None).unwrap_or([0., 0., 1., 1.]);
    let k = (177. / w).min(99. / h);
    let start = [99. - (x + w / 2.) * k, 60. - (y + h / 2.) * k];
    let mut map = el()
        .size(198., 120.)
        .key("minimap")
        .clip_rounded(radius::CONTROL)
        .radius(radius::CONTROL)
        .fill(c(SURF))
        .border(1., c(EDGE));
    for (i, n) in s
        .board()
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| !n.hidden)
    {
        map = map.child(rect(
            start[0] + n.pos[0] * k,
            start[1] + n.pos[1] * k,
            (n.width * k).max(2.),
            (n.height() * k).max(2.),
            2.,
            if s.state().selected == Some(i) {
                BLUE
            } else {
                DISABLED
            },
        ));
    }
    let [px, py] = eye.world([0., 0.]);
    let indicator = box_at(
        start[0] + px * k,
        start[1] + py * k,
        eye.size[0] / eye.z * k,
        eye.size[1] / eye.z * k,
    )
    .fill(c(BLUE).alpha(0.10))
    .border(1., c(BLUE));
    map.child(indicator).child(
        box_at(0., 0., 198., 120.)
            .key("map-pan")
            .cursor(Cursor::Grab)
            .on_drag(move |s: &mut Desk, d, tx| {
                let eye = s.current_eye();
                let point = eye.map([(d.x - start[0]) / k, (d.y - start[1]) / k]);
                s.freeze();
                s.active().pan[0] += eye.centre[0] - point[0];
                s.active().pan[1] += eye.centre[1] - point[1];
                tx.instant();
            }),
    )
}
