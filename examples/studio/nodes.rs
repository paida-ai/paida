//! Zoomable cards. All interactivity outside these bounds uses screen coordinates.
use super::*;
use graph::{EMPTY, Eye, Node};
use rune::Phase;
use transport::Source;

pub fn card(s: &Desk, eye: Eye, i: usize, n: &Node, light: bool, selected: bool) -> El {
    let [x, y] = eye.map(n.pos);
    let w = n.width * eye.z;
    let h = n.height() * eye.z;
    let ui = s.stage_ui();
    let hover = ui.hovered == Some(i);
    let fg = if light { 0x242426 } else { 0xbebec2 };
    let play = TAKES.contains(&n.art);
    let active = s.tv.place == Some(Source::Node(i));
    let controls = active || hover || selected;
    let mut node = box_at(x, y, w, h).key(format!("node-{i}")).on_hover_change(
        move |s: &mut Desk, over, tx| {
            if over {
                s.edit_ui().hovered = Some(i)
            } else if s.stage_ui().hovered == Some(i) {
                s.edit_ui().hovered = None
            }
            if play {
                s.node_hover(i, over, tx)
            }
            tx.instant();
        },
    );
    if selected || hover {
        let tone = if selected {
            BLUE
        } else if light {
            0x898992
        } else {
            0x636368
        };
        node = node.child(
            box_at(-2., -2., w + 4., h + 4.)
                .border(if selected { 1.6 } else { 1. }, c(tone))
                .radius(11.),
        );
    }
    if w >= 105. {
        let naming = ui.focus_name == Some(i);
        let size = (w * 0.062).clamp(10., 13.);
        if naming {
            let field = edit(
                "editing-title",
                &ui.rename,
                |s| &mut s.edit_ui().rename,
                "节点名称",
                w - 18.,
                25.,
                13.,
            )
            .single_line()
            .on_submit(|s: &mut Desk, _| s.end_name())
            .absolute(8., 3.);
            node = node.child(
                rect(0., -35., w, 29., 6., PAPER)
                    .border(1., c(BLUE))
                    .child(field),
            )
        } else {
            let label = n.serial_name();
            let title = el()
                .key(format!("title-{i}"))
                .size(w.min(260.), 22.)
                .role("button")
                .label(format!("重命名 · {label}"))
                .cursor(Cursor::Grab)
                .help("点击重命名，拖动标题移动节点")
                .on_drag(move |s: &mut Desk, d, tx| {
                    let tap = d.phase == Phase::Up
                        && !d.cancelled()
                        && d.dx.hypot(d.dy) < 4.
                        && !s.stage_ui().drag;
                    s.graph_drag(eye, i, false, d, tx);
                    if tap && !s.space && !tx.mods().shift {
                        s.node_name(i, tx)
                    }
                })
                .child(icon(n.kind.glyph(), size + 1., fg).absolute(1., (21. - size) / 2.))
                .child(txt(
                    trim(&label, ((w.min(260.) - 29.) / size) as usize),
                    size,
                    fg,
                    size + 6.,
                    (21. - size * 1.35) * 0.5,
                ));
            node = node.child(title.absolute(0., -24.));
        }
    }
    let writing = n.kind.text()
        && ui.editing == Some(i)
        && selected
        && !ui.drag
        && ui.additional.is_empty()
        && ui.source.is_none()
        && !ui.hand
        && !s.space;
    if n.kind.text() {
        let tint = if n.kind == graph::Kind::Note {
            0x43391d
        } else if light {
            0xffffff
        } else {
            0x1b1b1d
        };
        let content = if writing {
            text_input(
                &n.prompt,
                TextStyle::new((eye.z * 15.).clamp(11., 32.), 400.),
            )
            .key(format!("edit-text-{i}"))
            .label("文本内容")
            .color(c(fg))
            .wrap()
            .return_inserts_newline(true)
            .caret(c(BLUE), c(0x275370))
            .placeholder(n.kind.hint(), c(MUTED))
            .on_edit(move |s: &mut Desk| &mut s.board_mut().nodes[i].prompt)
        } else {
            label(
                if n.prompt.text.is_empty() {
                    n.kind.hint()
                } else {
                    &n.prompt.text
                },
                (eye.z * 15.).clamp(9., 32.),
                fg,
            )
            .wrap()
        };
        let margin = (13. * eye.z).min(w / 6.);
        node = node.child(
            rect(0., 0., w, h, 9., tint)
                .clip_rounded(9.)
                .border(1., c(EDGE))
                .child(
                    content
                        .size((w - 2. * margin).max(1.), (h - 2. * margin).max(1.))
                        .absolute(margin, margin),
                ),
        )
    } else if n.art == EMPTY {
        let mut shell = rect(0., 0., w, h, 10., if light { 0xffffff } else { 0x1c1c1e })
            .border(1., c(if light { 0xdcdce0 } else { 0x303034 }))
            .clip_rounded(10.);
        let symbol = (h * 0.175).clamp(13., 37.);
        shell = shell.child(
            icon(
                n.kind.glyph(),
                symbol,
                if light { 0xb4b5bb } else { 0x56565b },
            )
            .absolute(
                (w - symbol) / 2.,
                (h - symbol) / 2. - if h > 100. { 13. } else { 0. },
            ),
        );
        if h > 100. && w > 150. {
            let empty_msg = match n.kind {
                graph::Kind::Actor => "描述角色或添加参考图",
                graph::Kind::Place => "描述场景或添加参考图",
                graph::Kind::Audio => "输入对白或声音描述",
                graph::Kind::Video => "输入提示词或连接参考图",
                _ => "输入提示词或添加图片",
            };
            shell = shell.child(center(empty_msg, 12., MUTED, w, 24.).absolute(0., h / 2. + 12.));
        }
        node = node.child(shell);
    } else {
        node = node.child(transport::screen(s, Source::Node(i), n.art, w, h, 8.).absolute(0., 0.));
    }
    let mut layer = box_at(0., 0., w, h)
        .role("button")
        .label(n.name.clone())
        .key(format!("node-pick-{i}"))
        .cursor(if s.space || ui.hand {
            Cursor::Grab
        } else {
            Cursor::Pointer
        })
        .on_drag(move |s: &mut Desk, d, tx| s.graph_drag(eye, i, false, d, tx))
        .on_secondary_press(move |s: &mut Desk, p, tx| {
            let at = eye.point([p.x, p.y], matches!(s.tabs.active, Page::Canvas(_)));
            if !s.selected_nodes().contains(&i) {
                s.focus_node(i)
            }
            s.popup(popover::Panel::Node, at);
            tx.instant();
        });
    if play && !active && w > 82. {
        layer = layer.child(
            box_at(w / 2. - 14., h / 2. - 14., 28., 28.)
                .radius(14.)
                .fill(c(BLACK).alpha(0.49))
                .center()
                .child(icon("play", 15., INK)),
        )
    }
    if !writing {
        node = node.child(layer)
    } else {
        node = node.child(
            box_at(0., 0., w, 11.)
                .key(format!("text-grip-{i}"))
                .cursor(Cursor::Grab)
                .on_drag(move |s: &mut Desk, d, tx| s.graph_drag(eye, i, false, d, tx)),
        );
    }
    if play && controls && w > 120. {
        node = node.child(movie_bar(s, i, w, h, active).absolute(0., h - 37.));
    }
    if n.versions.len() > 1 && w > 100. {
        let badge = hit(
            format!("compare-node-{i}"),
            "查看候选",
            43.,
            23.,
            move |s| {
                s.stop_media();
                s.focus_node(i);
                s.compare_offset = 0;
                s.dialog = Dialog::Compare
            },
        )
        .fill(c(BLACK).alpha(0.7))
        .hover(c(BLACK))
        .radius(7.)
        .child(txt(n.versions.len().to_string(), 12., INK, 8., 3.))
        .child(icon("drop", 13., INK).absolute(24., 5.));
        node = node.child(badge.absolute(w - 51., 8.));
    }
    if (selected || hover || ui.source.is_some()) && !ui.drag && eye.z >= 0.16 {
        let dot = if light { 0xededee } else { 0x303033 };
        if ui.source.is_none() || ui.source == Some(i) {
            let out = el()
                .size(22., 22.)
                .key(format!("out-{i}"))
                .role("button")
                .label("拖出连线，或点击创建下游节点")
                .cursor(Cursor::Pointer)
                .radius(11.)
                .fill(c(dot))
                .center()
                .hover(c(0x4185a8))
                .child(icon("add", 15., fg))
                .on_drag(move |s: &mut Desk, d, tx| s.wire_drag(eye, i, d, tx));
            node = node.child(out.absolute(w + 1., h / 2. - 11.));
        }
        if ui.source != Some(i) {
            let target = ui
                .wire
                .is_some_and(|p| eye.hit(s.board(), p, ui.source.unwrap_or(usize::MAX)) == Some(i));
            let input = hit(
                format!("in-{i}"),
                "连接或选择输入参考",
                21.,
                21.,
                move |s| {
                    if let Some(from) = s.stage_ui().source {
                        s.link(from, i)
                    } else {
                        s.focus_node(i);
                        s.choose_reference(i)
                    }
                },
            )
            .radius(11.)
            .center()
            .fill(c(if target || ui.source.is_some() {
                BLUE
            } else {
                dot
            }))
            .hover(c(0x5688a6))
            .child(icon(
                "add",
                14.,
                if ui.source.is_some() { BLACK } else { fg },
            ));
            node = node.child(input.absolute(-22., h / 2. - 10.5));
        }
    }
    if s.jobs
        .iter()
        .any(|j| !j.finished && j.target == Target::Node(s.board_id(), i))
        && w > 118.
    {
        node = node.child(
            box_at(0., 0., w, h)
                .radius(9.)
                .fill(c(BLACK).alpha(0.53))
                .center()
                .child(label("正在试拍…", 13., INK)),
        );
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
