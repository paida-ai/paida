//! Controls for direct and embedded canvas views.
use super::*;
use graph::{EMPTY, Eye, NOTE, Node};
use rune::Phase;
use transport::Source;
pub fn card(s: &Desk, eye: Eye, i: usize, n: &Node, light: bool, selected: bool) -> El {
    let [x, y] = eye.map(n.pos);
    let w = n.width * eye.z;
    let h = w * 0.5625;
    let fg = if light { 0x272728 } else { 0xcacace };
    let play = TAKES.contains(&n.art);
    let active = s.tv.place == Some(Source::Node(i));
    let controls = (active || s.tv.hovered == Some(i) || selected) && w > 120.;
    let mut node = box_at(x, y, w, h).key(format!("node-{}", i));
    if selected {
        node = node.child(
            box_at(-3., -3., w + 6., h + 6.)
                .border(1.65, c(BLUE))
                .radius(11.),
        );
    }
    if w >= 122. {
        let ic = if play {
            "video"
        } else if n.art == NOTE {
            "text"
        } else {
            "image"
        };
        let room = (w / 10.) as usize;
        node = node.child(icon(ic, 11., fg).absolute(1., -17.)).child(txt(
            trim(&n.name, room),
            10.,
            fg,
            16.,
            -19.,
        ));
    }
    if n.art == NOTE {
        node = node.child(
            rect(0., 0., w, h, 8., 0x292727).child(
                label(trim(&n.name, 80), 14., INK)
                    .wrap()
                    .w((w - 28.).max(1.))
                    .absolute(14., 14.),
            ),
        );
    } else if n.art == EMPTY {
        node = node.child(
            rune::col()
                .size(w, h)
                .radius(8.)
                .absolute(0., 0.)
                .fill(c(if light { 0xffffff } else { SURF }))
                .center()
                .gap(8.)
                .child(icon("add", 24., fg))
                .child(label("添加素材", 12., fg)),
        );
    } else {
        node = node.child(transport::screen(s, Source::Node(i), n.art, w, h, 7.).absolute(0., 0.));
    }
    let mut layer = box_at(0., 0., w, h)
        .role("button")
        .label(n.name.clone())
        .key(format!("node-pick-{i}"))
        .cursor(Cursor::Pointer)
        .on_drag(move |s: &mut Desk, d, tx| {
            if d.phase == Phase::Down {
                s.tv.pending = None;
            }
            let choose = d.phase == Phase::Up && !d.cancelled() && d.dx.hypot(d.dy) < 3.;
            s.graph_drag(eye, i, false, d, tx);
            if choose && s.board().nodes[i].art == EMPTY {
                s.dialog = Dialog::Reference
            }
        })
        .on_secondary_press(move |s: &mut Desk, _, tx| {
            s.active().selected = Some(i);
            s.dialog = Dialog::Node;
            tx.instant();
        });
    if play {
        node = node.on_hover_change(move |s: &mut Desk, over, tx| s.node_hover(i, over, tx));
        if !active {
            layer = layer.child(
                box_at(w * 0.5 - 14., h * 0.5 - 14., 28., 28.)
                    .radius(14.)
                    .fill(c(0x0b0b0c).alpha(0.43))
                    .center()
                    .child(icon("play", 14., INK)),
            );
        }
    }
    node = node.child(layer);
    if play && controls {
        node = node.child(movie_bar(s, i, w, h, active).absolute(0., h - 37.));
    }
    if n.versions.len() > 1 && w > 135. {
        let badge = hit(
            format!("compare-node-{i}"),
            "查看候选",
            42.,
            23.,
            move |s| {
                s.stop_media();
                s.active().selected = Some(i);
                s.dialog = Dialog::Compare
            },
        )
        .fill(c(BLACK).alpha(0.66))
        .hover(c(BLACK))
        .radius(7.)
        .child(txt(n.versions.len().to_string(), 12., INK, 8., 3.))
        .child(icon("drop", 13., INK).absolute(22., 5.));
        node = node.child(badge.absolute(w - 51., 8.));
    }
    if selected || s.board().from.is_some() {
        let b = s.board_id();
        node = node.child(
            hit(
                format!("out-{i}"),
                "从这个节点连出参考",
                18.,
                18.,
                move |s| {
                    s.boards[b].from = if s.boards[b].from == Some(i) {
                        None
                    } else {
                        Some(i)
                    }
                },
            )
            .radius(9.)
            .fill(c(0x323237))
            .hover(c(0x568293))
            .center()
            .child(icon("add", 13., INK))
            .absolute(w + 4., h * 0.5 - 9.),
        );
        if s.board().from.is_some() {
            node = node.child(
                hit(format!("in-{i}"), "接收参考", 18., 18., move |s| {
                    s.pick_node(i)
                })
                .radius(9.)
                .fill(c(BLUE))
                .center()
                .child(icon("add", 12., BLACK))
                .absolute(-22., h * 0.5 - 9.),
            );
        }
    }
    if selected {
        let mut tray = rect(
            w / 2. - 79.,
            -68.,
            158.,
            36.,
            11.,
            if light { INK } else { SURF },
        )
        .border(1., c(if light { 0xe2e2e3 } else { 0x313136 }))
        .shadow(3., 12., Color::BLACK.alpha(0.2));
        let commands = [
            (
                if play { "compare" } else { "brush" },
                if play { "比较候选" } else { "局部修改" },
            ),
            ("at", "添加到对话"),
            ("sparkle", "试拍新版本"),
            ("expand", "放大"),
            ("more", "节点操作"),
        ];
        for (k, (ic, name)) in commands.into_iter().enumerate() {
            let target = Target::Node(s.board_id(), i);
            tray = tray.child(
                hit(
                    format!("node-action-{k}"),
                    name,
                    29.,
                    29.,
                    move |s| match k {
                        0 if play => {
                            s.stop_media();
                            s.dialog = Dialog::Compare
                        }
                        0 => s.open_mask(),
                        1 => s.node_ref(i),
                        2 => s.dialog = Dialog::Plan(target),
                        3 => s.dialog = Dialog::Zoom,
                        _ => s.dialog = Dialog::Node,
                    },
                )
                .help(name)
                .center()
                .radius(5.)
                .hover(c(MUTED).alpha(0.20))
                .child(icon(ic, 16., fg))
                .absolute(4. + 30. * k as f32, 3.5),
            );
        }
        node = node.child(tray);
    }
    node
}
fn movie_bar(s: &Desk, i: usize, w: f32, _h: f32, active: bool) -> El {
    let at = if active { s.state().cursor } else { 0. };
    let total = duration(s.board().nodes[i].art);
    let playing = active && s.tv.running;
    let icon_name = if playing { "pause" } else { "play" };
    let mut panel = el()
        .size(w, 37.)
        .gradient(Color::TRANSPARENT, c(0x080808).alpha(0.88))
        .corners([0., 0., 7., 7.]);
    panel = panel
        .child(
            hit(format!("play-{i}"), "播放或暂停", 65., 29., move |s| {
                s.toggle_node(i)
            })
            .child(icon(icon_name, 14., INK).absolute(6., 7.))
            .child(txt(format!("00:{:02}", at as usize), 11., INK, 25., 6.))
            .absolute(0., 2.),
        )
        .child(
            tool(
                format!("sound-{i}"),
                if active && s.tv.audible {
                    "volume"
                } else {
                    "mute"
                },
                "声音",
                25.,
                26.,
                move |s| {
                    if s.tv.place != Some(Source::Node(i)) {
                        s.toggle_node(i)
                    }
                    s.tv.silence();
                },
            )
            .absolute(w - 59., 2.),
        )
        .child(
            tool(
                format!("zoom-{i}"),
                "expand",
                "放大播放",
                25.,
                26.,
                move |s| {
                    s.active().selected = Some(i);
                    s.tv.hover = false;
                    if let Some(p) = &s.tv.media {
                        p.set_looping(false)
                    }
                    s.dialog = Dialog::Zoom;
                },
            )
            .absolute(w - 30., 2.),
        );
    panel
        .child(rect(9., 30., w - 18., 2., 1., 0x7b7b82))
        .child(rect(9., 30., (w - 18.) * (at / total) as f32, 2., 1., INK))
        .child(
            box_at(9., 26., w - 18., 10.)
                .key(format!("seek-{i}"))
                .cursor(Cursor::Pointer)
                .on_drag(move |s: &mut Desk, d, tx| {
                    if d.phase == Phase::Down {
                        if s.tv.place != Some(Source::Node(i)) {
                            s.toggle_node(i)
                        }
                        s.tv.pause();
                    }
                    s.seek_to((d.x / (w - 18.)) as f64);
                    tx.instant();
                }),
        )
}
pub fn tools(s: &Desk, mut frame: El, w: f32, h: f32, direct: bool, light: bool, z: f32) -> El {
    let shade = if light { 0xfafafa } else { 0x1e1e20 };
    let edge = if light { 0xe0e0e0 } else { 0x303034 };
    let fg = if light { BLACK } else { INK };
    let tools = [
        ("text", "文字"),
        ("image", "图片"),
        ("video", "视频"),
        ("sound", "声音"),
        ("clip", "分镜"),
        ("person", "角色"),
        ("cube", "全景取景"),
        ("toolkit", "创作工具"),
        ("canvas", "画布"),
        ("folder", "资产库"),
        ("export", "导入本机图片"),
    ];
    let n = if direct { tools.len() } else { 8 };
    let step = if direct {
        ((h - 148.) / n as f32).clamp(30., 42.)
    } else {
        36.
    };
    let extent = step * n as f32 + 12.;
    let (tw, th, x, y) = if direct {
        (48., extent, 12., (h - extent) / 2.)
    } else {
        (extent, 46., ((w - extent) / 2.).max(200.), h - 56.)
    };
    let mut tray = rect(x, y, tw, th, 12., shade)
        .key("node-palette")
        .border(1., c(edge))
        .shadow(2., 12., c(0x040405).alpha(0.1));
    for j in 0..n {
        let k = if direct {
            j
        } else {
            [11, 0, 1, 2, 3, 9, 7, 10][j]
        };
        let (ic, name) = if k == 11 {
            ("add", "添加节点")
        } else {
            tools[k]
        };
        let len = (step - 2.).min(34.);
        let at = 6. + j as f32 * step + (step - len) * 0.5;
        tray = tray.child(
            action(
                format!("canvas-{k}"),
                name,
                len,
                len,
                move |s, tx| match k {
                    0 => {
                        s.paper = TextEdit::new("");
                        s.dialog = Dialog::Note
                    }
                    1 => s.add_node(EMPTY, "图片节点"),
                    2 => s.add_node(EMPTY, "视频节点"),
                    3 => s.dialog = Dialog::Work(2),
                    4 => s.change_stage(Stage::Episodes),
                    5 => s.dialog = Dialog::Reference,
                    6 => s.dialog = Dialog::Panorama,
                    7 => s.dialog = Dialog::Add,
                    8 => s.dialog = Dialog::BoardList,
                    9 => s.dialog = Dialog::Reference,
                    10 => local::choose(tx, s.home.folders.last().cloned()),
                    _ => s.dialog = Dialog::Add,
                },
            )
            .help(name)
            .fill(if k == 11 { c(INK) } else { Color::TRANSPARENT })
            .radius(7.)
            .hover(c(MUTED).alpha(0.4))
            .center()
            .child(icon(
                ic,
                if direct { 19. } else { 17. },
                if k == 11 { BLACK } else { fg },
            ))
            .absolute(
                if direct { (tw - len) / 2. } else { at },
                if direct { at } else { (th - len) / 2. },
            ),
        );
    }
    frame = frame.child(tray);
    let mut bar = rect(12., h - 48., 180., 36., 9., shade)
        .key("zoom-palette")
        .border(1., c(edge));
    for (k, (ic, label)) in [
        ("fit", "适应视野"),
        ("undo", "撤销移动"),
        ("minus", "缩小"),
        ("add", "放大"),
    ]
    .into_iter()
    .enumerate()
    {
        bar = bar.child(
            hit(
                format!("canvas-view-{k}"),
                label,
                27.,
                27.,
                move |s| match k {
                    0 => s.fit(),
                    1 => {
                        let b = s.board_id();
                        s.boards[b].undo_drag()
                    }
                    2 => s.zoom(0.82, 0., 0.),
                    _ => s.zoom(1.2, 0., 0.),
                },
            )
            .help(label)
            .center()
            .hover(c(MUTED).alpha(0.3))
            .radius(6.)
            .child(icon(ic, 15., fg))
            .absolute([5., 36., 70., 149.][k], 4.),
        );
    }
    frame = frame
        .child(bar.child(center(format!("{:.0}%", z * 100.), 11., fg, 47., 34.).absolute(99., 1.)));
    if direct {
        frame = frame.child(
            hit("tone", "切换画布背景", 36., 36., |s| {
                s.light_canvas = !s.light_canvas
            })
            .help("切换画布背景")
            .fill(c(shade))
            .border(1., c(edge))
            .hover(c(MUTED).alpha(0.25))
            .radius(9.)
            .center()
            .child(icon("palette", 17., fg))
            .absolute(199., h - 48.),
        );
    }
    if s.board().from.is_some() {
        frame = frame.child(
            btn(
                "cancel-link",
                "点击目标节点完成连线，或取消",
                240.,
                32.,
                false,
                |s| {
                    let i = s.board_id();
                    s.boards[i].from = None
                },
            )
            .absolute(w / 2. - 120., 64.),
        );
    }
    frame
}
