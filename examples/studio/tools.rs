//! Node inspection, version picking, framing and mask drafts. Edits never leave the review session.
use super::*;
use Dialog as D;
use overlay::option;
use transport::Source;

impl Desk {
    fn chosen_node(&self) -> Option<&graph::Node> {
        self.state()
            .selected
            .and_then(|n| self.board().nodes.get(n))
    }
    pub fn open_mask(&mut self) {
        let Some(item) = self.chosen_node() else {
            return;
        };
        if matches!(item.art, graph::NOTE | graph::EMPTY) {
            return self.alert("请选择一张图片");
        }
        let strokes = item.strokes.clone();
        self.paper = TextEdit::new(&item.request);
        self.drawing = strokes;
        self.dialog = D::Mask;
    }
    fn save_mask(&mut self) {
        let Some(i) = self.state().selected else {
            return;
        };
        let board = self.board_id();
        let node = &mut self.boards[board].nodes[i];
        node.strokes = std::mem::take(&mut self.drawing);
        node.request = self.paper.text.clone();
        self.paper = TextEdit::new("");
        self.dismiss();
        self.alert("已保留选区草稿，原图未改动")
    }
}
pub fn draw(s: &Desk, w: f32, h: f32) -> El {
    match s.dialog {
        D::Node => node_menu(s, w, h),
        D::Add => add(w, h),
        D::Compare => compare(s, w, h),
        D::Asset(a) => asset(s, w, h, a),
        D::Mask => mask(s, w, h),
        D::Panorama => pano(s, w, h),
        D::Work(i) => quick(s, w, h, i),
        _ => el().size(w, h),
    }
}
fn node_menu(s: &Desk, w: f32, h: f32) -> El {
    let mut menu = el().size(w, h);
    let Some(i) = s.state().selected else {
        return menu;
    };
    let Some(n) = s.chosen_node() else {
        return menu;
    };
    let art = n.art;
    menu = menu.child(s.img(art, 3., 0., 78., 45., 5.)).child(title(
        trim(&n.name, 14),
        14.,
        101.,
        11.,
    ));
    let alt = n.versions.len() > 1;
    for (j, (ic, name)) in [
        ("at", "添加到对话"),
        ("expand", "放大查看"),
        ("board", "作为分镜候选"),
        ("link", "连接到其他节点"),
        (
            if alt { "compare" } else { "brush" },
            if alt { "比较候选" } else { "局部修改" },
        ),
        ("sparkle", "试拍新版本"),
    ]
    .into_iter()
    .enumerate()
    {
        menu = menu.child(
            option(name, ic, w, move |s| match j {
                0 => s.node_ref(i),
                1 => s.dialog = D::Zoom,
                2 if !matches!(art, graph::NOTE | graph::EMPTY) => s.put_shot(art, false),
                2 => s.alert("请先为节点添加图片或视频"),
                3 => {
                    s.dismiss();
                    let k = s.board_id();
                    s.boards[k].from = Some(i);
                }
                4 if alt => {
                    s.stop_media();
                    s.dialog = D::Compare
                }
                4 => s.open_mask(),
                _ => s.dialog = D::Plan(s.current_target()),
            })
            .absolute(0., 57. + 41. * j as f32),
        );
    }
    menu
}
fn add(w: f32, h: f32) -> El {
    let mut pane = el().size(w, h);
    for (i, (ic, name)) in [
        ("text", "文字节点"),
        ("image", "图片节点"),
        ("video", "视频节点"),
        ("folder", "从资产库选择"),
        ("cube", "全景取景"),
        ("link", "关联文件夹"),
        ("sparkle", "与 AI 对话"),
    ]
    .into_iter()
    .enumerate()
    {
        pane = pane.child(
            option(name, ic, w, move |s| match i {
                0 => {
                    s.paper = TextEdit::new("");
                    s.dialog = D::Note
                }
                1 | 2 => s.add_node(graph::EMPTY, name),
                3 => s.dialog = D::Reference,
                4 => s.dialog = D::Panorama,
                5 => s.dialog = D::Folder,
                _ => {
                    s.dismiss();
                    s.active().agent = true;
                    s.active().drawer = true
                }
            })
            .absolute(0., 44. * i as f32),
        );
    }
    pane
}
fn quick(s: &Desk, w: f32, h: f32, tool: usize) -> El {
    let preview = [13, 18, 7, 4, 14, 12][tool];
    let text = [
        "用参考图和文字描述图像。试拍前可以检查服务及费用。",
        "先在画布连接角色和场景，再看视频节点里的多版候选。",
        "在分镜里逐句调整对白和发声角色，单独核对画面和声音。",
        "在人物参考图上画出选区，保留修改要求。",
        "用本机全景样片环视场景，调整想拍的方向。",
        "在第一集打开单段监看，比较版本后再选用。",
    ][tool];
    let label = [
        "打开图片节点",
        "打开视频节点",
        "调整对白",
        "开始圈选",
        "进入全景取景",
        "进入分镜",
    ][tool];
    el().size(w, h)
        .child(s.img(preview, 0., 0., w, 151., 10.))
        .child(label_wrap(text, w, 170.))
        .child(
            btn("open-provider", "生成服务", 114., 36., false, |s| {
                s.dialog = D::Settings(0)
            })
            .absolute(0., h - 40.),
        )
        .child(
            btn("use-tool", label, 142., 36., true, move |s| match tool {
                0 | 1 | 3 => {
                    s.visit(Page::Canvas(0));
                    s.fit();
                    s.active().selected = Some(if tool == 1 { 11 } else { 0 });
                    if tool == 3 {
                        s.open_mask()
                    } else if tool == 1 {
                        s.dialog = D::Compare
                    } else {
                        s.node_ref(0);
                        s.set_draft("保留人物特征，试两种不同的灯光。")
                    }
                }
                2 => {
                    s.visit(Page::Drama(0));
                    s.open_episode(0, Stage::Board);
                    s.open_shot(3);
                    s.dialog = D::Dialogue
                }
                4 => s.dialog = D::Panorama,
                _ => {
                    s.visit(Page::Drama(0));
                    s.open_episode(0, Stage::Board);
                    s.open_shot(2)
                }
            })
            .absolute(w - 142., h - 40.),
        )
}
pub fn label_wrap(t: &str, w: f32, y: f32) -> El {
    label(t, 14., LESS).w(w).wrap().absolute(0., y)
}
fn asset(s: &Desk, w: f32, h: f32, a: usize) -> El {
    let th = w * 0.5625;
    let mut pane = el()
        .size(w, h)
        .child(transport::screen(s, Source::Preview, a, w, th, 11.).absolute(0., 0.));
    if TAKES.contains(&a) {
        pane = pane.child(
            hit("preview-asset", "播放或暂停", w, th, move |s| {
                s.open_player(Source::Preview, a, 0., duration(a), false)
            })
            .center()
            .child(
                rect(0., 0., 40., 40., 20., BG)
                    .fill(c(BLACK).alpha(0.68))
                    .center()
                    .child(icon(if s.tv.running { "pause" } else { "play" }, 18., INK))
                    .absolute((w - 40.) / 2., (th - 40.) / 2.),
            )
            .absolute(0., 0.),
        );
    }
    pane.child(
        btn("use-ref", "添加到对话", 112., 36., false, move |s| {
            s.stop_media();
            if s.tabs.active == Page::Home {
                s.new_chat("")
            }
            s.quote(a);
        })
        .absolute(0., h - 48.),
    )
    .child(
        btn("send-canvas", "放入画布", 106., 36., false, move |s| {
            if !matches!(s.tabs.active, Page::Canvas(_)) {
                s.visit(Page::Canvas(s.board_id()))
            }
            s.stop_media();
            let name = s.display_name(a).to_owned();
            s.add_node(a, &name);
        })
        .absolute(w - 226., h - 48.),
    )
    .child(
        btn("send-to-shot", "用于分镜", 110., 36., true, move |s| {
            s.put_shot(a, false)
        })
        .absolute(w - 110., h - 48.),
    )
}
fn compare(s: &Desk, w: f32, h: f32) -> El {
    let graph = matches!(s.tabs.active, Page::Canvas(_)) || s.stage() == Stage::Graph;
    let (items, used) = if graph {
        let Some(n) = s.chosen_node() else {
            return el().size(w, h);
        };
        (&n.versions, n.main)
    } else {
        (&s.shot().choices, s.shot().chosen)
    };
    let mut root = el().size(w, h).child(label_wrap(
        if graph {
            "只改变这个节点的主视频。已选用的分镜版本保持不变。"
        } else {
            "点缩略图预览，回到分镜后可以选用。"
        },
        w,
        0.,
    ));
    let n = items.len().clamp(1, 3);
    let cw = (w - 13. * (n - 1) as f32) / n as f32;
    let height = (cw * 0.5625).min(173.);
    let slots = if items.len() > 3 {
        s.compare_offset.min(items.len() - 3)
    } else {
        0
    };
    for (j, &a) in items.iter().enumerate().skip(slots).take(n) {
        let mut card = el()
            .size(cw, height + 77.)
            .child(transport::screen(s, Source::Preview, a, cw, height, 10.).absolute(0., 0.));
        if TAKES.contains(&a) {
            let playing = s.tv.art == a && s.tv.running && s.tv.place == Some(Source::Preview);
            let tap = hit(
                format!("take-play-{j}"),
                "播放或暂停",
                cw,
                height,
                move |s| s.open_player(Source::Preview, a, 0., duration(a), false),
            );
            card = card.child(
                if !playing {
                    tap.center().child(
                        el().size(33., 33.)
                            .radius(17.)
                            .fill(c(BLACK).alpha(0.55))
                            .center()
                            .child(icon("play", 17., INK)),
                    )
                } else {
                    tap
                }
                .absolute(0., 0.),
            );
        }
        card = card.child(txt(format!("V{}", j + 1), 13., INK, 4., height + 21.));
        if j == used {
            card = card.child(txt(
                if graph { "主版本" } else { "已选用" },
                12.,
                BLUE,
                cw - 53.,
                height + 20.,
            ))
        } else {
            card = card.child(
                btn(
                    format!("use-take-{j}"),
                    if graph {
                        "设为主版本"
                    } else {
                        "预览这版"
                    },
                    107.,
                    31.,
                    false,
                    move |s| {
                        if graph {
                            s.main_take(j)
                        } else {
                            s.dismiss();
                            s.select_version(j)
                        }
                    },
                )
                .absolute(cw - 107., height + 13.),
            );
        }
        root = root.child(card.absolute((j - slots) as f32 * (cw + 13.), 47.));
    }
    if items.len() > 3 {
        let max = items.len() - 3;
        root = root
            .child(
                tool("prev-ver", "left", "前一组", 32., 30., |s| {
                    s.compare_offset = s.compare_offset.saturating_sub(1)
                })
                .absolute(0., h - 37.),
            )
            .child(txt(
                format!("{} – {} / {}", slots + 1, slots + 3, items.len()),
                12.,
                LESS,
                44.,
                h - 31.,
            ))
            .child(
                tool("next-ver", "right", "后一组", 32., 30., move |s| {
                    s.compare_offset = (s.compare_offset + 1).min(max)
                })
                .absolute(130., h - 37.),
            );
    }
    root
}
pub fn zoom(s: &Desk, w: f32, h: f32) -> El {
    let board = matches!(s.tabs.active, Page::Canvas(_)) || s.stage() == Stage::Graph;
    let (art, source) = if board {
        let Some(item) = s.chosen_node() else {
            return el().size(w, h);
        };
        (item.art, Source::Node(s.state().selected.unwrap()))
    } else {
        (
            if s.stage() == Stage::Shot {
                s.shot().sample()
            } else {
                s.shot().picture()
            },
            Source::Screen,
        )
    };
    let ww = (w - 88.).min((h - 144.) * 16. / 9.);
    let hh = ww * 0.5625;
    let x = (w - ww) / 2.;
    let y = (h - hh) / 2. - 6.;
    let mut screen = rect(0., 0., w, h, 0., 0x0b0b0c)
        .child(transport::screen(s, source, art, ww, hh, 9.).absolute(x, y))
        .child(
            tool("close-zoom", "collapse", "返回原视图", 36., 36., |s| {
                s.dismiss()
            })
            .absolute(w - 61., 16.),
        )
        .child(title(trim(s.display_name(art), 40), 14., 30., 24.));
    if TAKES.contains(&art) || !board {
        screen = screen
            .child(
                hit("zoom-play", "播放或暂停", ww, hh, move |s| match source {
                    Source::Node(i) => s.toggle_node(i),
                    _ => s.toggle_screen(),
                })
                .absolute(x, y),
            )
            .child(
                tool(
                    "zoom-toggle",
                    if s.tv.running { "pause" } else { "play" },
                    "播放或暂停",
                    38.,
                    34.,
                    move |s| match source {
                        Source::Node(i) => s.toggle_node(i),
                        _ => s.toggle_screen(),
                    },
                )
                .absolute(w / 2. - 19., h - 54.),
            )
            .child(
                tool(
                    "zoom-sound",
                    if s.tv.audible { "volume" } else { "mute" },
                    "声音",
                    32.,
                    32.,
                    |s| s.tv.silence(),
                )
                .absolute(w - 70., h - 55.),
            )
            .child(txt(
                transport::code(s.state().cursor),
                13.,
                INK,
                32.,
                h - 48.,
            ));
    }
    screen
}
fn mask(s: &Desk, w: f32, h: f32) -> El {
    let Some(node) = s.chosen_node() else {
        return el().size(w, h);
    };
    let ph = (h - 110.).min(w * 0.56);
    let pw = ph * 16. / 9.;
    let x = (w - pw) * 0.5;
    let mut ink = Shape::new();
    for stroke in &s.drawing {
        let points = stroke
            .iter()
            .map(|[a, b]| [a * pw, b * ph])
            .collect::<Vec<_>>();
        if points.len() > 1 {
            ink = ink.stroke(points, 24., c(0x5fc8ff).alpha(0.54));
        }
    }
    let image = box_at(x, 0., pw, ph)
        .clip_rounded(9.)
        .child(s.img(node.art, 0., 0., pw, ph, 9.))
        .child(canvas(ink).size(pw, ph).absolute(0., 0.))
        .child(
            box_at(0., 0., pw, ph)
                .key("mask-area")
                .on_drag(move |s: &mut Desk, d, tx| {
                    if d.phase == rune::Phase::Down {
                        s.drawing.push(vec![])
                    }
                    if d.cancelled() {
                        s.drawing.pop();
                    } else if let Some(points) = s.drawing.last_mut() {
                        let a = (d.x / pw).clamp(0., 1.);
                        let b = (d.y / ph).clamp(0., 1.);
                        if points.is_empty() {
                            points.push([a + 0.0001, b]);
                        }
                        points.push([a, b]);
                    }
                    tx.instant();
                }),
        );
    el().size(w, h)
        .child(image)
        .child(
            rect(x, ph + 11., pw, 40., 11., BG).child(
                edit(
                    "mask-text",
                    &s.paper,
                    |s| &mut s.paper,
                    "只修改涂抹区域…",
                    pw - 24.,
                    26.,
                    14.,
                )
                .absolute(13., 10.),
            ),
        )
        .child(
            btn("undo-mark", "撤销一笔", 93., 34., false, |s| {
                s.drawing.pop();
            })
            .absolute(x, h - 38.),
        )
        .child(
            btn("clear-mark", "清空", 70., 34., false, |s| {
                s.drawing.clear()
            })
            .absolute(x + 102., h - 38.),
        )
        .child(
            btn("keep-mask", "保留选区草稿", 128., 34., true, |s| {
                s.save_mask()
            })
            .absolute(x + pw - 128., h - 38.),
        )
}
fn pano(s: &Desk, w: f32, h: f32) -> El {
    let high = h - 106.;
    let wide = high * 2.;
    let left = (s.yaw / 360.).rem_euclid(1.) * wide;
    let mut frame = box_at(0., 0., w, high).fill(c(BG)).clip_rounded(12.);
    for n in -1..=2 {
        frame = frame.child(s.img(22, n as f32 * wide - left, 0., wide, high, 0.));
    }
    let pw = high * 1.49;
    frame = frame
        .child(box_at((w - pw) / 2., high * 0.08, pw, pw * 0.5625).border(1., c(INK).alpha(0.74)))
        .child(
            box_at(0., 0., w, high)
                .key("pan-view")
                .on_drag(move |s: &mut Desk, d, tx| {
                    if d.phase == rune::Phase::Down {
                        d.data = s.yaw
                    }
                    s.yaw = if d.cancelled() {
                        d.data
                    } else {
                        (d.data - d.dx / wide * 360.).rem_euclid(360.)
                    };
                    tx.instant();
                }),
        );
    el().size(w, h)
        .child(frame)
        .child(txt(
            "拖动画面调整方向，使用本机已有全景样片",
            13.,
            LESS,
            0.,
            high + 14.,
        ))
        .child(title(
            format!("方位 {:.0}°", s.yaw),
            13.,
            w - 93.,
            high + 14.,
        ))
        .child(btn("reset-pano", "复位", 87., 36., false, |s| s.yaw = 0.).absolute(0., h - 40.))
        .child(
            btn("pano-ref", "将方向加入对话", 138., 36., true, |s| {
                if s.tabs.active == Page::Home {
                    s.new_chat("")
                }
                s.quote(22);
                s.set_draft(&format!(
                    "沿参考图方位 {:.0}° 取景，使用 16:9 构图。",
                    s.yaw
                ));
            })
            .absolute(w - 138., h - 40.),
        )
}
