//! Selection actions float above the card. Reference chips, writing and trial settings sit below.
//! Their hit areas remain in desktop points at every canvas zoom level.
use super::*;
use graph::{Eye, Kind, Node};
use popover::Panel;
pub const RATIO: [&str; 5] = ["16:9", "9:16", "1:1", "4:3", "21:9"];
pub fn resolution(n: &Node) -> &'static str {
    if n.kind == Kind::Video {
        ["1080p", "720p", "2K"][n.quality]
    } else {
        ["2K", "4K", "1K"][n.quality]
    }
}
impl Desk {
    pub fn attach_ref(&mut self, i: usize, art: usize) {
        if !self.board().alive(i) || self.board().nodes[i].refs.contains(&art) {
            return;
        }
        self.board_mut().remember_refs(i);
        self.board_mut().nodes[i].refs.push(art);
        self.focus_node(i);
    }
    pub fn shoot_node(&mut self, i: usize) {
        self.edit_ui().menu = None;
        if !self.board().alive(i) {
            return;
        }
        let n = &self.board().nodes[i];
        if n.kind == Kind::Audio {
            let copy = n.prompt.text.trim().to_string();
            if copy.is_empty() {
                self.alert("请先写下对白或声音描述");
                return;
            }
            self.node_ref(i);
            self.set_draft(&format!("为声音草稿设计配音和环境音，{copy}"));
            return;
        }
        if n.kind.text() {
            self.node_ref(i);
            return;
        }
        if self
            .jobs
            .iter()
            .any(|j| !j.finished && j.target == Target::Node(self.board_id(), i))
        {
            self.dialog = Dialog::Tasks;
            return;
        }
        if n.art == graph::EMPTY
            && n.prompt.text.trim().is_empty()
            && n.refs.is_empty()
            && self.board().input_ids(i).is_empty()
        {
            self.alert("请先写下要求或添加参考素材");
            return;
        }
        self.dialog = Dialog::Plan(Target::Node(self.board_id(), i));
    }
}
pub fn over(s: &Desk, mut frame: El, eye: Eye, i: usize, n: &Node, light: bool) -> El {
    let [w, h] = eye.size;
    let [x, y] = eye.map(n.pos);
    let nw = n.width * eye.z;
    let nh = n.height() * eye.z;
    if x > w - 18. || x + nw < 18. || y > h - 16. || y + nh < 42. {
        return frame;
    }
    let cluster = !s.stage_ui().additional.is_empty();
    let toolbar_w = if cluster {
        225.
    } else if n.kind.text() {
        199.
    } else if n.filled() {
        429.
    } else {
        262.
    };
    let cx = x + nw * 0.5;
    let tx = (cx - toolbar_w / 2.).clamp(62., w - toolbar_w - 8.);
    let ty = (y - 78.).clamp(64., h - 65.);
    if s.stage_ui().focus_name.is_none() {
        frame = frame.child(actions(s, i, n, toolbar_w, light, cluster).absolute(tx, ty))
    }
    if n.kind.text()
        || cluster
        || s.stage_ui().editing != Some(i)
        || s.stage_ui().focus_name.is_some()
        || s.stage_ui().target.is_some()
    {
        return frame;
    }
    let pw = 680f32.min(w - 86.);
    let pw = pw.max(392.);
    let desired: f32 = if h < 681. { 159. } else { 200. };
    let lo = if matches!(s.tabs.active, Page::Canvas(_)) {
        69.
    } else {
        18.
    };
    let px = (cx - pw / 2.).clamp(lo, (w - pw - 10.).max(lo));
    let below = y + nh + 16.;
    let lower = h - 56. - below;
    let upper = ty - 74.;
    let (py, ph) = if lower >= desired || lower >= 116. && lower >= upper {
        (below, desired.min(lower))
    } else if upper >= 116. {
        let size = desired.min(upper);
        (ty - size - 10., size)
    } else {
        let size = desired.min(144.);
        ((h - size - 56.).max(65.), size)
    };
    let panel = composer(s, i, n, pw, ph, px, py);
    frame.child(panel.absolute(px, py))
}
fn actions(s: &Desk, i: usize, n: &Node, w: f32, light: bool, many: bool) -> El {
    let shade = if light { INK } else { SURF };
    let fg = if light { BLACK } else { INK };
    let mut bar = el()
        .size(w, 39.)
        .key("node-tools")
        .radius(12.)
        .fill(c(shade))
        .border(1., c(if light { 0xdfdfe3 } else { 0x333335 }))
        .shadow(4., 18., c(BLACK).alpha(0.21));
    if many {
        return bar
            .child(txt(
                format!("选中 {} 项", s.selected_nodes().len()),
                12.,
                fg,
                12.,
                11.,
            ))
            .child(
                tool("duplicate-group", "copy", "复制一组", 31., 29., |s| {
                    s.copy_nodes();
                    s.paste_nodes()
                })
                .absolute(w - 80., 5.),
            )
            .child(
                tool(
                    "delete-group",
                    "trash",
                    "移除选中节点",
                    31.,
                    29.,
                    |s| s.delete_nodes(),
                )
                .absolute(w - 42., 5.),
            );
    }
    let video = n.kind == Kind::Video;
    let typed = n.kind.text();
    let mut cursor = 5.;
    let steps = if n.filled() {
        if video {
            vec![
                (0, "compare", "候选", 67.),
                (5, "film", "运镜", 69.),
                (7, "cut", "用于分镜", 99.),
            ]
        } else {
            vec![
                (0, "brush", "局部修改", 95.),
                (5, "globe", "全景", 65.),
                (7, "board", "分镜", 75.),
            ]
        }
    } else if typed {
        vec![(6, "copy", "创建副本", 92.)]
    } else {
        vec![(6, "copy", "创建副本", 92.), (8, "link", "连线", 65.)]
    };
    for (k, ic, name, bw) in steps {
        let item = hit(
            format!("node-action-{k}"),
            name,
            bw,
            29.,
            move |s| match k {
                0 if video => {
                    s.stop_media();
                    s.compare_offset = 0;
                    s.dialog = Dialog::Compare
                }
                0 => s.open_mask(),
                5 if video => {
                    let m = s.board_mut();
                    m.nodes[i].motion = (m.nodes[i].motion + 1) % shots::MOVE.len();
                    let motion = m.nodes[i].motion;
                    s.alert(format!("运镜 · {}", shots::MOVE[motion]))
                }
                5 => s.dialog = Dialog::Panorama,
                6 => {
                    s.copy_nodes();
                    s.paste_nodes()
                }
                7 => s.put_shot(s.board().nodes[i].art, false),
                _ => s.edit_ui().source = Some(i),
            },
        )
        .radius(7.)
        .hover(c(MUTED).alpha(0.18))
        .child(icon(ic, 16., fg).absolute(7., 6.))
        .child(txt(name, 12.5, fg, 28., 5.));
        bar = bar.child(item.absolute(cursor, 5.));
        cursor += bw;
    }
    let icons = if n.filled() {
        vec![
            (1, "at", "添加到对话"),
            (3, "expand", "放大查看"),
            (2, "sparkle", "试拍新版本"),
            (4, "more", "更多操作"),
        ]
    } else {
        vec![(1, "at", "添加到对话"), (4, "more", "更多操作")]
    };
    let at = w - 9. - icons.len() as f32 * 36.;
    bar = bar.child(border(at - 8., 11., 1., 17.));
    for (k, (idx, ic, name)) in icons.into_iter().enumerate() {
        let x = at + k as f32 * 36.;
        let item = action(
            format!("node-action-{idx}"),
            name,
            33.,
            29.,
            move |s, _| match idx {
                1 => s.node_ref(i),
                2 => s.shoot_node(i),
                3 => s.dialog = Dialog::Zoom,
                _ => {
                    let eye = s.current_eye();
                    let p = eye.map(s.board().nodes[i].pos);
                    s.popup(
                        Panel::Node,
                        [p[0] + s.board().nodes[i].width * eye.z - 65., p[1] - 37.],
                    )
                }
            },
        )
        .help(name)
        .center()
        .radius(6.)
        .hover(c(MUTED).alpha(0.22))
        .child(icon(ic, 16., fg));
        bar = bar.child(item.absolute(x, 5.))
    }
    bar
}
fn composer(s: &Desk, i: usize, n: &Node, w: f32, h: f32, x: f32, y: f32) -> El {
    let compact = h < 190.;
    let side = if h < 140. {
        27.
    } else if compact {
        37.
    } else {
        46.
    };
    let mut pane = el()
        .size(w, h)
        .key(format!("generator-{i}"))
        .radius(19.)
        .fill(c(0x202022))
        .border(1., c(if n.prompt.focused { 0x46464d } else { 0x303034 }))
        .shadow(5., 28., Color::BLACK.alpha(0.26));
    let refs = s
        .board()
        .input_ids(i)
        .into_iter()
        .map(|j| (s.board().nodes[j].art, Some(j), 0))
        .chain(n.refs.iter().enumerate().map(|(k, art)| (*art, None, k)));
    let mut at = 16.;
    for (k, (art, link, idx)) in refs.enumerate() {
        if at + 2. * side > w - 87. {
            break;
        }
        let mut chip = hit(
            format!("remove-input-{i}-{k}"),
            "移除这份参考",
            side,
            side,
            move |s| {
                if let Some(id) = link {
                    s.board_mut().toggle(id, i);
                } else {
                    s.board_mut().remember_refs(i);
                    s.board_mut().nodes[i].refs.remove(idx);
                }
            },
        )
        .help("点击移除参考")
        .child(s.img(art, 0., 0., side, side, 7.));
        chip = chip.child(
            rect(3., 3., 15., 15., 7.5, BG)
                .fill(c(BLACK).alpha(0.66))
                .center()
                .child(label((k + 1).to_string(), 10., INK)),
        );
        pane = pane.child(chip.absolute(at, 14.));
        at += side + 8.;
    }
    pane = pane.child(
        hit(format!("ref-{i}"), "添加参考", side, side, move |s| {
            s.popup(Panel::Reference, [x + at, y + side + 20.])
        })
        .radius(8.)
        .help("添加参考")
        .fill(c(0x2f2f31))
        .border(1., c(0x414143))
        .hover(c(0x3d3d40))
        .center()
        .child(icon("add", 21., INK))
        .absolute(at, 14.),
    );
    pane = pane.child(
        tool(
            "fold-generator",
            "collapse",
            "收起生成面板",
            30.,
            30.,
            |s| s.edit_ui().editing = None,
        )
        .absolute(w - 43., 12.),
    );
    let start = side + if h < 140. { 15. } else { 28. };
    let input = text_input(&n.prompt, TextStyle::new(14., 400.))
        .key(format!("node-prompt-{i}"))
        .label(format!("{}提示词", n.kind.label()))
        .color(c(INK))
        .on_edit(move |s: &mut Desk| &mut s.board_mut().nodes[i].prompt)
        .placeholder(n.kind.hint(), c(0x95959c))
        .caret(c(BLUE), c(0x275370))
        .wrap()
        .return_inserts_newline(true)
        .on_submit(move |s: &mut Desk, tx| {
            s.shoot_node(i);
            tx.instant()
        })
        .on_key_preview(move |s: &mut Desk, key, tx| {
            let text = &s.board().nodes[i].prompt;
            if text.is_composing() {
                return false;
            }
            if matches!(&key.key,Key::Text(v) if v=="@"||v=="＠")
                && (text.focus == 0
                    || text
                        .text
                        .get(..text.focus)
                        .is_some_and(|p| p.ends_with(|ch: char| !ch.is_ascii_alphanumeric())))
            {
                s.popup(Panel::Reference, [x + 35., y + side + 16.]);
                tx.instant();
                return true;
            }
            false
        })
        .size(w - 34., (h - start - 50.).max(24.));
    pane = pane.child(input.absolute(17., start));
    let yy = h - 47.;
    if n.kind == Kind::Audio {
        return pane
            .child(icon("sound", 17., LESS).absolute(15., yy + 7.))
            .child(txt("声音草稿", 13., LESS, 42., yy + 6.))
            .child(
                btn(
                    "audio-draft",
                    "添加到对话",
                    112.,
                    33.,
                    true,
                    move |s| s.shoot_node(i),
                )
                .absolute(w - 128., yy),
            );
    }
    let options = format!(
        "{}  ·  {}  ·  {} 版",
        RATIO[n.ratio],
        resolution(n),
        n.amount
    );
    let service = panels::PROVIDERS[n.provider].0;
    let pick = hit("supplier", service, 129., 32., move |s| {
        s.popup(Panel::Provider, [x + 11., y + yy])
    })
    .radius(7.)
    .hover(c(0x363638))
    .child(txt(service, 12., INK, 6., 7.))
    .child(icon("drop", 13., LESS).absolute(111., 9.));
    let pref = hit("trial-options", &options, 151., 32., move |s| {
        s.popup(Panel::Options, [x + 150., y + yy])
    })
    .radius(7.)
    .hover(c(0x363638))
    .child(txt(&options, 12., INK, 7., 7.))
    .child(icon("drop", 13., LESS).absolute(131., 9.));
    pane = pane
        .child(pick.absolute(11., yy))
        .child(pref.absolute(143., yy));
    pane = pane.child(
        tool(
            "composer-quote",
            "at",
            "引用画布或本机素材",
            31.,
            31.,
            move |s| s.popup(Panel::Reference, [x + 294., y + yy]),
        )
        .absolute(298., yy),
    );
    let busy = s
        .jobs
        .iter()
        .any(|j| !j.finished && j.target == Target::Node(s.board_id(), i));
    if w > 476. {
        pane = pane.child(txt(
            if busy { "任务进度" } else { "演示试拍" },
            11.5,
            LESS,
            w - 107.,
            yy + 8.,
        ));
    }
    pane.child(
        hit(
            "trial-preflight",
            "检查试拍要求",
            32.,
            32.,
            move |s| s.shoot_node(i),
        )
        .radius(16.)
        .center()
        .fill(c(INK))
        .hover(c(0xd9d9dc))
        .press_scale(0.94)
        .child(icon(if busy { "clock" } else { "send" }, 19., BLACK))
        .absolute(w - 47., yy),
    )
}
/// Keep all available choices visible at once. A selected chip updates the same
/// node's draft and the confirmation uses that node's provider and options.
pub fn settings(s: &Desk, at: [f32; 2], w: f32, h: f32, i: usize) -> El {
    let n = &s.board().nodes[i];
    let video = n.kind == Kind::Video;
    let bw = (w - 30.).min(404.);
    let bh = if video { 260. } else { 207. };
    let x = (at[0] - 32.).clamp(12., w - bw - 12.);
    let y = if at[1] >= bh + 75. {
        at[1] - bh - 8.
    } else {
        (at[1] + 36.).min(h - bh - 10.).max(63.)
    };
    let res = if video {
        ["1080p", "720p", "2K"]
    } else {
        ["2K", "4K", "1K"]
    };
    let qty = ["1 版", "2 版"];
    let rows = [
        ("画幅", RATIO.as_slice(), n.ratio),
        ("清晰度", res.as_slice(), n.quality),
        ("候选数", qty.as_slice(), n.amount - 1),
        ("运镜", shots::MOVE.as_slice(), n.motion),
    ];
    let mut p = overlay::popup(x, y, bw, bh)
        .key("canvas-popover")
        .role("dialog")
        .label("生成参数")
        .modal(true, |s: &mut Desk| s.edit_ui().menu = None)
        .child(title("生成参数", 14., 17., 14.))
        .child(
            tool("done-options", "close", "关闭参数", 27., 27., |s| {
                s.edit_ui().menu = None
            })
            .absolute(bw - 40., 8.),
        );
    for (j, (title, names, current)) in rows.into_iter().take(if video { 4 } else { 3 }).enumerate()
    {
        let yy = 48. + j as f32 * 53.;
        let step = (bw - 78.) / names.len() as f32;
        p = p.child(txt(title, 12., LESS, 15., yy + 9.));
        for (k, &name) in names.iter().enumerate() {
            let on = k == current;
            let choice = hit(format!("choose-{j}-{k}"), name, step - 4., 34., move |s| {
                let n = &mut s.board_mut().nodes[i];
                match j {
                    0 => n.ratio = k,
                    1 => n.quality = k,
                    2 => n.amount = k + 1,
                    _ => n.motion = k,
                }
            })
            .radius(7.)
            .center()
            .fill(c(if on { 0x3c4146 } else { 0x2d2d30 }))
            .hover(c(0x414144))
            .border(1., c(if on { 0x7898a8 } else { 0x323236 }))
            .a11y_selected(on)
            .child(label(
                name,
                if j == 3 { 11.5 } else { 12. },
                if on { INK } else { LESS },
            ));
            p = p.child(choice.absolute(68. + step * k as f32, yy))
        }
    }
    p
}
